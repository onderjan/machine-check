use machine_check_common::ir_common::{IrMckBinaryOp, IrMckUnaryOp, IrStdBinaryOp, IrStdUnaryOp};
use std::fmt::Debug;
use syn::{
    punctuated::Punctuated, token::Paren, Expr, ExprCall, ExprMethodCall, ExprPath, Token, Type,
};

use crate::{
    util::{create_expr_ident, create_expr_path, fill_turbofish, path_matches_global_names},
    wir::{WGenericPath, WGenericPathSegment, WSpan},
};

use super::{IntoTypedSyn, WIdent};

mod low;

pub use low::*;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WCall<T: Clone> {
    pub fn_path: WGenericPath<T>,
    pub args: Vec<WIdent>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WMethodCall {
    pub receiver: WIdent,
    pub method: WIdent,
    pub args: Vec<WIdent>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum WExprHighCall<T: Clone> {
    Call(WCall<T>),
    MethodCall(WMethodCall),
    StdUnary(WStdUnary),
    StdBinary(WStdBinary),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WStdUnary {
    pub op: IrStdUnaryOp,
    pub operand: WIdent,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WStdBinary {
    pub op: IrStdBinaryOp,
    pub a: WIdent,
    pub b: WIdent,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WMckUnary {
    pub op: IrMckUnaryOp,
    pub operand: WIdent,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WMckBinary {
    pub op: IrMckBinaryOp,
    pub a: WIdent,
    pub b: WIdent,
}

impl<T: Clone> IntoTypedSyn<T, Expr> for WCall<T> {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> Expr {
        // the function path is in expression context, add turbofish
        let mut fn_path = self.fn_path.into_typed_syn(&type_fn);
        fill_turbofish(&mut fn_path);

        let mut args = Punctuated::from_iter(
            self.args
                .into_iter()
                .map(|ident| create_expr_ident(ident.into())),
        );

        // kludge CBound
        if path_matches_global_names(&fn_path, &["mck", "forward", "Bitvector", "new"]) {
            args.push(create_expr_path(syn_path::path!(::mck::misc::CBound)));
        }

        if path_matches_global_names(&fn_path, &["mck", "forward", "Array", "new_filled"]) {
            args.insert(0, create_expr_path(syn_path::path!(::mck::misc::CBound)));
        }

        Expr::Call(ExprCall {
            attrs: Vec::new(),
            func: Box::new(Expr::Path(ExprPath {
                attrs: vec![],
                path: fn_path,
                qself: None,
            })),
            paren_token: Paren::default(),
            args,
        })
    }
}

impl<T: Clone> IntoTypedSyn<T, Expr> for WMethodCall {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> Expr {
        let receiver = self.receiver.into_typed_syn(type_fn);
        let method = self.method.to_syn();

        let args = Punctuated::from_iter(
            self.args
                .into_iter()
                .map(|ident| create_expr_ident(ident.into())),
        );

        let span = self.method.span().first();

        Expr::MethodCall(ExprMethodCall {
            attrs: Vec::new(),
            receiver: Box::new(receiver),
            dot_token: Token![.](span),
            method,
            turbofish: None,
            paren_token: Default::default(),
            args,
        })
    }
}

fn construct_call_fn_path<T: Clone>(fn_operand: String) -> WGenericPath<T> {
    let span = WSpan::call_site();
    let without_leading = fn_operand
        .strip_prefix("::")
        .expect("Special function operand should have a leading prefix");
    let segments: Vec<WGenericPathSegment<T>> = without_leading
        .split("::")
        .map(|segment| WGenericPathSegment {
            ident: WIdent::new(String::from(segment), span),
            generics: None,
        })
        .collect();
    WGenericPath {
        leading_colon: Some(span),
        segments,
    }
}

impl<T: Clone> IntoTypedSyn<T, Expr> for WExprHighCall<T> {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> Expr {
        let (fn_operand, args) = match self {
            WExprHighCall::Call(call) => return call.into_typed_syn(type_fn),
            WExprHighCall::StdUnary(call) => {
                let operation = call.op.to_string();
                (operation, vec![call.operand])
            }
            WExprHighCall::StdBinary(call) => {
                let operation = call.op.to_string();
                (operation, vec![call.a, call.b])
            }
            WExprHighCall::MethodCall(method_call) => return method_call.into_typed_syn(type_fn),
        };
        let fn_path = construct_call_fn_path(fn_operand);
        WCall { fn_path, args }.into_typed_syn(type_fn)
    }
}
