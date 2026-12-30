use indexmap::IndexMap;
use proc_macro2::Span;
use syn::{
    parse::Parser, punctuated::Punctuated, visit::Visit, Fields, Generics, Ident, ImplItem,
    ImplItemType, ItemImpl, ItemStruct, ItemTrait, Path, Token, TraitItem, Type, Visibility,
};

use crate::{
    context::{c2_outer::attribute::AttributeDisallower, lexical::WLexicalContext, WOuterContext},
    util::{create_path_from_ident, create_type_path, path_matches_global_names},
    wir::{
        WField, WGeneric, WGenericKind, WGenericLocation, WIdent, WImplItemType, WInferenceType,
        WItemImpl, WItemImplTrait, WItemStruct, WItemTrait, WPath, WSpan, WType, WTypeId,
        WVisibility, YBuild,
    },
    Error, ErrorType, Errors,
};

impl WOuterContext {
    pub fn fold_item_trait(
        &mut self,
        lexical_context: &mut WLexicalContext,
        item: ItemTrait,
    ) -> Result<WItemTrait<WTypeId>, Errors> {
        // TODO: reject unsupported

        let mut fns = Vec::new();

        let mut errors = Vec::new();

        let visibility = Self::fold_visibility(item.vis)?;

        let self_ident = WIdent::from_syn_ident(item.ident);

        for trait_item in item.items {
            let trait_item_span = WSpan::from_syn(&trait_item);
            let err_msg = match trait_item {
                TraitItem::Fn(impl_item) => {
                    let folded = self.fold_trait_fn(lexical_context, impl_item);
                    match folded {
                        Ok(folded) => fns.push(folded),
                        Err(err) => errors.extend(err),
                    }

                    None
                }
                _ => Some("Trait item kind"),
            };
            if let Some(err_msg) = err_msg {
                errors.push(Error::unsupported_construct(err_msg, trait_item_span));
            }
        }

        Errors::iter_to_result(errors)?;
        Ok(WItemTrait {
            visibility,
            ident: self_ident,
            fns,
        })
    }

    pub fn fold_item_struct(
        &mut self,
        lexical_context: &mut WLexicalContext,
        mut item: ItemStruct,
    ) -> Result<WItemStruct<WTypeId>, Errors> {
        let item_span = WSpan::from_syn(&item);

        let mut generics = IndexMap::new();

        if let Some(internal) = item
            .attrs
            .iter()
            .position(|attr| attr.meta.path().is_ident("machine_check_internal"))
        {
            item.attrs.remove(internal);

            if item.generics.where_clause.is_some() {
                return Err(Errors::single(Error::unsupported_syn_construct(
                    "Generic where clause in struct",
                    &item.generics,
                )));
            }

            for param in &item.generics.params {
                match param {
                    syn::GenericParam::Lifetime(_) => {
                        return Err(Errors::single(Error::unsupported_syn_construct(
                            "Lifetime generic param in struct",
                            &param,
                        )));
                    }
                    syn::GenericParam::Type(_) => {
                        return Err(Errors::single(Error::unsupported_syn_construct(
                            "Type param in struct",
                            &param,
                        )));
                    }
                    syn::GenericParam::Const(const_param) => {
                        let u32_ty = create_type_path(create_path_from_ident(Ident::new(
                            "u32",
                            Span::call_site(),
                        )));
                        if !const_param.attrs.is_empty()
                            || const_param.default.is_some()
                            || const_param.ty != u32_ty
                        {
                            return Err(Errors::single(Error::unsupported_syn_construct(
                                "Const param kind",
                                &const_param,
                            )));
                        }
                        let index = generics.len();
                        let ident = WIdent::from_syn_ident(const_param.ident.clone());
                        let span = WSpan::from_syn(const_param);
                        if generics
                            .insert(
                                ident.clone(),
                                self.new_generic_id(WGeneric {
                                    kind: WGenericKind::U32,
                                    location: WGenericLocation::Type(index),
                                    span,
                                }),
                            )
                            .is_some()
                        {
                            return Err(Errors::single(Error::new(
                                ErrorType::ShadowingGeneric(ident.name().to_string()),
                                ident.span(),
                            )));
                        }
                    }
                }
            }
        } else {
            if item.generics != Default::default() {
                return Err(Errors::single(Error::unsupported_syn_construct(
                    "Generics in struct",
                    &item.generics,
                )));
            }
        }

        let mut derives = Vec::new();

        let mut attrs = Vec::new();
        attrs.append(&mut item.attrs);

        for attr in attrs {
            let attr_span = WSpan::from_syn(&attr);

            let mut allowed = false;
            let path = match attr.meta {
                syn::Meta::Path(path) => path,
                syn::Meta::List(meta) => {
                    if meta.path.is_ident("derive") {
                        // allow derive macro
                        let meta_tokens = meta.tokens;
                        let meta_span = WSpan::from_syn(&meta_tokens);
                        let parser = Punctuated::<Path, Token![,]>::parse_terminated;

                        let Ok(parsed) = parser.parse2(meta_tokens) else {
                            return Err(Errors::single(Error::new(
                                ErrorType::IllegalConstruct(String::from(
                                    "Unparseable derive macro content",
                                )),
                                meta_span,
                            )));
                        };

                        for parsed_path in parsed {
                            derives.push(self.fold_partial_path(parsed_path, lexical_context)?);
                        }
                        allowed = true;
                    } else if meta.path.is_ident("allow") {
                        // we do not add allow to the generated code
                        allowed = true;
                    }
                    meta.path
                }
                syn::Meta::NameValue(meta) => {
                    if meta.path.is_ident("doc") {
                        allowed = true;
                    }
                    meta.path
                }
            };

            let supported = ["derive", "allow", "doc"];
            let mut path_supported = false;
            for element in supported {
                if path.is_ident(&Ident::new(element, Span::call_site())) {
                    path_supported = true;
                }
            }

            let err_msg = if allowed {
                None
            } else if path_supported {
                Some("This usage of attribute")
            } else {
                Some("This attribute")
            };

            if let Some(err_msg) = err_msg {
                return Err(Errors::single(Error::unsupported_construct(
                    err_msg, attr_span,
                )));
            }
        }

        // disallow attributes inside
        let mut attribute_disallower = AttributeDisallower::new();
        attribute_disallower.visit_item_struct(&item);
        attribute_disallower.into_result()?;

        let self_ident = WIdent::from_syn_ident(item.ident);

        let visibility = Self::fold_visibility(item.vis)?;

        let Fields::Named(fields_named) = item.fields else {
            return Err(Errors::single(Error::unsupported_construct(
                "Struct without named fields",
                item_span,
            )));
        };

        // TODO: support Self and generics here, merging with impl

        let mut fields = Vec::new();

        for field in fields_named.named {
            let Some(field_ident) = field.ident else {
                panic!("Unexpected tuple struct");
            };

            let visibility = Self::fold_visibility(field.vis)?;
            let field_ident = WIdent::from_syn_ident(field_ident);
            let field = self
                .fold_partial_type(field.ty, lexical_context)
                .map(|ty| (field_ident, WField { visibility, ty }));

            fields.push(field);
        }

        let fields = Errors::vec_result(fields)?;
        let fields = IndexMap::from_iter(fields);

        let generics = generics.into_values().collect();

        Ok(WItemStruct {
            visibility,
            generics,
            derives,
            ident: self_ident,
            fields,
        })
    }

    pub fn fold_item_impl(
        &mut self,
        lexical_context: &mut WLexicalContext,
        item: ItemImpl,
    ) -> Result<WItemImpl<YBuild>, Errors> {
        if item.defaultness.is_some() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Defaultness",
                &item.defaultness,
            )));
        }
        if item.unsafety.is_some() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Unsafety",
                &item.unsafety,
            )));
        }

        if item.generics.where_clause.is_some() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Generic where clause in struct",
                &item.generics,
            )));
        }

        let mut generics = IndexMap::new();

        for param in &item.generics.params {
            match param {
                syn::GenericParam::Lifetime(_) => {
                    return Err(Errors::single(Error::unsupported_syn_construct(
                        "Lifetime generic param in impl",
                        &param,
                    )));
                }
                syn::GenericParam::Type(_) => {
                    return Err(Errors::single(Error::unsupported_syn_construct(
                        "Type param in impl",
                        &param,
                    )));
                }
                syn::GenericParam::Const(const_param) => {
                    let u32_ty = create_type_path(create_path_from_ident(Ident::new(
                        "u32",
                        Span::call_site(),
                    )));
                    if !const_param.attrs.is_empty()
                        || const_param.default.is_some()
                        || const_param.ty != u32_ty
                    {
                        return Err(Errors::single(Error::unsupported_syn_construct(
                            "Const param kind",
                            &const_param,
                        )));
                    }
                    let ident = WIdent::from_syn_ident(const_param.ident.clone());
                    let index = generics.len();
                    let span = WSpan::from_syn(const_param);
                    if generics
                        .insert(
                            ident.clone(),
                            self.new_generic_id(WGeneric {
                                kind: WGenericKind::U32,
                                location: WGenericLocation::Impl(index),
                                span,
                            }),
                        )
                        .is_some()
                    {
                        return Err(Errors::single(Error::new(
                            ErrorType::ShadowingGeneric(ident.name().to_string()),
                            ident.span(),
                        )));
                    }
                }
            }
        }

        let trait_ = match item.trait_ {
            Some((not, path, _for_token)) => {
                if not.is_some() {
                    return Err(Errors::single(Error::unsupported_syn_construct(
                        "Exclamation mark in trait",
                        &not,
                    )));
                }
                if !path_matches_global_names(&path, &["machine_check", "Machine"]) {
                    return Err(Errors::single(Error::unsupported_syn_construct(
                        "Impl trait other than ::machine_check::Machine",
                        &not,
                    )));
                }
                let item_impl_trait = WItemImplTrait::Machine(WSpan::from_syn(&path));
                Some(item_impl_trait)
            }
            None => None,
        };

        let mut impl_item_types = Vec::new();
        let mut impl_item_fns = Vec::new();

        let mut errors = Vec::new();

        let mut self_ty = WPath::empty();

        // consider the generic types when folding the self type + impl items
        lexical_context.with_generic_types(&generics, |lexical_context| {
            let self_type_id = match self.fold_partial_type(*item.self_ty.clone(), lexical_context)
            {
                Ok(self_type_id) => self_type_id,
                Err(err) => {
                    errors.push(err);
                    return;
                }
            };

            let WInferenceType::Inferred(WType::Path(self_ty_path)) =
                self.types[self_type_id.index()].clone()
            else {
                errors.push(Error::unsupported_syn_construct(
                    "Non-path self type",
                    &item.self_ty,
                ));
                return;
            };
            self_ty = self_ty_path.without_generics();

            // consider the self type when folding the impl items
            lexical_context.with_self_ty(self_type_id, |lexical_context| {
                for impl_item in item.items {
                    let impl_item_span = WSpan::from_syn(&impl_item);
                    let err_msg = match impl_item {
                        ImplItem::Type(impl_item) => {
                            impl_item_types
                                .push(self.fold_impl_item_type(lexical_context, impl_item));
                            None
                        }
                        ImplItem::Fn(impl_item) => {
                            impl_item_fns.push(self.fold_impl_item_fn(lexical_context, impl_item));
                            None
                        }
                        ImplItem::Const(_) => Some("Associated consts"),
                        ImplItem::Macro(_) => Some("Macro invocations in impl"),
                        _ => Some("Implementation item kind"),
                    };
                    if let Some(err_msg) = err_msg {
                        errors.push(Error::unsupported_construct(err_msg, impl_item_span));
                    }
                }
            });
        })?;

        let impl_item_types = Errors::flat_single_result(impl_item_types);
        let impl_item_fns = Errors::flat_result(impl_item_fns);

        let (impl_item_types, impl_item_fns) =
            Errors::combine_and_vec(impl_item_types, impl_item_fns, errors)?;

        let generics = generics.into_values().collect();

        Ok(WItemImpl {
            self_ty,
            generics,
            trait_,
            impl_item_types,
            impl_item_fns,
        })
    }

    pub fn fold_impl_item_type(
        &mut self,
        lexical_context: &mut WLexicalContext,
        impl_item: ImplItemType,
    ) -> Result<WImplItemType<WTypeId>, Error> {
        let visibility = Self::fold_visibility(impl_item.vis)?;

        if impl_item.generics != Generics::default() {
            return Err(Error::unsupported_syn_construct(
                "Generics in type item",
                &impl_item.generics,
            ));
        }

        let Type::Path(ty) = impl_item.ty else {
            return Err(Error::unsupported_syn_construct(
                "Non-path type",
                &impl_item.ty,
            ));
        };
        Ok(WImplItemType {
            visibility,
            left_ident: WIdent::from_syn_ident(impl_item.ident),
            right_path: self.fold_partial_path(ty.path, lexical_context)?,
        })
    }

    pub fn fold_visibility(visibility: Visibility) -> Result<WVisibility, Error> {
        match visibility {
            syn::Visibility::Public(pub_token) => {
                Ok(WVisibility::Public(WSpan::from_syn(&pub_token)))
            }
            syn::Visibility::Restricted(_) => Err(Error::unsupported_syn_construct(
                "Restricted visibility",
                &visibility,
            )),
            syn::Visibility::Inherited => Ok(WVisibility::Inherited),
        }
    }
}
