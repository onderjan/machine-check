use machine_check_common::Signedness;

use crate::{
    context::c4_typed::lower::create_panic_call,
    wir::{
        WBlock, WExpr, WExprLit, WExprLowCall, WExprReference, WHighExpr, WIdent, WMacroableStmt,
        WMckNew, WPlace, WProjection, WSpan, WStmt, WStmtAssign, WStmtIf, WTypeId, YLowered, YTac,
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
                WMacroableStmt::Assign(assign) => {
                    if let Err(err) = self.lower_assign(assign, &mut stmts) {
                        errors.push(err);
                    }
                }
                WMacroableStmt::If(if_stmt) => {
                    let then_block = self
                        .lower_block(if_stmt.then_block)
                        .map_err(|err| errors.push(err));
                    let else_block = self
                        .lower_block(if_stmt.else_block)
                        .map_err(|err| errors.push(err));

                    if let (Ok(then_block), Ok(else_block)) = (then_block, else_block) {
                        stmts.push(WStmt::If(WStmtIf {
                            condition: if_stmt.condition,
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
        assign: WStmtAssign<YTac>,
        stmts: &mut Vec<WStmt<YLowered>>,
    ) -> Result<(), Errors> {
        if !assign.left.projections.is_empty() {
            todo!("Lower left place projections");
        }
        let left = assign.left.base;
        let left_ty = self.local_type_id(&left);

        let right = self.lower_right_expr(stmts, left_ty, assign.right)?;
        stmts.push(WStmt::Assign(WStmtAssign { left, right }));
        Ok(())
    }

    fn lower_right_expr(
        &mut self,
        stmts: &mut Vec<WStmt<YLowered>>,
        left_ty: WTypeId,
        right_expr: WHighExpr<WTypeId>,
    ) -> Result<WExpr<WTypeId>, Errors> {
        match right_expr {
            WHighExpr::Place(place) => self.lower_right_place(stmts, place).map(|(expr, _ty)| expr),
            WHighExpr::Reference { place } => self.lower_right_place_ref(stmts, place),
            WHighExpr::Call(expr_call) => Ok(self.lower_call(stmts, left_ty, expr_call)?),
            WHighExpr::Struct(expr_struct) => Ok(WExpr::Struct(expr_struct)),
            WHighExpr::Lit(expr_lit) => Ok(self.lower_right_expr_lit(left_ty, expr_lit)?),
        }
    }

    fn lower_right_place(
        &mut self,
        stmts: &mut Vec<WStmt<YLowered>>,
        mut place: WPlace,
    ) -> Result<(WExpr<WTypeId>, WTypeId), Errors> {
        // auto-deref first
        self.auto_deref(&mut place);

        // project
        let span = place.base.span();
        let mut current_expr_ty = self.local_type_id(&place.base);
        let mut current_expr = WExpr::Move(place.base);

        for projection in place.projections {
            let next_expr_ty = self.project_type(current_expr_ty, &projection);
            if !matches!(projection, WProjection::Deref) {
                // not a no-op on the expression, move through a temporary if necessary
                let current_ident = self.force_ident(stmts, current_expr, current_expr_ty, span);
                current_expr = self.project_value(current_ident, projection);
            }

            current_expr_ty = next_expr_ty;
        }

        Ok((current_expr, current_expr_ty))
    }

    fn lower_right_place_ref(
        &mut self,
        stmts: &mut Vec<WStmt<YLowered>>,
        place: WPlace,
    ) -> Result<WExpr<WTypeId>, Errors> {
        let span = place.base.span();
        let (place_expr, place_ty) = self.lower_right_place(stmts, place)?;
        if let WExpr::Field(expr_field) = place_expr {
            Ok(WExpr::Reference(WExprReference::Field(expr_field)))
        } else {
            let place_ident = self.force_ident(stmts, place_expr, place_ty, span);
            Ok(WExpr::Reference(WExprReference::Ident(place_ident)))
        }
    }

    fn lower_right_expr_lit(
        &self,
        left_ty: WTypeId,
        expr_lit: WExprLit,
    ) -> Result<WExpr<WTypeId>, Error> {
        match &expr_lit.lit {
            syn::Lit::Int(lit_int) => {
                let signedness = self
                    .type_signedness(&self.ctx.wir_type(left_ty))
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

    fn force_ident(
        &mut self,
        stmts: &mut Vec<WStmt<YLowered>>,
        expr: WExpr<WTypeId>,
        expr_ty: WTypeId,
        span: WSpan,
    ) -> WIdent {
        // return early if already an ident
        if let WExpr::Move(ident) = expr {
            return ident;
        }
        let tmp_ident = self.ident_creator.create_temporary_ident(span, expr_ty);
        stmts.push(WStmt::Assign(WStmtAssign {
            left: tmp_ident.clone(),
            right: expr,
        }));
        tmp_ident
    }
}
