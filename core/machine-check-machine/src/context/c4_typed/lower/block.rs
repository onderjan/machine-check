use machine_check_common::{ir_common::IrMckBinaryOp, Signedness};

use crate::{
    context::c4_typed::lower::create_panic_call,
    wir::{
        WBlock, WExpr, WExprHighCall, WExprLit, WExprLowCall, WIdent, WIfCondition, WIndexedExpr,
        WIndexedIdent, WMacroableStmt, WMckBinary, WMckNew, WNoIfPolarity, WSpan, WStmt,
        WStmtAssign, WStmtIf, WTypeId, YLowered, YTac,
    },
    Error, Errors,
};
use mck::{concr::ConcreteBitvector, misc::RBound};

impl super::FnLowerer<'_> {
    pub fn lower_block(&mut self, block: WBlock<YTac>) -> Result<WBlock<YLowered>, Errors> {
        let mut stmts = Vec::new();
        let mut errors = Vec::new();

        for stmt in block.stmts {
            match stmt {
                WMacroableStmt::Assign(stmt) => {
                    let WIndexedIdent::NonIndexed(left) = stmt.left else {
                        todo!("Indexed expr");
                    };
                    let WIndexedExpr::NonIndexed(right) = stmt.right else {
                        todo!("Indexed expr");
                    };
                    match self.lower_expr(&left, right) {
                        Ok(right) => stmts.push(WStmt::Assign(WStmtAssign { left, right })),
                        Err(err) => errors.push(err),
                    }
                }
                WMacroableStmt::If(stmt) => {
                    let then_block = self
                        .lower_block(stmt.then_block)
                        .map_err(|err| errors.push(err));
                    let else_block = self
                        .lower_block(stmt.else_block)
                        .map_err(|err| errors.push(err));

                    if let (Ok(then_block), Ok(else_block)) = (then_block, else_block) {
                        stmts.push(WStmt::If(WStmtIf {
                            condition: stmt.condition,
                            then_block,
                            else_block,
                        }))
                    }
                }
                WMacroableStmt::PanicMacro(panic_macro) => {
                    // add the panic to messages
                    let panic_num = self.ctx.next_panic_num;
                    self.ctx.panic_messages.insert(panic_num, panic_macro.msg);
                    self.ctx.next_panic_num += 1;

                    stmts.extend(self.replace_panic_if_zero(
                        create_panic_call(panic_num),
                        self.panic_ident.span(),
                    ));
                }
            };
        }

        Errors::errors_vec_to_result(errors)?;

        Ok(WBlock { stmts })
    }

    fn lower_expr(
        &self,
        left: &WIdent,
        expr: WExpr<WTypeId, WExprHighCall<WTypeId>>,
    ) -> Result<WExpr<WTypeId, WExprLowCall<WTypeId>>, Errors> {
        match expr {
            WExpr::Move(ident) => Ok(WExpr::Move(ident)),
            WExpr::Call(expr_call) => Ok(self.lower_call(left, expr_call)?),
            WExpr::Field(expr_field) => Ok(WExpr::Field(expr_field)),
            WExpr::Struct(expr_struct) => Ok(WExpr::Struct(expr_struct)),
            WExpr::Reference(expr_reference) => Ok(WExpr::Reference(expr_reference)),
            WExpr::Lit(expr_lit) => Ok(self.lower_expr_lit(left, expr_lit)?),
        }
    }

    fn lower_expr_lit(
        &self,
        left: &WIdent,
        expr_lit: WExprLit,
    ) -> Result<WExpr<WTypeId, WExprLowCall<WTypeId>>, Error> {
        match &expr_lit.lit {
            syn::Lit::Int(lit_int) => {
                let signedness = self
                    .signedness(left)
                    .expect("Should know signedness for integer literal");

                // replace with a 64-bit bitvector new
                let Some(result) = lit_int.base10_parse::<u64>().ok().and_then(|value| {
                    if expr_lit.negated {
                        if !matches!(signedness, Signedness::Signed) {
                            return Some(Err(Error::new(
                                crate::ErrorType::IllegalConstruct(String::from(
                                    "Negation of unsigned literal",
                                )),
                                WSpan::from_syn(&expr_lit.lit),
                            )));
                        }
                        // check range
                        if value <= i64::MIN.unsigned_abs() {
                            Some(Ok(value.wrapping_neg()))
                        } else {
                            None
                        }
                    } else {
                        if matches!(signedness, Signedness::Signed) {
                            // check range
                            if value <= i64::MAX.unsigned_abs() {
                                Some(Ok(value))
                            } else {
                                None
                            }
                        } else {
                            // already within 64 bits
                            Some(Ok(value))
                        }
                    }
                }) else {
                    return Err(Error::unsupported_syn_construct(
                        "Large integer literal",
                        &lit_int,
                    ));
                };
                let value = result?;

                Ok(WExpr::Call(WExprLowCall::MckNew(WMckNew::Bitvector(
                    ConcreteBitvector::new(value, RBound::new(64)),
                ))))
            }
            _ => {
                // TODO: process Boolean literals
                panic!("Cannot process literal {:?}", expr_lit.lit)
            }
        }
    }

    fn replace_panic_if_zero(
        &mut self,
        panic_expr: WExpr<WTypeId, WExprLowCall<WTypeId>>,
        span: WSpan,
    ) -> Vec<WStmt<YLowered>> {
        // assign to the panic variable if it is currently zero
        let panic_is_zero_ident = self
            .ident_creator
            .create_temporary_ident(span, self.boolean_ty);

        let panic_is_zero_call = WExprLowCall::MckBinary(WMckBinary {
            op: IrMckBinaryOp::Eq,
            a: self.panic_ident.clone(),
            b: self.zero_bitvec_ident.clone(),
        });

        let panic_is_zero_assign = WStmt::Assign(WStmtAssign {
            left: panic_is_zero_ident.clone(),
            right: WExpr::Call(panic_is_zero_call),
        });

        let replace_panic = WStmt::Assign(WStmtAssign {
            left: self.panic_ident.clone(),
            right: panic_expr,
        });

        let replace_panic_if_currently_zero = WStmt::If(WStmtIf {
            condition: WIfCondition {
                polarity: WNoIfPolarity,
                ident: panic_is_zero_ident,
            },
            then_block: WBlock {
                stmts: vec![replace_panic],
            },
            else_block: WBlock { stmts: vec![] },
        });

        vec![panic_is_zero_assign, replace_panic_if_currently_zero]
    }
}
