use indexmap::{IndexMap, IndexSet};
use machine_check_common::iir::ty::ITypeId;

use crate::{
    abstr::{WAbstrItemImplTrait, YAbstr, YAbstrIfPolarity},
    context::WLowContext,
    wir::{
        WBlock, WExpr, WExprLowCall, WFnSignature, WIdent, WIfCondition, WItemFn, WItemFnBody,
        WItemImpl, WPath, WSsaLocal, WStmt, WStmtAssign, WStmtIf, YIr,
    },
};

pub fn process_item_impl(
    ctx: &WLowContext,
    item_impl: WItemImpl<YIr>,
    machine_types: &[WPath],
) -> Vec<WItemImpl<YAbstr>> {
    let mut impl_item_fns = Vec::new();
    for impl_item_fn in item_impl.impl_item_fns {
        impl_item_fns.push(fold_impl_item_fn(ctx, impl_item_fn));
    }

    let self_ty = item_impl.self_ty;
    let trait_ = item_impl.trait_;
    let impl_item_types = item_impl.impl_item_types;

    let mut results = Vec::new();
    for machine_type in machine_types {
        // add generics for the machine type
        let current_trait = trait_.as_ref().map(|trait_| WAbstrItemImplTrait {
            machine_type: machine_type.clone(),
            trait_: trait_.clone(),
        });

        results.push(WItemImpl {
            self_ty: self_ty.clone(),
            generics: item_impl.generics.clone(),
            trait_: current_trait,
            impl_item_fns: impl_item_fns.clone(),
            impl_item_types: impl_item_types.clone(),
        });
    }

    results
}

pub fn fold_impl_item_fn(ctx: &WLowContext, item: WItemFn<YIr>) -> WItemFn<YAbstr> {
    let signature = WFnSignature {
        ident: item.signature.ident,
        inputs: item.signature.inputs,
        output: item.signature.output,
    };

    let mut locals = IndexMap::new();

    for input in &signature.inputs {
        locals.insert(
            input.ident.clone(),
            WSsaLocal {
                ident: input.ident.clone(),
                original: input.ident.clone(),
                ty: input.ty,
            },
        );
    }

    for local in &item.body.locals {
        locals.insert(local.ident.clone(), local.clone());
    }

    let mut converter = AbstractConverter {
        ctx,
        locals,
        added_locals: Vec::new(),
        next_cloned_id: 0,
    };

    let block = converter.fold_block(item.body.block);

    let mut locals = item.body.locals;
    locals.extend(converter.added_locals);

    WItemFn {
        impl_self_ty: item.impl_self_ty,
        visibility: item.visibility,
        signature,
        body: WItemFnBody {
            locals,
            block,
            result: item.body.result,
        },
    }
}

#[derive(Debug)]
struct AbstractConverter<'a> {
    ctx: &'a WLowContext,
    locals: IndexMap<WIdent, WSsaLocal<ITypeId>>,
    added_locals: Vec<WSsaLocal<ITypeId>>,
    next_cloned_id: u64,
}

impl AbstractConverter<'_> {
    fn fold_block(&mut self, block: WBlock<YIr>) -> WBlock<YAbstr> {
        WBlock {
            stmts: block
                .stmts
                .into_iter()
                .flat_map(|stmt| self.fold_stmt(stmt))
                .collect(),
        }
    }

    fn fold_stmt(&mut self, stmt: WStmt<YIr>) -> Vec<WStmt<YAbstr>> {
        match stmt {
            WStmt::Assign(stmt_assign) => {
                vec![WStmt::Assign(WStmtAssign {
                    left: stmt_assign.left,
                    right: stmt_assign.right,
                })]
            }
            WStmt::If(stmt_if) => self.fold_if(stmt_if),
        }
    }

    fn fold_if(&mut self, stmt_if: WStmtIf<YIr>) -> Vec<WStmt<YAbstr>> {
        // split into two if statements with then branch for each branch of original:
        // 1. can be true
        // 2. can be false
        // in then branch, retain Taken within the statements, but eliminate NotTaken
        // in else branch, convert the Taken from then branch to NotTaken

        let can_be_true_stmt_if =
            self.create_branch_if(&stmt_if.condition.ident, true, stmt_if.then_block);
        let can_be_false_stmt_if =
            self.create_branch_if(&stmt_if.condition.ident, false, stmt_if.else_block);

        vec![
            WStmt::If(can_be_true_stmt_if),
            WStmt::If(can_be_false_stmt_if),
        ]
    }

    fn create_branch_if(
        &mut self,
        condition: &WIdent,
        polarity: bool,
        mut taken_block: WBlock<YIr>,
    ) -> WStmtIf<YAbstr> {
        // Make sure that if we use variables from above scopes,
        // they are appropriately cloned.
        // They correspond to free idents when only considering declarations
        // from this block and below that have a non-Copy type.

        let mut added_start_stmts = Vec::new();

        let mut replacements = IndexMap::new();

        let mut declared = IndexSet::new();
        let mut free = IndexSet::new();
        taken_block.collect_free_idents(&mut declared, &mut free);

        // for each free ident that needs cloning, clone it

        for ident in free {
            let local = &self
                .locals
                .get(&ident)
                .expect("Local should exist for free ident");

            if self.ctx.is_type_copy(local.ty) {
                continue;
            }
            let cloned = ident.mck_prefixed(&format!("cloned_{}", self.next_cloned_id));
            let cloned_local = WSsaLocal {
                ident: cloned.clone(),
                original: ident.clone(),
                ty: local.ty,
            };
            self.locals.insert(cloned.clone(), cloned_local.clone());
            self.added_locals.push(cloned_local);
            self.next_cloned_id += 1;
            added_start_stmts.push(WStmt::Assign(WStmtAssign {
                left: cloned.clone(),
                right: WExpr::Call(WExprLowCall::StdCloneValue(ident.clone())),
            }));
            replacements.insert(ident, cloned);
        }

        // replace the idents that needed cloning with cloned versions

        taken_block.process_idents_mut(&mut |ident| {
            if let Some(replacement) = replacements.get(ident) {
                *ident = replacement.clone()
            }
        });

        // make sure the cloning statements are at the start

        added_start_stmts.append(&mut taken_block.stmts);
        taken_block.stmts = added_start_stmts;

        // then, process the block

        let (taken_block, not_taken_block) = self.process_taken_branch_block(taken_block);

        WStmtIf {
            condition: WIfCondition {
                polarity: YAbstrIfPolarity(polarity),
                ident: condition.clone(),
            },
            then_block: taken_block,
            else_block: not_taken_block,
        }
    }

    fn process_taken_branch_block(
        &mut self,
        taken_block: WBlock<YIr>,
    ) -> (WBlock<YAbstr>, WBlock<YAbstr>) {
        // change Taken statements to MaybeTaken and also add them changed to NotTaken to else block
        // eliminate the NotTaken statements
        let mut taken_stmts = Vec::new();
        let mut not_taken_stmts = Vec::new();

        for stmt in taken_block.stmts {
            let stmt_assign = match stmt {
                WStmt::Assign(stmt_assign) => stmt_assign,
                WStmt::If(stmt_if) => {
                    taken_stmts.extend(self.fold_if(stmt_if));
                    continue;
                }
            };

            let taken = match stmt_assign.right {
                WExpr::Call(WExprLowCall::PhiTaken(ident)) => ident,
                WExpr::Call(WExprLowCall::PhiNotTaken) => {
                    // eliminate NotTaken, do not retain the statement
                    continue;
                }
                _ => {
                    // does not concern itself with phi taken / not taken
                    // fold and retain statement in taken
                    taken_stmts.extend(self.fold_stmt(WStmt::Assign(stmt_assign)));
                    continue;
                }
            };

            // this was Taken, retain
            taken_stmts.push(WStmt::Assign(WStmtAssign {
                left: stmt_assign.left.clone(),
                right: WExpr::Call(WExprLowCall::PhiTaken(taken)),
            }));

            // also add as NotTaken to the else block
            not_taken_stmts.push(WStmt::Assign(WStmtAssign {
                left: stmt_assign.left,
                right: WExpr::Call(WExprLowCall::PhiNotTaken),
            }));
        }

        (
            WBlock { stmts: taken_stmts },
            WBlock {
                stmts: not_taken_stmts,
            },
        )
    }
}
