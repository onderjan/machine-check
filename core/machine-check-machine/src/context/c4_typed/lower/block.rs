use machine_check_common::Signedness;

use crate::{
    context::c4_typed::lower::create_panic_call,
    wir::{
        WBlock, WExpr, WExprField, WExprLit, WExprLowCall, WExprReference, WHighExpr, WIdent,
        WMacroableStmt, WMckNew, WPlace, WProjection, WSpan, WStmt, WStmtAssign, WStmtIf, WTypeId,
        YLowered, YTac,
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
                    if !stmt.left.projections.is_empty() {
                        todo!("Lower left place projections");
                    }
                    let left = stmt.left.base;
                    let right = stmt.right;

                    match self.lower_assign(&mut stmts, &left, right) {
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

    fn lower_assign(
        &mut self,
        stmts: &mut Vec<WStmt<YLowered>>,
        left: &WIdent,
        expr: WHighExpr<WTypeId>,
    ) -> Result<WExpr<WTypeId>, Errors> {
        match expr {
            WHighExpr::Place(place) => self.lower_right_place(place),
            WHighExpr::Reference { place } => self.lower_right_place_ref(place),
            WHighExpr::Call(expr_call) => Ok(self.lower_call(stmts, left, expr_call)?),
            WHighExpr::Struct(expr_struct) => Ok(WExpr::Struct(expr_struct)),
            WHighExpr::Lit(expr_lit) => Ok(self.lower_expr_lit(left, expr_lit)?),
        }
    }

    fn lower_right_place(&mut self, place: WPlace) -> Result<WExpr<WTypeId>, Errors> {
        // TODO: lower properly
        if place.projections.is_empty() {
            return Ok(WExpr::Move(place.base));
        }
        if place.projections.len() == 1 {
            match &place.projections[0] {
                WProjection::Deref => todo!("Lower right place dereference"),
                WProjection::Field(member) => {
                    return Ok(WExpr::Field(WExprField {
                        base: place.base,
                        member: member.clone(),
                    }))
                }
                WProjection::Index(ident) => todo!("Lower right place index"),
            }
        }
        todo!("Lower right place projections")
    }

    fn lower_right_place_ref(&mut self, place: WPlace) -> Result<WExpr<WTypeId>, Errors> {
        // TODO: lower properly
        if place.projections.is_empty() {
            return Ok(WExpr::Reference(WExprReference::Ident(place.base)));
        }
        if place.projections.len() == 1 {
            match &place.projections[0] {
                WProjection::Deref => todo!("Lower right place ref dereference"),
                WProjection::Field(member) => {
                    return Ok(WExpr::Reference(WExprReference::Field(WExprField {
                        base: place.base,
                        member: member.clone(),
                    })));
                }
                WProjection::Index(ident) => todo!("Lower right place ref index"),
            }
        }
        todo!("Lower right place ref projections")
    }

    fn lower_expr_lit(&self, left: &WIdent, expr_lit: WExprLit) -> Result<WExpr<WTypeId>, Error> {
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
            syn::Lit::Bool(lit_bool) => Ok(WExpr::Call(WExprLowCall::BooleanNew(lit_bool.value))),
            _ => Err(Error::unsupported_syn_construct("Literal", &expr_lit.lit)),
        }
    }
}
