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
        WBlock, WDefinitions, WExpr, WExprLowCall, WExprStruct, WFnId, WFnSignature, WIdent,
        WIfCondition, WItemFn, WItemFnBody, WMckBinary, WMckNew, WNoIfPolarity, WSpan, WStmt,
        WStmtAssign, WStmtIf, WTacLocal, WType, WTypeId, YLowered, YSsa, YTac,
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

        for used_type_id in used_type_ids {
            let low = self.lower_type(self.types[used_type_id.index()].clone())?;
            let (low_index, _inserted) = low_types.insert_full(low);
            type_map.insert(used_type_id, ITypeId::from_index(low_index));
        }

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

    fn local_type(&self, ident: &WIdent) -> WType {
        let ty = self
            .local_types
            .get(ident)
            .expect("Ident should have local type");
        self.ctx.wir_type(*ty)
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
}

fn create_panic_call(val: u64) -> WExpr<WTypeId, WExprLowCall<WTypeId>> {
    WExpr::Call(WExprLowCall::MckNew(WMckNew::Bitvector(
        ConcreteBitvector::new(val, RBound::new(32)),
    )))
}
