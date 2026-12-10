use syn::{spanned::Spanned, Expr, ExprIndex, ExprParen, ExprUnary, Token, Type, UnOp};

use crate::{
    util::{create_expr_field_named, create_expr_ident},
    wir::{IntoTypedSyn, WIdent},
};
use std::fmt::Debug;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum WProjection {
    Deref,
    Field(WIdent),
    Index(WIdent),
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct WPlace {
    pub base: WIdent,
    pub projections: Vec<WProjection>,
}

impl WPlace {
    pub fn from_ident(ident: WIdent) -> Self {
        Self {
            base: ident,
            projections: Vec::new(),
        }
    }
}

impl<T: Clone> IntoTypedSyn<T, Expr> for WPlace {
    fn into_typed_syn(self, _type_fn: &impl Fn(T) -> Type) -> Expr {
        let mut expr = create_expr_ident(self.base.to_syn());
        for projection in self.projections {
            expr = match projection {
                WProjection::Deref => {
                    let expr = Expr::Unary(ExprUnary {
                        attrs: Vec::new(),
                        op: UnOp::Deref(Token![*](expr.span())),
                        expr: Box::new(expr),
                    });
                    // put in parentheses before returning
                    Expr::Paren(ExprParen {
                        attrs: Vec::new(),
                        paren_token: Default::default(),
                        expr: Box::new(expr),
                    })
                }
                WProjection::Field(ident) => create_expr_field_named(expr, ident.to_syn()),
                WProjection::Index(ident) => Expr::Index(ExprIndex {
                    attrs: Vec::new(),
                    expr: Box::new(expr),
                    bracket_token: Default::default(),
                    index: Box::new(create_expr_ident(ident.to_syn())),
                }),
            };
        }
        expr
    }
}

impl Debug for WPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut write = self.base.name().to_string();
        for projection in &self.projections {
            write = match projection {
                WProjection::Deref => {
                    // put in parentheses for clarity
                    format!("(*{})", write)
                }
                WProjection::Field(ident) => format!("{}.{}", write, ident.name()),
                WProjection::Index(ident) => format!("{}[{}]", write, ident.name()),
            };
        }
        f.write_str(&write)
    }
}
