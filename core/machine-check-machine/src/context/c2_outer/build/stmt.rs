use syn::{
    punctuated::Punctuated, Expr, ExprAssign, ExprIf, ExprLit, ExprMacro, Lit, Pat, Stmt, Token,
    UnOp,
};

use crate::{
    context::{c2_outer::build::ExprFolder, lexical::WLexicalContext},
    util::path_matches_global_names,
    wir::{
        WBlock, WIdent, WIfCondition, WMacroableStmt, WNoIfPolarity, WPanicMacroKind, WPlace,
        WSpan, WStmtAssign, WStmtIf, WStmtPanicMacro,
    },
    Error, ErrorType, Errors,
};

impl super::ExprFolder<'_, '_> {
    pub fn build_stmt(&mut self, scope_id: u32, stmt: Stmt) -> Result<(), Errors> {
        match stmt {
            Stmt::Local(local) => {
                let mut pat = local.pat.clone();
                let ty = if let Pat::Type(pat_type) = pat {
                    let ty = self
                        .fn_folder
                        .ctx
                        .fold_partial_type(*pat_type.ty, &WLexicalContext::new())?;
                    pat = *pat_type.pat;
                    ty
                } else {
                    self.fn_folder.ctx.new_wildcard_id(WSpan::from_syn(&pat))
                };

                let Pat::Ident(left_pat_ident) = pat else {
                    return Err(Errors::single(Error::unsupported_syn_construct(
                        "Non-ident local pattern",
                        &pat,
                    )));
                };
                if left_pat_ident.by_ref.is_some() {
                    return Err(Errors::single(Error::unsupported_syn_construct(
                        "Pattern binding by reference",
                        &left_pat_ident.by_ref,
                    )));
                }
                // mutable patterns are supported
                if let Some((_at, subpat)) = &left_pat_ident.subpat {
                    return Err(Errors::single(Error::unsupported_syn_construct(
                        "Subpatterns",
                        &subpat,
                    )));
                }
                let local_syn_ident = left_pat_ident.ident;
                let local_ident = WIdent::from_syn_ident(local_syn_ident.clone());

                // build the initialiser first if it exists, then add the local ident
                if let Some(init) = local.init {
                    if let Some((else_token, _else_block)) = init.diverge {
                        return Err(Errors::single(Error::unsupported_syn_construct(
                            "Diverging let",
                            &else_token,
                        )));
                    }

                    // build the right expression, then add the local ident,
                    // then add the assignment
                    let right = self.build_right_expr(*init.expr)?;
                    let left = WPlace::from_ident(self.fn_folder.add_local_ident(
                        scope_id,
                        local_ident,
                        ty,
                    ));
                    self.stmts
                        .push(WMacroableStmt::Assign(WStmtAssign { left, right }));
                } else {
                    // just add the local ident
                    self.fn_folder.add_local_ident(scope_id, local_ident, ty);
                }
            }
            Stmt::Expr(stmt_expr, _) => self.build_stmt_expr(stmt_expr)?,
            Stmt::Item(_) => {
                return Err(Errors::single(Error::unsupported_syn_construct(
                    "Items inside function",
                    &stmt,
                )))
            }
            Stmt::Macro(_) => {
                return Err(Errors::single(Error::unsupported_syn_construct(
                    "Macro invocations in statement position",
                    &stmt,
                )))
            }
        };
        Ok(())
    }

    fn build_stmt_expr(&mut self, expr: Expr) -> Result<(), Errors> {
        match expr {
            syn::Expr::Assign(expr) => self.build_assign(expr),
            syn::Expr::If(expr) => self.build_if(expr),
            syn::Expr::Block(expr) => {
                // handle nested blocks
                let (mut block, result) = self.fn_folder.build_block(expr.block)?;
                if let Some(result) = result {
                    return Err(Errors::single(Error::unsupported_construct(
                        "Block statements with result",
                        result.span(),
                    )));
                };
                assert!(result.is_none());
                self.stmts.append(&mut block.stmts);
                Ok(())
            }
            syn::Expr::Macro(expr) => self.build_macro(expr),
            _ => Err(Errors::single(Error::unsupported_syn_construct(
                "Expression kind",
                &expr,
            ))),
        }
    }

    fn build_assign(&mut self, expr: ExprAssign) -> Result<(), Errors> {
        // ensure the left expression is a place expression
        if !is_place_expr(&expr.left) {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Assignment to this expression",
                &expr.left,
            )));
        }

        // build right side first, then the left one as a place expression
        let right = self.build_right_expr(*expr.right)?;
        let left = self.build_place(*expr.left)?;

        self.stmts
            .push(WMacroableStmt::Assign(WStmtAssign { left, right }));
        Ok(())
    }

    fn build_if(&mut self, expr: ExprIf) -> Result<(), Errors> {
        let condition = self.force_ident(*expr.cond)?;

        let then_block = self.fn_folder.build_block(expr.then_branch)?.0;

        let else_stmts = if let Some((_else_token, else_branch)) = expr.else_branch {
            // create a new folder for else statements

            let mut else_folder = ExprFolder {
                fn_folder: self.fn_folder,
                stmts: Vec::new(),
            };
            else_folder.build_stmt_expr(*else_branch)?;
            else_folder.stmts
        } else {
            Vec::new()
        };
        let else_block = WBlock { stmts: else_stmts };

        self.stmts.push(WMacroableStmt::If(WStmtIf {
            condition: WIfCondition {
                polarity: WNoIfPolarity,
                ident: condition,
            },
            then_block,
            else_block,
        }));
        Ok(())
    }

    fn build_macro(&mut self, expr: ExprMacro) -> Result<(), Errors> {
        let mac = expr.mac;
        let kind = if path_matches_global_names(&mac.path, &["std", "panic"]) {
            WPanicMacroKind::Panic
        } else if path_matches_global_names(&mac.path, &["std", "unimplemented"]) {
            WPanicMacroKind::Unimplemented
        } else if path_matches_global_names(&mac.path, &["std", "todo"]) {
            WPanicMacroKind::Todo
        } else {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "This macro",
                &mac.path,
            )));
        };
        let args = match mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
            Ok(args) => args,
            Err(err) => {
                return Err(Errors::single(Error::new(
                    ErrorType::MacroParseError(err),
                    WSpan::from_syn(&mac),
                )))
            }
        };

        if args.len() > 1 {
            return Err(Errors::single(Error::unsupported_construct(
                "Panic-like macro with more than one argument",
                WSpan::from_syn(&mac.path),
            )));
        }

        let msg = if let Some(first_arg) = args.into_iter().next() {
            let Expr::Lit(ExprLit {
                lit: Lit::Str(lit_str),
                ..
            }) = first_arg
            else {
                return Err(Errors::single(Error::new(
                    ErrorType::MacroError(String::from(
                        "The first argument must be a string literal",
                    )),
                    WSpan::from_syn(&first_arg),
                )));
            };

            let value = lit_str.value();

            match kind {
                crate::wir::WPanicMacroKind::Panic => value,
                crate::wir::WPanicMacroKind::Unimplemented => {
                    format!("not implemented: {}", value)
                }
                crate::wir::WPanicMacroKind::Todo => {
                    format!("not yet implemented: {}", value)
                }
            }
        } else {
            String::from(match kind {
                crate::wir::WPanicMacroKind::Panic => "explicit panic",
                crate::wir::WPanicMacroKind::Unimplemented => "not implemented",
                crate::wir::WPanicMacroKind::Todo => "not yet implemented",
            })
        };

        self.stmts
            .push(WMacroableStmt::PanicMacro(WStmtPanicMacro { kind, msg }));
        Ok(())
    }
}

fn is_place_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Path(_) | Expr::Field(_) | Expr::Index(_) => true,
        Expr::Unary(expr) => matches!(expr.op, UnOp::Deref(_)),
        Expr::Group(expr) => is_place_expr(&expr.expr),
        Expr::Paren(expr) => is_place_expr(&expr.expr),
        _ => false,
    }
}
