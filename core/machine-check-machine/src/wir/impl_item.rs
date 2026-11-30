use machine_check_common::iir::ty::ITypeId;
use proc_macro2::Span;
use std::fmt::Debug;
use syn::{
    Block, Generics, ImplItemFn, ImplItemType, ItemFn, Local, Pat, PatIdent, PatType, Stmt, Token,
    Type, TypePath,
};

use crate::wir::{WBlock, WGenericPath, WItemFn, WTypeId, WVisibility};

use super::{IntoTypedSyn, WIdent, YStage};

#[derive(Clone, Hash)]
pub struct WImplItemType<T: Clone> {
    pub visibility: WVisibility,
    pub left_ident: WIdent,
    pub right_path: WGenericPath<T>,
}

impl WImplItemType<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WImplItemType<ITypeId> {
        let visibility = self.visibility;
        let left_ident = self.left_ident;
        let right_path = self.right_path.remap(remap_fn);
        WImplItemType {
            visibility,
            left_ident,
            right_path,
        }
    }
}

impl<T: Clone + Debug> Debug for WImplItemType<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let WVisibility::Public(_) = self.visibility {
            write!(f, "pub ")?;
        }
        write!(f, "type ")?;
        Debug::fmt(&self.left_ident, f)?;
        write!(f, " = ")?;
        Debug::fmt(&self.right_path, f)
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct WFnSignature<T> {
    pub ident: WIdent,
    pub inputs: Vec<WFnArg<T>>,
    pub output: T,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct WFnArg<T> {
    pub ident: WIdent,
    pub ty: T,
}

impl<T: Debug> Debug for WFnSignature<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "fn {:?}(", self.ident)?;
        let mut first = true;
        for input in &self.inputs {
            if first {
                first = false
            } else {
                write!(f, ", ")?;
            }
            Debug::fmt(&input, f)?;
        }
        write!(f, ") -> {:?}", self.output)
    }
}

impl<T: Debug> Debug for WFnArg<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {:?}", self.ident, self.ty)
    }
}

#[derive(Clone, Hash)]
pub struct WTacLocal<T> {
    pub ident: WIdent,
    pub ty: T,
}

impl<T: Debug> Debug for WTacLocal<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "let ")?;
        Debug::fmt(&self.ident, f)?;
        write!(f, ": ")?;
        Debug::fmt(&self.ty, f)
    }
}

#[derive(Clone, Debug, Hash)]
pub struct WSsaLocal<T> {
    pub ident: WIdent,
    pub original: WIdent,
    pub ty: T,
}

impl<T: Clone> IntoTypedSyn<T, ImplItemType> for WImplItemType<T> {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> ImplItemType {
        let span = Span::call_site();

        ImplItemType {
            attrs: Vec::new(),
            vis: self.visibility.into_typed_syn(type_fn),
            defaultness: None,
            type_token: Token![type](span),
            ident: self.left_ident.into(),
            generics: Generics::default(),
            eq_token: Token![=](span),
            ty: Type::Path(TypePath {
                qself: None,
                path: self.right_path.into_typed_syn(type_fn),
            }),
            semi_token: Token![;](span),
        }
    }
}

impl<Y: YStage> IntoTypedSyn<Y::TypeId, ImplItemFn> for WItemFn<Y> {
    fn into_typed_syn(self, type_fn: &impl Fn(Y::TypeId) -> Type) -> ImplItemFn {
        let item_fn: ItemFn = self.into_typed_syn(type_fn);

        ImplItemFn {
            attrs: item_fn.attrs,
            vis: item_fn.vis,
            defaultness: None,
            sig: item_fn.sig,
            block: *item_fn.block,
        }
    }
}

#[derive(Clone, Hash)]
pub struct WOptItemFnBody<Y: YStage>(pub Option<WItemFnBody<Y>>);

#[derive(Clone, Hash)]
pub struct WItemFnBody<Y: YStage> {
    pub locals: Vec<Y::Local>,
    pub block: WBlock<Y>,
    pub result: WIdent,
}

impl<Y: YStage> IntoTypedSyn<Y::TypeId, Block> for WItemFnBody<Y> {
    fn into_typed_syn(self, type_fn: &impl Fn(Y::TypeId) -> Type) -> Block {
        let mut block = self.block.into_typed_syn(type_fn);

        let standard_stmts: Vec<Stmt> = block.stmts.drain(..).collect();

        for local in self.locals {
            block.stmts.push(Stmt::Local(local.into_typed_syn(type_fn)));
        }

        block.stmts.extend(standard_stmts);
        block
            .stmts
            .push(Stmt::Expr(self.result.into_typed_syn(type_fn), None));

        block
    }
}

impl<Y: YStage> IntoTypedSyn<Y::TypeId, Block> for Option<WItemFnBody<Y>> {
    fn into_typed_syn(self, type_fn: &impl Fn(Y::TypeId) -> Type) -> Block {
        match self {
            Some(body) => body.into_typed_syn(type_fn),
            None => Block {
                brace_token: Default::default(),
                stmts: Vec::new(),
            },
        }
    }
}

impl<T> IntoTypedSyn<T, Local> for WTacLocal<T> {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> Local {
        ident_type_local(self.ident, Some(self.ty), false, type_fn)
    }
}

impl<T> IntoTypedSyn<T, Local> for WSsaLocal<T> {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> Local {
        ident_type_local(self.ident, Some(self.ty), false, type_fn)
    }
}

pub fn ident_type_local<T>(
    ident: WIdent,
    ty: Option<T>,
    mutable: bool,
    type_fn: &impl Fn(T) -> Type,
) -> Local {
    let span = ident.span().first();

    let mut pat = Pat::Ident(PatIdent {
        attrs: Vec::new(),
        by_ref: None,
        mutability: if mutable {
            Some(Token![mut](span))
        } else {
            None
        },
        ident: ident.into(),
        subpat: None,
    });

    if let Some(ty) = ty {
        pat = Pat::Type(PatType {
            attrs: Vec::new(),
            pat: Box::new(pat),
            colon_token: Token![:](span),
            ty: Box::new(type_fn(ty)),
        });
    }

    Local {
        attrs: Vec::new(),
        let_token: Token![let](span),
        pat,
        init: None,
        semi_token: Token![;](span),
    }
}

impl<Y: YStage> IntoTypedSyn<Y::TypeId, Block> for WOptItemFnBody<Y> {
    fn into_typed_syn(self, type_fn: &impl Fn(Y::TypeId) -> Type) -> Block {
        match self.0 {
            Some(body) => body.into_typed_syn(type_fn),
            None => Block {
                brace_token: Default::default(),
                stmts: Vec::new(),
            },
        }
    }
}

impl<Y: YStage> Debug for WOptItemFnBody<Y> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(body) => {
                write!(f, " ")?;
                Debug::fmt(body, f)
            }
            None => write!(f, ";"),
        }
    }
}

impl<Y: YStage> Debug for WItemFnBody<Y> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut franz = f.debug_set();

        for local in &self.locals {
            franz.entry(local);
        }

        for stmt in &self.block.stmts {
            franz.entry(stmt);
        }

        franz.entry(&self.result).finish()
    }
}
