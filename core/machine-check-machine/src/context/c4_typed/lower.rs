use std::collections::BTreeMap;

use indexmap::{IndexMap, IndexSet};
use machine_check_common::{
    iir::{description::IFnId, ty::ITypeId},
    ir_common::IrMckBinaryOp,
    Signedness,
};

use super::WTypedContext;
use crate::{
    context::WLowContext,
    util::IdentCreator,
    wir::{
        create_bitvec, WArrayRead, WBlock, WDefinitions, WExpr, WExprField, WExprLowCall,
        WExprStruct, WFnId, WFnSignature, WIdent, WIfCondition, WItemFn, WItemFnBody, WMckBinary,
        WMckExt, WMckNew, WNoIfPolarity, WPlace, WProjection, WSpan, WStmt, WStmtAssign, WStmtIf,
        WTacLocal, WType, WTypeId, YLowered, YSsa, YTac,
    },
    Errors,
};
use mck::{concr::ConcreteBitvector, misc::RBound};

mod block;
mod call;
mod ty;

impl WTypedContext {
    pub fn lower(mut self) -> Result<WLowContext, Errors> {
        // remove base first
        self.definitions.remove_base();

        let mut fn_outputs = Vec::new();
        for item_fn in self.definitions.functions().iter().flatten() {
            fn_outputs.push(item_fn.signature.output);
        }

        let panic_outputs: Vec<WTypeId> = fn_outputs
            .into_iter()
            .map(|output| self.new_panic_result_id(output))
            .collect();

        let definitions = self
            .definitions
            .clone()
            .map_functions(|index, func| self.lower_function(func, panic_outputs[index]))?;

        // collect the used type ids by a dummy remapping run

        let mut used_type_ids = IndexSet::new();

        let mut collect_fn = |type_id: WTypeId| {
            used_type_ids.insert(type_id);
            ITypeId::from_index(0)
        };

        for type_def in definitions.types().values() {
            type_def.clone().remap(&mut collect_fn);
        }

        for fn_def in definitions.functions().iter().flatten() {
            fn_def.clone().remap(&mut collect_fn);
        }

        // lower only used type ids and make a map to them
        let mut low_types = IndexSet::new();
        let mut type_map = IndexMap::new();

        let mut errors = Vec::new();
        for used_type_id in used_type_ids {
            match self.lower_type(self.types[used_type_id.index()].clone()) {
                Ok(low) => {
                    let (low_index, _inserted) = low_types.insert_full(low);
                    type_map.insert(used_type_id, ITypeId::from_index(low_index));
                }
                Err(err) => errors.push(err),
            }
        }
        Errors::iter_to_result(errors)?;

        // remap types in definitions

        let mut type_definitions = IndexMap::new();
        let mut fn_definitions = Vec::new();

        let mut remap_fn = |type_id: WTypeId| {
            *type_map
                .get(&type_id)
                .expect("Lowered type should be in map")
        };

        for (type_path, type_def) in definitions.types() {
            type_definitions.insert(type_path.clone(), type_def.clone().remap(&mut remap_fn));
        }

        let mut fn_map = BTreeMap::new();

        let mut iir_fn_index = 0;

        for (fn_id, fn_def) in definitions.functions().iter().enumerate() {
            let Some(fn_def) = fn_def else {
                fn_definitions.push(None);
                continue;
            };

            fn_map.insert(WFnId::from_index(fn_id), IFnId::from_index(iir_fn_index));

            let fn_def = fn_def.clone().remap(&mut remap_fn);
            fn_definitions.push(Some(fn_def));

            // only increment the index for non-placeholders
            iir_fn_index += 1;
        }

        let low_types = low_types.into_iter().collect();
        let definitions = WDefinitions::new(type_definitions, fn_definitions);

        Ok(WLowContext::new(
            definitions,
            low_types,
            self.panic_messages,
            fn_map,
        ))
    }

    fn lower_function(
        &mut self,
        item_fn: WItemFn<YTac>,
        panic_output_ty: WTypeId,
    ) -> Result<Option<WItemFn<YSsa>>, Errors> {
        let Some(lowered) = self.lower_item_fn(
            item_fn,
            self.boolean_type_id(),
            self.panic_type_id(),
            panic_output_ty,
        )?
        else {
            return Ok(None);
        };
        let converted = self.convert_item_fn(lowered)?;
        Ok(Some(converted))
    }

    fn lower_item_fn(
        &mut self,
        impl_item: WItemFn<YTac>,
        boolean_ty: WTypeId,
        panic_ty: WTypeId,
        panic_output_ty: WTypeId,
    ) -> Result<Option<WItemFn<YLowered>>, Errors> {
        let signature = WFnSignature {
            ident: impl_item.signature.ident,
            inputs: impl_item.signature.inputs,
            output: impl_item.signature.output,
        };

        let Some(body) = impl_item.body.0 else {
            return Ok(None);
        };

        let mut local_types = IndexMap::new();
        for input in &signature.inputs {
            local_types.insert(input.ident.clone(), input.ty);
        }
        for local in &body.locals {
            local_types.insert(local.ident.clone(), local.ty);
        }

        let span = signature.ident.span();

        let mut locals = body.locals;

        let panic_ident = WIdent::new(String::from("__mck_panic"), span);
        let zero_bitvec_ident = WIdent::new(String::from("__mck_paniczbv"), span);

        locals.push(WTacLocal {
            ident: panic_ident.clone(),
            ty: panic_ty,
        });
        locals.push(WTacLocal {
            ident: zero_bitvec_ident.clone(),
            ty: panic_ty,
        });

        let zero_panic_call = create_panic_call(0);
        let mut stmts = vec![
            WStmt::Assign(WStmtAssign {
                left: panic_ident.clone(),
                right: zero_panic_call.clone(),
            }),
            WStmt::Assign(WStmtAssign {
                left: zero_bitvec_ident.clone(),
                right: zero_panic_call,
            }),
        ];

        let mut fn_lowerer = FnLowerer {
            ctx: self,
            local_types,
            ident_creator: IdentCreator::new(String::from("panic")),
            panic_ident: panic_ident.clone(),
            zero_bitvec_ident,
            boolean_ty,
        };

        let mut block = fn_lowerer.lower_block(body.block)?;

        for (ident, ty) in fn_lowerer.ident_creator.drain_created_temporaries() {
            locals.push(WTacLocal { ident, ty });
        }

        stmts.append(&mut block.stmts);
        block.stmts = stmts;

        // convert to panic result

        let result_ident = WIdent::new(String::from("__mck_result"), span);
        let panic_field = WIdent::new(String::from("panic"), span);
        let result_field = WIdent::new(String::from("result"), span);

        locals.push(WTacLocal {
            ident: result_ident.clone(),
            ty: panic_output_ty,
        });

        block.stmts.push(WStmt::Assign(WStmtAssign {
            left: result_ident.clone(),
            right: WExpr::Struct(WExprStruct {
                ty: panic_output_ty,
                fields: vec![(panic_field, panic_ident), (result_field, body.result)],
            }),
        }));

        let signature = WFnSignature {
            ident: signature.ident,
            inputs: signature.inputs,
            output: panic_output_ty,
        };

        let lowered_fn = WItemFn {
            impl_self_ty: impl_item.impl_self_ty,
            visibility: impl_item.visibility,
            signature,
            body: WItemFnBody {
                locals,
                block,
                result: result_ident,
            },
        };

        Ok(Some(lowered_fn))
    }
}

struct FnLowerer<'a> {
    ctx: &'a mut WTypedContext,
    local_types: IndexMap<WIdent, WTypeId>,

    // for making total
    ident_creator: IdentCreator<WTypeId>,
    panic_ident: WIdent,
    zero_bitvec_ident: WIdent,
    boolean_ty: WTypeId,
}

impl FnLowerer<'_> {
    #[must_use]
    fn replace_panic_if_zero(
        &mut self,
        panic_expr: WExpr<WTypeId>,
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

    fn local_type_id(&self, ident: &WIdent) -> WTypeId {
        *self
            .local_types
            .get(ident)
            .expect("Ident should have local type")
    }

    fn local_type(&self, ident: &WIdent) -> WType {
        self.ctx.wir_type(self.local_type_id(ident))
    }

    fn signedness(&self, ident: &WIdent) -> Option<Signedness> {
        let ty = self.local_type(ident);
        self.type_signedness(&ty)
    }

    fn type_signedness(&self, ty: &WType) -> Option<Signedness> {
        match ty {
            WType::Path(path) => {
                if path.matches_absolute(&["machine_check", "Unsigned"])
                    || path.matches_absolute(&["core", "primitive", "u64"])
                {
                    return Some(Signedness::Unsigned);
                }
                if path.matches_absolute(&["machine_check", "Signed"])
                    || path.matches_absolute(&["core", "primitive", "i64"])
                {
                    return Some(Signedness::Signed);
                }
                if path.matches_absolute(&["machine_check", "Bitvector"]) {
                    return Some(Signedness::None);
                }
                None
            }
            WType::Reference(inner, _span) => {
                let inner = self.ctx.wir_type(*inner);
                self.type_signedness(&inner)
            }
            WType::Number(_num, _span) => None,
            WType::Generic(_generic) => None,
        }
    }

    fn auto_deref_and_adjust(&mut self, place: &mut WPlace, stmts: &mut Vec<WStmt<YLowered>>) {
        let span = place.base.span();
        let prev_projections = std::mem::take(&mut place.projections);
        let mut current_ty = self.local_type_id(&place.base);

        for mut projection in prev_projections {
            match projection {
                WProjection::Field(_) | WProjection::Index(_) => {
                    // add dereference projections until the base type is no longer a reference
                    while let WType::Reference(deref, _) = self.ctx.wir_type(current_ty) {
                        place.projections.push(WProjection::Deref);
                        current_ty = deref
                    }
                }
                WProjection::Deref => {}
            }

            // TODO: remove the quick-and-dirty u64 -> Bitvector index adjustment
            if let WProjection::Index(index) = &mut projection {
                let index_ty = self.local_type_id(index);
                let index_ty = &self.ctx.wir_type(index_ty);
                if let WType::Path(index_path) = index_ty {
                    if index_path.matches_absolute(&["core", "primitive", "u64"]) {
                        let projected_ty = &self.ctx.wir_type(current_ty);

                        let (index_width, _) = self
                            .ctx
                            .definitions
                            .array_width_types(projected_ty, span)
                            .expect("Projected type should be an array");
                        let WType::Number(index_width_num, _) = self.ctx.wir_type(index_width)
                        else {
                            panic!("Index width should be a number")
                        };
                        let to_type = self
                            .ctx
                            .new_type_id(WType::Path(create_bitvec(index_width, span)));

                        let ext = WMckExt {
                            signed: false,
                            width: index_width_num,
                            from: index.clone(),
                        };

                        let adjusted_index =
                            self.ident_creator.create_temporary_ident(span, to_type);

                        stmts.push(WStmt::Assign(WStmtAssign {
                            left: adjusted_index.clone(),
                            right: WExpr::Call(WExprLowCall::MckExt(ext)),
                        }));
                        *index = adjusted_index;
                    }
                }
            }

            // project the current type and re-add projection to the place
            current_ty = self.project_type(current_ty, &projection);
            place.projections.push(projection);
        }
    }

    fn project_value(&mut self, base_ident: WIdent, projection: WProjection) -> WExpr<WTypeId> {
        match projection {
            WProjection::Deref => {
                // lowered code has no references and thus needs no dereferencing
                WExpr::Move(base_ident)
            }
            WProjection::Field(member) => WExpr::Field(WExprField {
                base: base_ident,
                member,
            }),
            WProjection::Index(index) => WExpr::Call(WExprLowCall::ArrayRead(WArrayRead {
                base: base_ident,
                index,
            })),
        }
    }

    fn project_type(&mut self, base_ty: WTypeId, projection: &WProjection) -> WTypeId {
        match projection {
            WProjection::Deref => {
                // lowered code has no references and thus needs no dereferencing
                // however, the type must be dereferenced
                if let WType::Reference(deref_ty, _) = self.ctx.wir_type(base_ty) {
                    deref_ty
                } else {
                    panic!("Dereferenced type should be a reference");
                }
            }
            WProjection::Field(member) => {
                let base_ty = self.ctx.wir_type(base_ty);
                self.ctx
                    .definitions
                    .field_type(&base_ty, member)
                    .expect("Field-base type should contain the member")
            }
            WProjection::Index(index) => {
                let span = index.span();
                let base_type = self.ctx.wir_type(base_ty);
                let element_path = self
                    .ctx
                    .definitions()
                    .array_element_type(&base_type, span)
                    .expect("Indexed type should be indexable");
                self.ctx.new_type_id(WType::Path(element_path))
            }
        }
    }
}

fn create_panic_call(val: u64) -> WExpr<WTypeId> {
    WExpr::Call(WExprLowCall::MckNew(WMckNew::Bitvector(
        ConcreteBitvector::new(val, RBound::new(32)),
    )))
}
