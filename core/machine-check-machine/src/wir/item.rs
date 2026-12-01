use std::hash::Hash;
use std::{collections::BTreeMap, fmt::Debug};

use indexmap::IndexMap;
use machine_check_common::iir::ty::ITypeId;
use proc_macro2::Span;
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::{
    punctuated::Punctuated,
    token::{Brace, Bracket, Comma, Paren},
    Attribute, Field, FieldsNamed, Generics, Ident, ImplItem, ImplItemFn, ItemImpl, ItemStruct,
    MetaList, Path, PathSegment, Token, Type, Visibility,
};
use syn::{FnArg, ItemFn, Pat, Receiver, Signature, TypePath, TypeReference};
use syn_path::path;

use crate::wir::{WFnArg, WItemFnBody, WSsaLocal, YIr, YSsa, YTac};
use crate::{
    util::create_type_path,
    wir::{WFnSignature, WGenericPath, WPath, WSpan, WTypeId},
};

use super::{IntoTypedSyn, WIdent, WImplItemType, YStage};

#[derive(Clone, Debug, Hash)]
pub struct WTraitItemFn<T> {
    pub self_ty: T,
    pub signature: WFnSignature<T>,
}

#[derive(Clone, Hash)]
pub struct WItemFn<Y: YStage> {
    pub impl_self_ty: Option<Y::TypeId>,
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

impl WItemFnBody<YSsa> {
    fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> <YIr as YStage>::FnBody {
        let locals = self
            .locals
            .into_iter()
            .map(|local| WSsaLocal {
                ident: local.ident,
                original: local.original,
                ty: remap_fn(local.ty),
            })
            .collect();
        let block = self.block.remap(remap_fn);
        let result = self.result;
        WItemFnBody {
            locals,
            block,
            result,
        }
    }
}

impl WItemFn<YSsa> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WItemFn<YIr> {
        let impl_self_ty = self.impl_self_ty.map(&mut *remap_fn);
        let visibility = self.visibility;
        let signature = self.signature.remap(remap_fn);
        let body = self.body.remap(remap_fn);
        WItemFn {
            impl_self_ty,
            visibility,
            signature,
            body,
        }
    }
}

impl WField<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WField<ITypeId> {
        WField {
            visibility: self.visibility,
            ty: remap_fn(self.ty),
        }
    }
}

impl WItemStruct<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WItemStruct<ITypeId> {
        let visibility = self.visibility;
        let generics = self.generics.into_iter().map(&mut *remap_fn).collect();
        let derives = self
            .derives
            .into_iter()
            .map(|derive| derive.remap(remap_fn))
            .collect();
        let ident = self.ident;
        let fields = self
            .fields
            .into_iter()
            .map(|(ident, field)| (ident, field.remap(remap_fn)))
            .collect();
        WItemStruct {
            visibility,
            generics,
            derives,
            ident,
            fields,
        }
    }
}

impl WFnSignature<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WFnSignature<ITypeId> {
        let ident = self.ident;
        let inputs = self
            .inputs
            .into_iter()
            .map(|input| WFnArg {
                ident: input.ident,
                ty: remap_fn(input.ty),
            })
            .collect();
        let output = remap_fn(self.output);
        WFnSignature {
            ident,
            inputs,
            output,
        }
    }
}

impl WTraitItemFn<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WTraitItemFn<ITypeId> {
        WTraitItemFn {
            self_ty: remap_fn(self.self_ty),
            signature: self.signature.remap(remap_fn),
        }
    }
}

impl WItemTrait<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WItemTrait<ITypeId> {
        let fns = self
            .fns
            .into_iter()
            .map(|func| func.remap(remap_fn))
            .collect();
        WItemTrait {
            visibility: self.visibility,
            ident: self.ident,
            fns,
        }
    }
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

impl<Y: YStage> IntoTypedSyn<Y::TypeId, ItemFn> for WItemFn<Y> {
    fn into_typed_syn(self, type_fn: &impl Fn(Y::TypeId) -> Type) -> ItemFn {
        let span = Span::call_site();

        let body = self.body.into_typed_syn(type_fn);

        ItemFn {
            attrs: Vec::new(),
            vis: self.visibility.into_typed_syn(type_fn),
            sig: Signature {
                constness: None,
                asyncness: None,
                unsafety: None,
                abi: None,
                fn_token: Token![fn](span),
                ident: self.signature.ident.into(),
                generics: Generics::default(),
                paren_token: Paren::default(),
                inputs: Punctuated::from_iter(self.signature.inputs.into_iter().map(|fn_arg| {
                    if fn_arg.ident.name() == "self" {
                        // instead of the actual type, which may be converted to a non-Self path,
                        // create a dummy type for the receiver
                        let fn_arg_ty = type_fn(fn_arg.ty);
                        let ty_span = fn_arg_ty.span();
                        let self_ty = Type::Path(TypePath {
                            qself: None,
                            path: path!(Self),
                        });
                        let (ty, reference) = if let Type::Reference(_) = fn_arg_ty {
                            (
                                Type::Reference(TypeReference {
                                    and_token: Token![&](ty_span),
                                    lifetime: None,
                                    mutability: None,
                                    elem: Box::new(self_ty),
                                }),
                                Some((Token![&](span), None)),
                            )
                        } else {
                            (self_ty, None)
                        };

                        FnArg::Receiver(Receiver {
                            attrs: Vec::new(),
                            reference,
                            mutability: None,
                            self_token: Token![self](span),
                            colon_token: None,
                            ty: Box::new(ty),
                        })
                    } else {
                        FnArg::Typed(syn::PatType {
                            attrs: Vec::new(),
                            pat: Box::new(Pat::Ident(syn::PatIdent {
                                attrs: Vec::new(),
                                by_ref: None,
                                mutability: None,
                                ident: fn_arg.ident.into(),
                                subpat: None,
                            })),
                            colon_token: Token![:](span),
                            ty: Box::new(type_fn(fn_arg.ty)),
                        })
                    }
                })),
                variadic: None,
                output: syn::ReturnType::Type(
                    Token![->](span),
                    Box::new(type_fn(self.signature.output)),
                ),
            },
            block: Box::new(body),
        }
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
