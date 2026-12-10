use machine_check_common::iir::ty::ITypeId;
use proc_macro2::Span;
use std::fmt::Debug;
use syn::{
    punctuated::Punctuated, spanned::Spanned, token::Brace, Expr, ExprField, ExprLit,
    ExprReference, ExprStruct, ExprUnary, FieldValue, Index, Lit, Token, Type, TypePath,
};

use crate::{
    util::{create_expr_ident, fill_turbofish},
    wir::{place::WPlace, WExprHighCall, WExprLowCall, WTypeId},
};

use super::{IntoTypedSyn, WIdent};

#[derive(Clone, Hash, PartialEq, Eq)]
pub enum WHighExpr<T: Clone> {
    Place(WPlace),
    Reference { place: WPlace },
    Call(WExprHighCall<T>),
    Struct(WExprStruct<T>),
    Lit(WExprLit),
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub enum WExpr<T: Clone> {
    Move(WIdent),
    Call(WExprLowCall<T>),
    Field(WExprField),
    Struct(WExprStruct<T>),
    Reference(WExprReference),
    Lit(WExprLit),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WExprLit {
    pub lit: Lit,
    pub negated: bool,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WExprField {
    pub base: WIdent,
    pub member: WIdent,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WExprStruct<T> {
    pub ty: T,
    pub fields: Vec<(WIdent, WIdent)>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum WExprReference {
    Ident(WIdent),
    Field(WExprField),
}

impl WExpr<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WExpr<ITypeId> {
        match self {
            WExpr::Move(ident) => WExpr::Move(ident),
            WExpr::Call(call) => WExpr::Call(call.remap(remap_fn)),
            WExpr::Field(expr) => WExpr::Field(WExprField {
                base: expr.base,
                member: expr.member,
            }),
            WExpr::Struct(expr) => WExpr::Struct(WExprStruct {
                ty: remap_fn(expr.ty),
                fields: expr.fields,
            }),
            WExpr::Reference(expr) => WExpr::Reference(expr),
            WExpr::Lit(expr) => WExpr::Lit(expr),
        }
    }
}

impl<T: Clone> IntoTypedSyn<T, Expr> for WExpr<T> {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> Expr {
        let span = Span::call_site();
        match self {
            WExpr::Move(ident) => create_expr_ident(ident.into()),
            WExpr::Call(expr) => expr.into_typed_syn(type_fn),
            WExpr::Field(expr) => Expr::Field(ExprField {
                attrs: Vec::new(),
                base: Box::new(create_expr_ident(expr.base.into())),
                dot_token: Token![.](span),
                member: into_member(expr.member),
            }),
            WExpr::Struct(expr) => {
                let mut fields = Punctuated::new();

                for (name, value) in expr.fields {
                    fields.push(FieldValue {
                        attrs: Vec::new(),
                        member: into_member(name),
                        colon_token: Some(Token![:](span)),
                        expr: create_expr_ident(value.into()),
                    });
                }

                let Type::Path(TypePath {
                    qself: None,
                    path: mut struct_path,
                }) = type_fn(expr.ty)
                else {
                    panic!("Struct expr type should be a path");
                };

                // the struct path is in expression context, add turbofish
                fill_turbofish(&mut struct_path);

                Expr::Struct(ExprStruct {
                    attrs: Vec::new(),
                    qself: None,
                    path: struct_path,
                    brace_token: Brace::default(),
                    fields,
                    dot2_token: None,
                    rest: None,
                })
            }
            WExpr::Reference(expr) => {
                let inner = match expr {
                    WExprReference::Ident(ident) => create_expr_ident(ident.into()),
                    WExprReference::Field(expr) => Expr::Field(ExprField {
                        attrs: Vec::new(),
                        base: Box::new(create_expr_ident(expr.base.into())),
                        dot_token: Token![.](span),
                        member: into_member(expr.member),
                    }),
                };
                Expr::Reference(ExprReference {
                    attrs: Vec::new(),
                    and_token: Token![&](span),
                    mutability: None,
                    expr: Box::new(inner),
                })
            }
            WExpr::Lit(WExprLit { lit, negated }) => {
                let span = lit.span();
                let lit_expr = Expr::Lit(ExprLit {
                    attrs: Vec::new(),
                    lit,
                });

                if negated {
                    Expr::Unary(ExprUnary {
                        attrs: Vec::new(),
                        op: syn::UnOp::Neg(Token![-](span)),
                        expr: Box::new(lit_expr),
                    })
                } else {
                    lit_expr
                }
            }
        }
    }
}

fn into_member(member_ident: WIdent) -> syn::Member {
    let Ok(parsed) = member_ident.name().parse() else {
        return syn::Member::Named(member_ident.into());
    };
    syn::Member::Unnamed(Index {
        index: parsed,
        span: member_ident.span().first(),
    })
}

impl<T: Clone> IntoTypedSyn<T, Expr> for WHighExpr<T> {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> Expr {
        match self {
            WHighExpr::Place(place) => place.into_typed_syn(type_fn),
            WHighExpr::Call(expr) => expr.into_typed_syn(type_fn),
            WHighExpr::Struct(expr) => WExpr::Struct(expr).into_typed_syn(type_fn),
            WHighExpr::Lit(expr) => WExpr::Lit(expr).into_typed_syn(type_fn),
            WHighExpr::Reference { place } => {
                let place = place.into_typed_syn(type_fn);
                let span = place.span();
                Expr::Reference(ExprReference {
                    attrs: Vec::new(),
                    and_token: Token![&](span),
                    mutability: None,
                    expr: Box::new(place),
                })
            }
        }
    }
}

impl<T: Clone + Debug> Debug for WExpr<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Move(ident) => ident.fmt(f),
            Self::Call(call) => call.fmt(f),
            Self::Field(field) => write!(f, "{:?}.{:?}", field.base, field.member),
            Self::Struct(s) => {
                s.ty.fmt(f)?;
                let mut franz = f.debug_map();
                for (field_name, field_value) in &s.fields {
                    franz.entry(field_name, field_value);
                }
                franz.finish()
            }
            Self::Reference(inner) => write!(f, "&{:?}", inner),
            Self::Lit(WExprLit { lit, negated }) => {
                if *negated {
                    write!(f, "-")?;
                }

                lit.fmt(f)
            }
        }
    }
}

impl<T: Clone + Debug> Debug for WHighExpr<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WHighExpr::Place(place) => place.fmt(f),
            WHighExpr::Reference { place } => {
                f.write_str("&")?;
                place.fmt(f)
            }
            WHighExpr::Call(call) => call.fmt(f),
            WHighExpr::Struct(s) => {
                s.ty.fmt(f)?;
                let mut franz = f.debug_map();
                for (field_name, field_value) in &s.fields {
                    franz.entry(field_name, field_value);
                }
                franz.finish()
            }
            WHighExpr::Lit(WExprLit { lit, negated }) => {
                if *negated {
                    write!(f, "-")?;
                }

                lit.fmt(f)
            }
        }
    }
}
