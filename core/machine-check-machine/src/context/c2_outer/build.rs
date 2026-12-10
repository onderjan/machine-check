use indexmap::IndexMap;
use syn::{spanned::Spanned, Block, Expr, Stmt, Token};

use crate::{
    context::{lexical::WLexicalContext, WInferenceContext, WOuterContext},
    util::IdentCreator,
    wir::{
        WBlock, WFnArg, WIdent, WItemFn, WItemFnBody, WMacroableStmt, WOptItemFnBody, WSpan,
        WTacLocal, WTypeId, YBuild, YTac,
    },
    Error, Errors,
};

mod expr;
mod stmt;

impl WOuterContext {
    pub fn build(
        mut self,
        optional_params: &IndexMap<WIdent, WTypeId>,
    ) -> Result<WInferenceContext, Errors> {
        let mut lexical_context = WLexicalContext::new();

        let definitions = self.definitions.clone().map_functions(|_, func| {
            self.build_function(&mut lexical_context, func, optional_params.clone())
                .map(Some)
        })?;

        let boolean_type_id = self.new_bool();
        let panic_type_id = self.new_bitvector(Some(32));

        Ok(WInferenceContext::new(
            definitions,
            self.types,
            boolean_type_id,
            panic_type_id,
        ))
    }

    fn build_function(
        &mut self,
        lexical_context: &mut WLexicalContext,
        item_fn: WItemFn<YBuild>,
        optional_params: IndexMap<WIdent, WTypeId>,
    ) -> Result<WItemFn<YTac>, Errors> {
        let self_ty = item_fn.impl_self_ty;

        lexical_context.with_opt_self_ty(self_ty, |lexical_context| {
            FunctionFolder {
                ctx: self,
                lexical_context,
                ident_creator: IdentCreator::new(String::from("")),
                scopes: Vec::new(),
                local_types: IndexMap::new(),
                next_scope_id: 0,
                next_unique_id: 0,
                optional_params,
                added_params: IndexMap::new(),
            }
            .fold(item_fn)
        })
    }
}

struct FunctionScope {
    local_map: IndexMap<WIdent, WIdent>,
}

struct FunctionFolder<'a> {
    ctx: &'a mut WOuterContext,
    lexical_context: &'a mut WLexicalContext,
    ident_creator: IdentCreator<()>,
    local_types: IndexMap<WIdent, WTypeId>,
    scopes: Vec<FunctionScope>,
    next_scope_id: u32,
    next_unique_id: u64,
    optional_params: IndexMap<WIdent, WTypeId>,
    added_params: IndexMap<WIdent, WTypeId>,
}

impl FunctionFolder<'_> {
    pub fn fold(mut self, item: WItemFn<YBuild>) -> Result<WItemFn<YTac>, Errors> {
        let visibility = item.visibility;
        let scope_id = 1;
        let mut outer_scope = FunctionScope {
            local_map: IndexMap::new(),
        };

        let mut signature = item.signature;

        // rename the inputs in the signature and add them to local map
        // this prevents extraneous warnings like unused argument

        for input in &mut signature.inputs {
            // "self" is special, must remain "self"
            let prev_ident = if input.ident.name() != "self" {
                let new_ident = WIdent::new(
                    format!("__mck_arg_{}", input.ident.name()),
                    input.ident.span(),
                );
                std::mem::replace(&mut input.ident, new_ident)
            } else {
                input.ident.clone()
            };

            outer_scope
                .local_map
                .insert(prev_ident, input.ident.clone());
        }

        // add the scope
        self.scopes.push(outer_scope);
        self.next_scope_id = scope_id + 1;

        let Some(body) = item.body.0 else {
            return Ok(WItemFn {
                impl_self_ty: item.impl_self_ty,
                visibility,
                signature,
                body: WOptItemFnBody(None),
            });
        };

        let block_span = WSpan::from_syn(&body);

        let (block, result) = self.build_block(body)?;

        let Some(result) = result else {
            return Err(Errors::single(Error::unsupported_construct(
                "Functions without return statement",
                block_span,
            )));
        };

        // the only local scope remaining should be the outer one
        assert_eq!(self.scopes.len(), 1);

        for (temporary_ident, ()) in self.ident_creator.drain_created_temporaries() {
            let span = temporary_ident.span();
            self.local_types
                .insert(temporary_ident, self.ctx.new_wildcard_id(span));
        }

        let mut locals = Vec::new();

        for (local_ident, local_type) in self.local_types {
            locals.push(WTacLocal {
                ident: local_ident,
                ty: local_type,
            });
        }

        let body = WItemFnBody {
            locals,
            block,
            result,
        };

        for (param_ident, param_ty) in self.added_params {
            signature.inputs.push(WFnArg {
                ident: param_ident,
                ty: param_ty,
            });
        }

        Ok(WItemFn {
            impl_self_ty: item.impl_self_ty,
            visibility,
            signature,
            body: WOptItemFnBody(Some(body)),
        })
    }

    pub fn require_ident(&mut self, expr: Expr) -> Result<WIdent, Errors> {
        let expr_span = WSpan::from_syn(&expr);
        let Expr::Path(expr_path) = expr else {
            return Err(Error::unsupported_syn_construct("Non-path expression", &expr).into());
        };
        if expr_path.qself.is_some() {
            return Err(Error::unsupported_syn_construct("Qualified self", &expr_path).into());
        }

        let path = self
            .ctx
            .fold_partial_path(expr_path.path, &WLexicalContext::new())?;
        let mut segments_iter = path.segments.into_iter();
        if path.leading_colon.is_none() {
            if let Some(first) = segments_iter.next() {
                if segments_iter.next().is_none() {
                    let ident = first.ident;
                    if let Some(local_ident) = self.lookup_local_ident(&ident) {
                        return Ok(local_ident.clone());
                    } else {
                        if let Some(param_ty) = self.optional_params.swap_remove(&ident) {
                            self.added_params.insert(ident.clone(), param_ty);
                        }
                        return Ok(ident);
                    }
                }
            }
        }
        Err(Error::unsupported_construct("Non-ident expression", expr_span).into())
    }

    pub fn lookup_local_ident(&self, ident: &WIdent) -> Option<&WIdent> {
        for scope in self.scopes.iter().rev() {
            if let Some(local_ident) = scope.local_map.get(ident) {
                return Some(local_ident);
            }
        }
        None
    }

    pub fn add_local_ident(
        &mut self,
        scope_id: u32,
        original_ident: WIdent,
        ty: WTypeId,
    ) -> WIdent {
        let locally_unique_ident = self.add_scoped_ident(scope_id, original_ident);
        self.local_types.insert(locally_unique_ident.clone(), ty);
        locally_unique_ident
    }

    fn add_scoped_ident(&mut self, scope_id: u32, original_ident: WIdent) -> WIdent {
        // make the ident locally unique
        let unique_ident =
            original_ident.mck_prefixed(&format!("scope_{}_{}", scope_id, self.next_unique_id));
        self.next_unique_id += 1;
        let our_scope = self
            .scopes
            .last_mut()
            .expect("There should be a last local scope when adding ident");
        our_scope
            .local_map
            .insert(original_ident, unique_ident.clone());
        unique_ident
    }

    pub fn build_block(&mut self, block: Block) -> Result<(WBlock<YTac>, Option<WIdent>), Errors> {
        // push a local scope
        let scope_id = self.next_scope_id;
        self.next_scope_id = self
            .next_scope_id
            .checked_add(1)
            .expect("Scope id should not overflow");
        self.scopes.push(FunctionScope {
            local_map: IndexMap::new(),
        });

        let mut orig_stmts = block.stmts;

        let result_expr = if let Some(last_stmt) = orig_stmts.pop() {
            if let Stmt::Expr(last_expr, None) = last_stmt {
                if matches!(last_expr, Expr::Block(_) | Expr::If(_)) {
                    // blocks and if conditions do not support returns now
                    // so we can re-push it converted to statement
                    // this avoids needing to add a semicolon if it is the last in the block
                    let span = last_expr.span();
                    orig_stmts.push(Stmt::Expr(last_expr, Some(Token![;](span))));
                    None
                } else {
                    // is a result expression
                    Some(last_expr)
                }
            } else {
                // is not an expression, push back
                orig_stmts.push(last_stmt);
                None
            }
        } else {
            None
        };

        let mut expr_folder = ExprFolder {
            fn_folder: self,
            stmts: Vec::new(),
        };

        let mut errors = Vec::new();

        for orig_stmt in orig_stmts {
            match expr_folder.build_stmt(scope_id, orig_stmt) {
                Ok(()) => {}
                Err(err) => errors.push(err),
            }
        }

        let return_ident =
            // has a return statement
            if let Some(result_expr) = result_expr {
                match expr_folder.force_ident(result_expr) {
                    Ok(ident) => Some(ident),
                    Err(err) => {
                        errors.push(err);
                        // the None value will never propagate out of the function
                        None
                    },
                }
            } else {
                None
            };

        Errors::errors_vec_to_result(errors)?;

        let stmts = expr_folder.stmts;

        // pop the local scope, it should exist
        assert!(self.scopes.pop().is_some());

        Ok((WBlock { stmts }, return_ident))
    }
}

struct ExprFolder<'a, 'b> {
    fn_folder: &'a mut FunctionFolder<'b>,
    stmts: Vec<WMacroableStmt<YTac>>,
}
