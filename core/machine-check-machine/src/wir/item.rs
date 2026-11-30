use std::hash::Hash;
use std::{collections::BTreeMap, fmt::Debug};

use indexmap::IndexMap;
use proc_macro2::Span;
use quote::ToTokens;
use syn::{
    punctuated::Punctuated,
    token::{Brace, Bracket, Comma, Paren},
    Attribute, Field, FieldsNamed, Generics, Ident, ImplItem, ImplItemFn, ItemImpl, ItemStruct,
    MetaList, Path, PathSegment, Token, Type, Visibility,
};
use syn_path::path;

use crate::wir::YTac;
use crate::{
    util::create_type_path,
    wir::{WFnSignature, WGenericPath, WPath, WSpan, WTypeId},
};

use super::{IntoTypedSyn, WIdent, WImplItemType, YStage};

#[derive(Clone, Debug, Hash)]
pub struct WTraitItemFn<T> {
    pub signature: WFnSignature<T>,
}

#[derive(Clone, Hash)]
pub struct WItemFn<Y: YStage> {
    pub visibility: WVisibility,
    pub signature: WFnSignature<Y::TypeId>,
    pub body: Y::FnBody,
}

#[derive(Clone, Debug)]
pub struct WItemStruct<T: Clone> {
    pub visibility: WVisibility,
    pub generics: Vec<T>,
    pub derives: Vec<WGenericPath<T>>,
    pub ident: WIdent,
    pub fields: IndexMap<WIdent, WField<T>>,
}

#[derive(Clone, Debug, Hash)]
pub struct WItemTrait<T> {
    pub visibility: WVisibility,
    pub ident: WIdent,
    pub fns: Vec<WTraitItemFn<T>>,
}

#[derive(Clone, Debug)]
pub enum WVisibility {
    Public(WSpan),
    Inherited,
}

impl Hash for WVisibility {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        core::mem::discriminant(self).hash(state);
    }
}

#[derive(Clone, Debug, Hash)]
pub struct WField<T> {
    pub visibility: WVisibility,
    pub ty: T,
}

#[derive(Clone, Debug, Hash)]
pub struct WItemImpl<Y: YStage> {
    pub self_ty: WPath,
    pub generics: Vec<Y::TypeId>,
    pub trait_: Option<Y::ItemImplTrait>,
    pub impl_item_fns: Vec<WItemFn<Y>>,
    pub impl_item_types: Vec<WImplItemType<Y::TypeId>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WItemImplTrait {
    Machine(WSpan),
}

impl WItemFn<YTac> {
    pub fn variables(&self) -> BTreeMap<WIdent, WTypeId> {
        let mut variables = BTreeMap::new();

        for arg in &self.signature.inputs {
            variables.insert(arg.ident.clone(), arg.ty);
        }

        if let Some(body) = &self.body.0 {
            variables.extend(
                body.locals
                    .iter()
                    .map(|local| (local.ident.clone(), local.ty)),
            );
        }
        variables
    }
}

impl Hash for WItemImplTrait {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        core::mem::discriminant(self).hash(state);
    }
}

impl<T> IntoTypedSyn<T, Path> for WItemImplTrait {
    fn into_typed_syn(self, _type_fn: &impl Fn(T) -> Type) -> Path {
        match self {
            WItemImplTrait::Machine(_span) => {
                path!(::mck::forward::Machine)
            }
        }
    }
}

impl<T: Clone> IntoTypedSyn<T, ItemStruct> for WItemStruct<T> {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> ItemStruct {
        let span = Span::call_site();

        let named = Punctuated::from_iter(self.fields.into_iter().map(|(name, field)| Field {
            attrs: Vec::new(),
            vis: field.visibility.into_typed_syn(type_fn),
            mutability: syn::FieldMutability::None,
            ident: Some(name.into()),
            colon_token: Some(Token![:](span)),
            ty: type_fn(field.ty),
        }));

        let fields = FieldsNamed {
            brace_token: Brace::default(),
            named,
        };

        let mut attrs = Vec::new();

        if !self.derives.is_empty() {
            let derive_tokens = Punctuated::<Path, Comma>::from_iter(
                self.derives
                    .into_iter()
                    .map(|path| path.into_typed_syn(type_fn)),
            )
            .into_token_stream();

            let derive_attribute = Attribute {
                pound_token: Token![#](span),
                style: syn::AttrStyle::Outer,
                bracket_token: Bracket::default(),
                meta: syn::Meta::List(MetaList {
                    path: Path {
                        leading_colon: None,
                        segments: Punctuated::from_iter([PathSegment {
                            ident: Ident::new("derive", span),
                            arguments: syn::PathArguments::None,
                        }]),
                    },
                    delimiter: syn::MacroDelimiter::Paren(Paren::default()),
                    tokens: derive_tokens,
                }),
            };

            attrs.push(derive_attribute);
        }

        ItemStruct {
            attrs,
            vis: self.visibility.into_typed_syn(type_fn),
            struct_token: Token![struct](span),
            ident: self.ident.into(),
            generics: Generics::default(),
            fields: syn::Fields::Named(fields),
            semi_token: None,
        }
    }
}

impl<T: Clone> WItemStruct<T> {
    pub fn span(&self) -> WSpan {
        self.ident.span()
    }
}

impl<Y: YStage> IntoTypedSyn<Y::TypeId, ItemImpl> for WItemImpl<Y>
where
    WItemFn<Y>: IntoTypedSyn<Y::TypeId, ImplItemFn>,
{
    fn into_typed_syn(self, type_fn: &impl Fn(Y::TypeId) -> Type) -> ItemImpl {
        let span = Span::call_site();

        let items = self
            .impl_item_types
            .into_iter()
            .map(|type_item| ImplItem::Type(type_item.into_typed_syn(type_fn)))
            .chain(
                self.impl_item_fns
                    .into_iter()
                    .map(|fn_item| ImplItem::Fn(fn_item.into_typed_syn(type_fn))),
            )
            .collect();

        let trait_path = self.trait_.map(|trait_| trait_.into_typed_syn(type_fn));

        let self_ty = create_type_path(self.self_ty.into_syn());

        ItemImpl {
            attrs: Vec::new(),
            defaultness: None,
            unsafety: None,
            impl_token: Token![impl](span),
            generics: Generics::default(),
            trait_: trait_path.map(|path| (None, path, Token![for](span))),
            self_ty: Box::new(self_ty),
            brace_token: Brace::default(),
            items,
        }
    }
}

impl<Y: YStage> WItemImpl<Y>
where
    WItemFn<Y>: IntoTypedSyn<Y::TypeId, ImplItemFn>,
{
    pub fn span(&self) -> WSpan {
        WSpan::call_site()
    }
}

impl<T> IntoTypedSyn<T, Visibility> for WVisibility {
    fn into_typed_syn(self, _type_fn: &impl Fn(T) -> Type) -> Visibility {
        match self {
            WVisibility::Public(span) => Visibility::Public(Token![pub](span.first())),
            WVisibility::Inherited => Visibility::Inherited,
        }
    }
}

impl<Y: YStage> Debug for WItemFn<Y> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.visibility {
            WVisibility::Public(_) => write!(f, "pub ")?,
            WVisibility::Inherited => {}
        };
        Debug::fmt(&self.signature, f)?;
        Debug::fmt(&self.body, f)
    }
}
