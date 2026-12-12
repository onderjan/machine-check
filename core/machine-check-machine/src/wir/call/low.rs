use machine_check_common::{iir::ty::ITypeId, ir_common::IrTypeArray};
use proc_macro2::Span;
use std::fmt::Debug;
use syn::{
    punctuated::Punctuated,
    token::{Comma, Paren},
    Expr, ExprCall, ExprLit, ExprPath, Ident, Lit, LitBool, LitInt, Path, PathArguments,
    PathSegment, Token, Type,
};

use crate::{
    util::{create_expr_ident, create_expr_reference},
    wir::{IntoTypedSyn, WTypeId},
};

use super::{WCall, WIdent, WMckBinary, WMckUnary};

#[derive(Clone, Hash, Debug, PartialEq, Eq)]
pub enum WExprLowCall<T: Clone> {
    Call(WCall<T>),
    MckUnary(WMckUnary),
    MckBinary(WMckBinary),
    MckExt(WMckExt),
    MckNew(WMckNew),
    BooleanNew(bool),
    StdClone(WIdent),
    StdCloneValue(WIdent),
    ArrayRead(WArrayRead),
    ArrayWrite(WArrayWrite),
    Phi(WPhi),
    PhiTaken(WPhiTaken),
    PhiNotTaken,
}

#[derive(Clone, Hash, Debug, PartialEq, Eq)]
pub struct WPhi {
    pub condition: WIdent,
    pub then_ident: WIdent,
    pub else_ident: WIdent,
}

#[derive(Clone, Hash, Debug, PartialEq, Eq)]
pub struct WPhiTaken {
    pub ident: WIdent,
    pub condition: WIdent,
}

#[derive(Clone, Hash, Debug, PartialEq, Eq)]
pub enum WMckNew {
    Bitvector(mck::concr::ConcreteBitvector<mck::misc::RBound>),
    BitvectorArray(IrTypeArray, WIdent),
}

#[derive(Clone, Hash, Debug, PartialEq, Eq)]
pub struct WMckExt {
    pub signed: bool,
    pub width: u32,
    pub from: WIdent,
}

/*
#[derive(Clone, Debug, Hash)]
pub struct WBitvectorNew {}

#[derive(Clone, Debug, Hash)]
pub struct WArrayNew {
    pub ty: IrTypeArray,
    pub fill_element: WIdent,
}

#[derive(Clone, Debug, Hash)]
pub struct WHighMckExt {
    pub width: Option<u32>,
    pub from: WIdent,
}

#[derive(Clone, Debug, Hash)]
pub struct WHighStdInto {
    pub signedness: Signedness,
    pub width: Option<u32>,
    pub from: WIdent,
}*/

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WArrayRead {
    pub base: WIdent,
    pub index: WIdent,
}
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WArrayWrite {
    pub base: WIdent,
    pub index: WIdent,
    pub element: WIdent,
}

/*pub const MCK_HIGH_EXT: &str = "::machine_check::Ext::ext";
pub const MCK_HIGH_BITVECTOR_NEW: &str = "::machine_check::Bitvector::new";
pub const MCK_HIGH_UNSIGNED_NEW: &str = "::machine_check::Unsigned::new";
pub const MCK_HIGH_SIGNED_NEW: &str = "::machine_check::Signed::new";
pub const MCK_HIGH_BITVECTOR_ARRAY_NEW: &str = "::machine_check::BitvectorArray::new_filled";*/

pub const BOOLEAN_NEW: &str = "::mck::forward::Boolean::new";

pub const MCK_UEXT: &str = "::mck::forward::Ext::uext";
pub const MCK_SEXT: &str = "::mck::forward::Ext::sext";
pub const MCK_BITVECTOR_NEW: &str = "::mck::forward::Bitvector::new";
pub const MCK_BITVECTOR_ARRAY_NEW: &str = "::mck::forward::Array::new_filled";

pub const STD_CLONE: &str = "::std::clone::Clone::clone";
/*pub const STD_INTO: &str = "::std::convert::Into::into";*/

pub const ARRAY_READ: &str = "::mck::forward::ReadWrite::read";
pub const ARRAY_WRITE: &str = "::mck::forward::ReadWrite::write";

pub const PHI: &str = "::mck::forward::PhiArg::phi";
pub const PHI_TAKEN: &str = "::mck::forward::PhiArg::Taken";
pub const PHI_NOT_TAKEN: &str = "::mck::forward::PhiArg::NotTaken";

impl<T: Clone> IntoTypedSyn<T, Expr> for WExprLowCall<T> {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> Expr {
        let span = Span::call_site();

        let (func_path, func_args) = match self {
            WExprLowCall::Call(call) => {
                return call.into_typed_syn(type_fn);
            }
            WExprLowCall::MckUnary(unary) => {
                (unary.op.to_string(), convert_args(vec![unary.operand]))
            }
            WExprLowCall::MckBinary(binary) => (
                binary.op.to_string(),
                convert_args(vec![binary.a, binary.b]),
            ),
            WExprLowCall::MckExt(ext) => {
                let ext_name = if ext.signed { MCK_SEXT } else { MCK_UEXT }.to_string();
                (
                    ext_name,
                    Punctuated::<Expr, Comma>::from_iter([Expr::Path(ExprPath {
                        attrs: Vec::new(),
                        qself: None,
                        path: ext.from.into(),
                    })]),
                )
            }
            WExprLowCall::MckNew(new) => {
                let span = Span::call_site();
                match new {
                    WMckNew::Bitvector(concrete_bitvector) => {
                        let cbound = Path {
                            leading_colon: Some(Token![::](span)),
                            segments: Punctuated::from_iter([
                                PathSegment {
                                    ident: Ident::new("mck", span),
                                    arguments: PathArguments::None,
                                },
                                PathSegment {
                                    ident: Ident::new("misc", span),
                                    arguments: PathArguments::None,
                                },
                                PathSegment {
                                    ident: Ident::new("CBound", span),
                                    arguments: PathArguments::None,
                                },
                            ]),
                        };
                        (
                            MCK_BITVECTOR_NEW.to_string(),
                            Punctuated::<Expr, Comma>::from_iter([
                                Expr::Lit(ExprLit {
                                    attrs: Vec::new(),
                                    lit: Lit::Int(LitInt::new(
                                        &concrete_bitvector.to_u64().to_string(),
                                        span,
                                    )),
                                }),
                                Expr::Path(ExprPath {
                                    attrs: Vec::new(),
                                    qself: None,
                                    path: cbound,
                                }),
                            ]),
                        )
                    }
                    WMckNew::BitvectorArray(_array, element) => {
                        let cbound = Path {
                            leading_colon: Some(Token![::](span)),
                            segments: Punctuated::from_iter([
                                PathSegment {
                                    ident: Ident::new("mck", span),
                                    arguments: PathArguments::None,
                                },
                                PathSegment {
                                    ident: Ident::new("misc", span),
                                    arguments: PathArguments::None,
                                },
                                PathSegment {
                                    ident: Ident::new("CBound", span),
                                    arguments: PathArguments::None,
                                },
                            ]),
                        };
                        (
                            MCK_BITVECTOR_ARRAY_NEW.to_string(),
                            Punctuated::<Expr, Comma>::from_iter([
                                Expr::Path(ExprPath {
                                    attrs: Vec::new(),
                                    qself: None,
                                    path: cbound,
                                }),
                                Expr::Path(ExprPath {
                                    attrs: Vec::new(),
                                    qself: None,
                                    path: element.into(),
                                }),
                            ]),
                        )
                    }
                }
            }
            WExprLowCall::BooleanNew(value) => (
                BOOLEAN_NEW.to_string(),
                Punctuated::<Expr, Comma>::from_iter([Expr::Lit(ExprLit {
                    attrs: vec![],
                    lit: Lit::Bool(LitBool { value, span }),
                })]),
            ),

            WExprLowCall::StdClone(ident) => (
                STD_CLONE.to_string(),
                Punctuated::<Expr, Comma>::from_iter([create_expr_ident(ident.into())]),
            ),
            WExprLowCall::StdCloneValue(ident) => (
                STD_CLONE.to_string(),
                Punctuated::<Expr, Comma>::from_iter([create_expr_reference(
                    false,
                    create_expr_ident(ident.into()),
                )]),
            ),
            WExprLowCall::ArrayRead(read) => (
                ARRAY_READ.to_string(),
                Punctuated::<Expr, Comma>::from_iter([
                    create_expr_ident(read.base.into()),
                    create_expr_ident(read.index.into()),
                ]),
            ),
            WExprLowCall::ArrayWrite(write) => (
                ARRAY_WRITE.to_string(),
                Punctuated::<Expr, Comma>::from_iter([
                    create_expr_ident(write.base.into()),
                    create_expr_ident(write.index.into()),
                    create_expr_ident(write.element.into()),
                ]),
            ),
            WExprLowCall::Phi(phi) => (
                PHI.to_string(),
                convert_args(vec![phi.then_ident, phi.else_ident]),
            ),
            WExprLowCall::PhiTaken(phi_taken) => (
                PHI_TAKEN.to_string(),
                convert_args(vec![phi_taken.ident, phi_taken.condition]),
            ),
            WExprLowCall::PhiNotTaken => (PHI_NOT_TAKEN.to_string(), convert_args(vec![])),
        };

        let func_path = func_path
            .strip_prefix("::")
            .expect("Expected absolute path");
        let mut path = Path {
            leading_colon: Some(Token![::](span)),
            segments: Punctuated::new(),
        };
        for segment in func_path.split("::") {
            path.segments.push(PathSegment {
                ident: Ident::new(segment, span),
                arguments: syn::PathArguments::None,
            });
        }
        Expr::Call(ExprCall {
            attrs: Vec::new(),
            func: Box::new(Expr::Path(ExprPath {
                attrs: Vec::new(),
                qself: None,
                path,
            })),
            paren_token: Paren::default(),
            args: func_args,
        })
    }
}

fn convert_args(func_args: Vec<WIdent>) -> Punctuated<Expr, Comma> {
    let mut args = Punctuated::new();

    for arg in func_args {
        args.push(Expr::Path(ExprPath {
            attrs: Vec::new(),
            qself: None,
            path: Path::from(Ident::from(arg)),
        }));
    }
    args
}

/*
impl WExprLowCall {
    pub fn idents(&self) -> Vec<WIdent> {
        match self {
            WExprLowCall::Call(call) => call
                .args
                .iter()
                .filter_map(|arg| match arg {
                    super::WCallArg::Ident(ident) => Some(ident.clone()),
                    super::WCallArg::Literal(_lit) => None,
                })
                .collect(),
            WExprLowCall::MckUnary(mck_unary) => {
                vec![mck_unary.operand.clone()]
            }
            WExprLowCall::MckBinary(mck_binary) => {
                vec![mck_binary.a.clone(), mck_binary.b.clone()]
            }
            WExprLowCall::MckExt(mck_ext) => {
                vec![mck_ext.from.clone()]
            }
            WExprLowCall::MckNew(mck_new) => match mck_new {
                WMckNew::Bitvector(_) => vec![],
                //WMckNew::BitvectorArray(_ir_type_array, ident) => vec![ident.clone()],
            },
            /*WExprLowCall::BooleanNew(_) => vec![],
            WExprLowCall::StdClone(ident) => vec![ident.clone()],
            WExprLowCall::ArrayRead(array_read) => {
                vec![array_read.base.clone(), array_read.index.clone()]
            }
            WExprLowCall::ArrayWrite(array_write) => vec![
                array_write.base.clone(),
                array_write.index.clone(),
                array_write.element.clone(),
            ],*/
            WExprLowCall::Phi(phi) => vec![
                phi.condition.clone(),
                phi.then_ident.clone(),
                phi.else_ident.clone(),
            ],
            WExprLowCall::PhiTaken(phi_taken) => {
                vec![phi_taken.ident.clone(), phi_taken.condition.clone()]
            }
            WExprLowCall::PhiNotTaken => vec![],
        }
    }
}
*/

impl WExprLowCall<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WExprLowCall<ITypeId> {
        match self {
            WExprLowCall::Call(call) => WExprLowCall::Call(call.remap(remap_fn)),
            WExprLowCall::MckUnary(call) => WExprLowCall::MckUnary(call),
            WExprLowCall::MckBinary(call) => WExprLowCall::MckBinary(call),
            WExprLowCall::MckExt(call) => WExprLowCall::MckExt(call),
            WExprLowCall::MckNew(call) => WExprLowCall::MckNew(call),
            WExprLowCall::BooleanNew(call) => WExprLowCall::BooleanNew(call),
            WExprLowCall::StdClone(call) => WExprLowCall::StdClone(call),
            WExprLowCall::Phi(call) => WExprLowCall::Phi(call),
            WExprLowCall::PhiTaken(call) => WExprLowCall::PhiTaken(call),
            WExprLowCall::PhiNotTaken => WExprLowCall::PhiNotTaken,
            WExprLowCall::ArrayRead(read) => WExprLowCall::ArrayRead(read),
            WExprLowCall::ArrayWrite(write) => WExprLowCall::ArrayWrite(write),
            WExprLowCall::StdCloneValue(ident) => WExprLowCall::StdCloneValue(ident),
        }
    }
}

impl WCall<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WCall<ITypeId> {
        WCall {
            fn_path: self.fn_path.remap(remap_fn),
            args: self.args,
        }
    }
}
