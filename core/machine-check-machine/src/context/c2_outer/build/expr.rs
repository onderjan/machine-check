use std::str::FromStr;

use machine_check_common::ir_common::{IrStdBinaryOp, IrStdUnaryOp};
use syn::{
    punctuated::Punctuated, token::Comma, Expr, ExprBinary, ExprCall, ExprField, ExprIndex,
    ExprMethodCall, ExprReference, ExprStruct, ExprUnary, Member, Path, TypePath, UnOp,
};
use syn_path::path;

use crate::{
    context::{c2_outer::build::FunctionFolder, lexical::WLexicalContext},
    util::{create_expr_call, create_expr_ident, create_expr_path, ArgType},
    wir::{
        WArrayBaseExpr, WBlock, WCall, WExpr, WExprField, WExprHighCall, WExprLit, WExprReference,
        WExprStruct, WIdent, WIfCondition, WIndexedExpr, WIndexedIdent, WInferenceType,
        WMacroableStmt, WMethodCall, WNoIfPolarity, WSpan, WStdBinary, WStdUnary, WStmtAssign,
        WStmtIf, WType, WTypeId, YTac,
    },
    Error, ErrorType, Errors,
};

impl FunctionFolder<'_> {
    pub fn build_right_expr(
        &mut self,
        expr: Expr,
        stmts: &mut Vec<WMacroableStmt<YTac>>,
    ) -> Result<WIndexedExpr<WTypeId, WExprHighCall<WTypeId>>, Errors> {
        RightExprFolder {
            fn_folder: self,
            stmts,
        }
        .build_right_expr(expr)
    }

    pub fn force_right_expr_to_ident(
        &mut self,
        expr: Expr,
        stmts: &mut Vec<WMacroableStmt<YTac>>,
    ) -> Result<WIdent, Errors> {
        {
            RightExprFolder {
                fn_folder: self,
                stmts,
            }
            .force_ident(expr)
        }
    }
}

struct RightExprFolder<'a, 'b, 'c> {
    fn_folder: &'a mut FunctionFolder<'b>,
    stmts: &'c mut Vec<WMacroableStmt<YTac>>,
}

impl RightExprFolder<'_, '_, '_> {
    pub fn build_right_expr(
        &mut self,
        expr: Expr,
    ) -> Result<WIndexedExpr<WTypeId, WExprHighCall<WTypeId>>, Errors> {
        Ok(match expr {
            Expr::Call(expr_call) => {
                WIndexedExpr::NonIndexed(WExpr::Call(self.build_right_expr_call(expr_call)?))
            }
            Expr::MethodCall(method_call) => WIndexedExpr::NonIndexed(WExpr::Call(
                self.build_right_expr_method_call(method_call)?,
            )),
            Expr::Field(expr_field) => {
                WIndexedExpr::NonIndexed(WExpr::Field(self.build_right_expr_field(expr_field)?))
            }
            Expr::Path(_) => {
                WIndexedExpr::NonIndexed(WExpr::Move(self.fn_folder.build_expr_as_ident(expr)?))
            }
            Expr::Struct(expr_struct) => {
                WIndexedExpr::NonIndexed(WExpr::Struct(self.build_right_expr_struct(expr_struct)?))
            }
            Expr::Reference(expr_reference) => WIndexedExpr::NonIndexed(WExpr::Reference(
                self.build_right_expr_reference(expr_reference)?,
            )),
            Expr::Lit(expr_lit) => WIndexedExpr::NonIndexed(WExpr::Lit(WExprLit {
                lit: expr_lit.lit,
                negated: false,
            })),
            Expr::Index(expr_index) => self.build_right_expr_index(expr_index)?,
            Expr::Binary(expr_binary) => self.build_binary(expr_binary)?,
            Expr::Unary(expr_unary) => {
                // handle negation of literal specially
                if let UnOp::Neg(_) = expr_unary.op {
                    if let Expr::Lit(expr_lit) = *expr_unary.expr {
                        return Ok(WIndexedExpr::NonIndexed(WExpr::Lit(WExprLit {
                            lit: expr_lit.lit,
                            negated: true,
                        })));
                    }
                }

                self.build_unary(expr_unary)?
            }
            Expr::Paren(expr_paren) => {
                // just fold the inside
                self.build_right_expr(*expr_paren.expr)?
            }
            Expr::Group(expr_group) => {
                // just fold the inside
                self.build_right_expr(*expr_group.expr)?
            }
            _ => return Err(Error::unsupported_syn_construct("Expression kind", &expr).into()),
        })
    }

    fn build_right_expr_call(
        &mut self,
        expr_call: ExprCall,
    ) -> Result<WExprHighCall<WTypeId>, Errors> {
        let Expr::Path(expr_path) = &*expr_call.func else {
            return Err(
                Error::unsupported_syn_construct("Non-path function operand", &expr_call).into(),
            );
        };
        if expr_path.qself.is_some() {
            return Err(Error::unsupported_syn_construct(
                "Qualified self in function operand",
                &expr_path,
            )
            .into());
        }

        let fn_path = &expr_path.path;

        let mut nongeneric_path_string = if fn_path.leading_colon.is_some() {
            String::from("::")
        } else {
            String::new()
        };

        let mut first = true;

        for pair in fn_path.segments.pairs() {
            if first {
                first = false;
            } else {
                nongeneric_path_string += "::";
            }
            let segment = pair.into_value();
            nongeneric_path_string += &segment.ident.to_string();
        }

        if let Ok(unary_op) = IrStdUnaryOp::from_str(&nongeneric_path_string) {
            return self.create_std_unary(unary_op, fn_path, expr_call.args);
        }
        if let Ok(binary_op) = IrStdBinaryOp::from_str(&nongeneric_path_string) {
            return self.create_std_binary(binary_op, fn_path, expr_call.args);
        }
        let wir_fn_path = self
            .fn_folder
            .ctx
            .fold_partial_path(fn_path.clone(), &WLexicalContext::new())?;
        // ensure it is not a local-scope ident
        if wir_fn_path.leading_colon.is_none() && wir_fn_path.segments.len() == 1 {
            let ident = &wir_fn_path.segments[0].ident;
            if self.fn_folder.lookup_local_ident(ident).is_some() {
                return Err(Error::unsupported_syn_construct(
                    "Local ident as function operand",
                    &fn_path,
                )
                .into());
            }
        }

        let wir_fn_path = if let Some(self_ty) = self.fn_folder.lexical_context.self_ty() {
            let WInferenceType::Inferred(WType::Path(self_ty_path)) =
                &self.fn_folder.ctx.types[self_ty.index()]
            else {
                panic!("Self type should be a path");
            };

            wir_fn_path.resolve_self(self_ty_path)
        } else {
            wir_fn_path
        };

        let args = Errors::flat_result(
            expr_call
                .args
                .into_iter()
                .map(|arg| self.force_ident(arg))
                .collect(),
        )?;

        Ok(WExprHighCall::Call(WCall {
            fn_path: wir_fn_path,
            args,
        }))
    }

    fn build_right_expr_method_call(
        &mut self,
        method_call: ExprMethodCall,
    ) -> Result<WExprHighCall<WTypeId>, Errors> {
        if method_call.turbofish.is_some() {
            return Err(
                Error::unsupported_syn_construct("Turbofish in method call", &method_call).into(),
            );
        }

        // unlike normal calls, the receiver here is an expression, force it to ident
        let receiver = self.force_ident(*method_call.receiver)?;
        let method = WIdent::from_syn_ident(method_call.method);

        let args = Errors::flat_result(
            method_call
                .args
                .into_iter()
                .map(|arg| self.force_ident(arg))
                .collect(),
        )?;

        Ok(WExprHighCall::MethodCall(WMethodCall {
            receiver,
            method,
            args,
        }))
    }

    fn create_std_unary(
        &mut self,
        op: IrStdUnaryOp,
        fn_path: &Path,
        args: Punctuated<Expr, Comma>,
    ) -> Result<WExprHighCall<WTypeId>, Errors> {
        Self::assure_nongeneric_fn_path(fn_path)?;
        let operand = self.parse_single_ident_arg(args)?;
        Ok(WExprHighCall::StdUnary(WStdUnary { op, operand }))
    }

    fn create_std_binary(
        &mut self,
        op: IrStdBinaryOp,
        fn_path: &Path,
        args: Punctuated<Expr, Comma>,
    ) -> Result<WExprHighCall<WTypeId>, Errors> {
        Self::assure_nongeneric_fn_path(fn_path)?;
        let (a, b) = self.parse_two_ident_args(args)?;
        Ok(WExprHighCall::StdBinary(WStdBinary { op, a, b }))
    }

    fn parse_single_ident_arg(&mut self, args: Punctuated<Expr, Comma>) -> Result<WIdent, Errors> {
        if args.len() != 1 {
            return Err(Error::new(
                ErrorType::IllegalConstruct(String::from("Exactly 1 argument expected")),
                WSpan::from_syn(&args),
            )
            .into());
        };
        self.force_ident(args.into_iter().next().unwrap())
    }

    fn parse_two_ident_args(
        &mut self,
        args: Punctuated<Expr, Comma>,
    ) -> Result<(WIdent, WIdent), Errors> {
        if args.len() != 2 {
            return Err(Error::new(
                ErrorType::IllegalConstruct(String::from("Exactly 2 arguments expected")),
                WSpan::from_syn(&args),
            )
            .into());
        };
        let mut iter = args.into_iter();
        let a = self.force_ident(iter.next().unwrap())?;
        let b = self.force_ident(iter.next().unwrap())?;
        Ok((a, b))
    }

    fn assure_nongeneric_fn_path(fn_path: &Path) -> Result<(), Error> {
        for segment in &fn_path.segments {
            if !segment.arguments.is_none() {
                return Err(Error::unsupported_construct(
                    "Unexpected generics",
                    WSpan::from_syn(segment),
                ));
            };
        }
        Ok(())
    }

    fn build_right_expr_field(&mut self, expr_field: ExprField) -> Result<WExprField, Errors> {
        let base = self.fn_folder.build_expr_as_ident(*expr_field.base)?;
        let member = Self::extract_member(expr_field.member)?;
        Ok(WExprField { base, member })
    }

    fn build_right_expr_struct(
        &mut self,
        expr_struct: ExprStruct,
    ) -> Result<WExprStruct<WTypeId>, Errors> {
        if expr_struct.qself.is_some() {
            return Err(Error::unsupported_construct(
                "Quantified self",
                WSpan::from_syn(&expr_struct),
            )
            .into());
        }
        if expr_struct.rest.is_some() {
            return Err(Error::unsupported_construct(
                "Struct expressions with base",
                WSpan::from_syn(&expr_struct.rest),
            )
            .into());
        }

        let mut args = Vec::new();
        for field in expr_struct.fields {
            let member_ident = Self::extract_member(field.member)?;
            let member_value = self.force_ident(field.expr)?;
            args.push((member_ident, member_value))
        }

        let ty = WType::Path(self.fn_folder.ctx.fold_type_path(
            TypePath {
                qself: None,
                path: expr_struct.path,
            },
            &WLexicalContext::new(),
        )?);
        let ty = self.fn_folder.ctx.new_known_type_id(ty);

        Ok(WExprStruct { ty, fields: args })
    }

    fn build_right_expr_reference(
        &mut self,
        expr_reference: ExprReference,
    ) -> Result<WExprReference, Errors> {
        Ok(match *expr_reference.expr {
            Expr::Path(expr_path) => {
                WExprReference::Ident(self.fn_folder.build_expr_as_ident(Expr::Path(expr_path))?)
            }
            Expr::Field(expr_field) => {
                let member = Self::extract_member(expr_field.member)?;
                WExprReference::Field(WExprField {
                    base: self.force_ident(*expr_field.base)?,
                    member,
                })
            }
            _ => {
                return Err(Error::unsupported_construct(
                    "Expression kind inside reference",
                    WSpan::from_syn(&expr_reference.expr),
                )
                .into())
            }
        })
    }

    fn build_right_expr_index(
        &mut self,
        expr_index: ExprIndex,
    ) -> Result<WIndexedExpr<WTypeId, WExprHighCall<WTypeId>>, Errors> {
        let array_base = match *expr_index.expr {
            Expr::Path(expr_path) => {
                WArrayBaseExpr::Ident(self.fn_folder.build_expr_as_ident(Expr::Path(expr_path))?)
            }
            Expr::Field(expr_field) => {
                let field_base = self.force_ident(*expr_field.base)?;
                let member = Self::extract_member(expr_field.member)?;
                WArrayBaseExpr::Field(WExprField {
                    base: field_base,
                    member,
                })
            }
            _ => {
                return Err(Error::unsupported_construct(
                    "Expression kind as array base",
                    WSpan::from_syn(&expr_index.expr),
                )
                .into())
            }
        };
        let index_ident = self.force_ident(*expr_index.index)?;

        Ok(WIndexedExpr::Indexed(array_base, index_ident))
    }

    fn extract_member(member: Member) -> Result<WIdent, Error> {
        match member {
            Member::Named(ident) => Ok(WIdent::from_syn_ident(ident)),
            Member::Unnamed(index) => Err(Error::unsupported_construct(
                "Unnamed members",
                WSpan::from_syn(&index),
            )),
        }
    }

    fn force_ident(&mut self, expr: Expr) -> Result<WIdent, Errors> {
        // try to fold the expression as ident first
        if let Ok(ident) = self.fn_folder.build_expr_as_ident(expr.clone()) {
            return Ok(ident);
        }
        self.move_through_temp(expr)
    }

    fn move_through_temp(&mut self, expr: Expr) -> Result<WIdent, Errors> {
        let expr_span = WSpan::from_syn(&expr);
        // process the expression first before moving it through temporary
        let expr = match expr {
            syn::Expr::Path(_) => {
                // just fold as ident
                return self.fn_folder.build_expr_as_ident(expr);
            }
            syn::Expr::Paren(paren) => {
                // move statement in parentheses
                return self.move_through_temp(*paren.expr);
            }
            _ => {
                // fold the expression normally
                // so that nested expressions are properly converted to SSA
                self.build_right_expr(expr)?
            }
        };

        // create a temporary variable
        let tmp_ident = self
            .fn_folder
            .ident_creator
            .create_temporary_ident(expr_span, ());
        // add assignment statement; the temporary is only assigned to once here
        self.stmts.push(WMacroableStmt::Assign(WStmtAssign {
            left: WIndexedIdent::NonIndexed(tmp_ident.clone()),
            right: expr,
        }));

        // return the temporary variable ident
        Ok(tmp_ident)
    }

    fn force_assign_to_temp(&mut self, expr: Expr) -> Result<WIdent, Errors> {
        // create a temporary variable
        let expr_span = WSpan::from_syn(&expr);
        let tmp_ident = self
            .fn_folder
            .ident_creator
            .create_temporary_ident(expr_span, ());
        // fold expression
        let expr = self.build_right_expr(expr)?;
        // add assignment statement; the temporary is only assigned to once here
        self.stmts.push(WMacroableStmt::Assign(WStmtAssign {
            left: WIndexedIdent::NonIndexed(tmp_ident.clone()),
            right: expr,
        }));

        // return the temporary variable ident
        Ok(tmp_ident)
    }

    fn build_unary(
        &mut self,
        expr_unary: ExprUnary,
    ) -> Result<WIndexedExpr<WTypeId, WExprHighCall<WTypeId>>, Errors> {
        let path = match expr_unary.op {
            syn::UnOp::Deref(_) => {
                return Err(Error::unsupported_syn_construct("Dereference", &expr_unary.op).into())
            }
            syn::UnOp::Not(_) => path!(::std::ops::Not::not),
            syn::UnOp::Neg(_) => path!(::std::ops::Neg::neg),
            _ => {
                return Err(
                    Error::unsupported_syn_construct("Unary operator", &expr_unary.op).into(),
                );
            }
        };
        // construct the call
        let call = create_expr_call(
            create_expr_path(path),
            vec![(ArgType::Normal, *expr_unary.expr)],
        );
        // fold it
        self.build_right_expr(call)
    }

    fn build_binary(
        &mut self,
        expr_binary: ExprBinary,
    ) -> Result<WIndexedExpr<WTypeId, WExprHighCall<WTypeId>>, Errors> {
        let call_func = match expr_binary.op {
            syn::BinOp::Add(_) => path!(::std::ops::Add::add),
            syn::BinOp::Sub(_) => path!(::std::ops::Sub::sub),
            syn::BinOp::Mul(_) => path!(::std::ops::Mul::mul),
            syn::BinOp::Div(_) => path!(::std::ops::Div::div),
            syn::BinOp::Rem(_) => path!(::std::ops::Rem::rem),
            syn::BinOp::And(_) => {
                return self.build_short_circuiting(true, *expr_binary.left, *expr_binary.right);
            }
            syn::BinOp::Or(_) => {
                return self.build_short_circuiting(false, *expr_binary.left, *expr_binary.right);
            }
            syn::BinOp::BitAnd(_) => path!(::std::ops::BitAnd::bitand),
            syn::BinOp::BitOr(_) => path!(::std::ops::BitOr::bitor),
            syn::BinOp::BitXor(_) => path!(::std::ops::BitXor::bitxor),
            syn::BinOp::Shl(_) => path!(::std::ops::Shl::shl),
            syn::BinOp::Shr(_) => path!(::std::ops::Shr::shr),
            syn::BinOp::Eq(_) => path!(::std::cmp::PartialEq::eq),
            syn::BinOp::Ne(_) => path!(::std::cmp::PartialEq::ne),
            syn::BinOp::Lt(_) => path!(::std::cmp::PartialOrd::lt),
            syn::BinOp::Le(_) => path!(::std::cmp::PartialOrd::le),
            syn::BinOp::Gt(_) => path!(::std::cmp::PartialOrd::gt),
            syn::BinOp::Ge(_) => path!(::std::cmp::PartialOrd::ge),
            syn::BinOp::AddAssign(_)
            | syn::BinOp::SubAssign(_)
            | syn::BinOp::MulAssign(_)
            | syn::BinOp::DivAssign(_)
            | syn::BinOp::RemAssign(_)
            | syn::BinOp::BitXorAssign(_)
            | syn::BinOp::BitAndAssign(_)
            | syn::BinOp::BitOrAssign(_)
            | syn::BinOp::ShlAssign(_)
            | syn::BinOp::ShrAssign(_) => {
                return Err(Error::unsupported_syn_construct(
                    "Assignment operators",
                    &expr_binary.op,
                )
                .into())
            }
            _ => {
                return Err(
                    Error::unsupported_syn_construct("Binary operator", &expr_binary.op).into(),
                )
            }
        };

        // create the call and fold it
        let call = create_expr_call(
            create_expr_path(call_func),
            vec![
                (ArgType::Normal, *expr_binary.left),
                (ArgType::Normal, *expr_binary.right),
            ],
        );

        self.build_right_expr(call)
    }

    fn build_short_circuiting(
        &mut self,
        is_and: bool,
        left: Expr,
        right: Expr,
    ) -> Result<WIndexedExpr<WTypeId, WExprHighCall<WTypeId>>, Errors> {
        let left = self.force_ident(left)?;
        let right = self.force_ident(right)?;

        // convert left && right to something like
        // let mut tmp_result = left;
        // if left {
        //   tmp_result = right;
        // } else {}

        // convert left || right to something like
        // let mut tmp_result = left;
        // if left {} else {
        //   tmp_result = right;
        //}

        // the temporary must be force-assigned
        let tmp_result = self.force_assign_to_temp(create_expr_ident(left.to_syn()))?;

        let right_assign = WMacroableStmt::Assign(WStmtAssign {
            left: WIndexedIdent::NonIndexed(tmp_result.clone()),
            right: WIndexedExpr::NonIndexed(WExpr::Move(right)),
        });
        let right_assign_block = WBlock {
            stmts: vec![right_assign],
        };
        let empty_block = WBlock { stmts: Vec::new() };

        let (then_block, else_block) = if is_and {
            (right_assign_block, empty_block)
        } else {
            (empty_block, right_assign_block)
        };

        self.stmts.push(WMacroableStmt::If(WStmtIf {
            condition: WIfCondition {
                polarity: WNoIfPolarity,
                ident: left,
            },
            then_block,
            else_block,
        }));

        // return tmp_result
        Ok(WIndexedExpr::NonIndexed(WExpr::Move(tmp_result)))
    }
}
