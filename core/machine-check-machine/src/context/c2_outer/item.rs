use indexmap::IndexMap;
use proc_macro2::Span;
use syn::{
    parse::Parser, punctuated::Punctuated, visit::Visit, Fields, Generics, Ident, ImplItem,
    ImplItemType, ItemImpl, ItemStruct, ItemTrait, Path, Token, TraitItem, Type, Visibility,
};

use crate::{
    context::{c2_outer::attribute::AttributeDisallower, WOuterContext},
    util::path_matches_global_names,
    wir::{
        WField, WIdent, WImplItemType, WItemImpl, WItemImplTrait, WItemStruct, WItemTrait, WSpan,
        WVisibility, YBuild,
    },
    Error, ErrorType, Errors,
};

impl WOuterContext {
    pub fn fold_item_trait(&mut self, item: ItemTrait) -> Result<WItemTrait, Errors> {
        // TODO: reject unsupported

        let mut fns = Vec::new();

        let mut errors = Vec::new();

        let visibility = Self::fold_visibility(item.vis)?;

        let self_ident = WIdent::from_syn_ident(item.ident);

        for trait_item in item.items {
            let trait_item_span = WSpan::from_syn(&trait_item);
            let err_msg = match trait_item {
                TraitItem::Fn(impl_item) => {
                    fns.push(self.fold_trait_fn(impl_item));
                    None
                }
                _ => Some("Trait item kind"),
            };
            if let Some(err_msg) = err_msg {
                errors.push(Error::unsupported_construct(err_msg, trait_item_span));
            }
        }
        let fns = Errors::flat_result(fns)?;

        Ok(WItemTrait {
            visibility,
            ident: self_ident,
            fns,
        })
    }

    pub fn fold_item_struct(&mut self, mut item: ItemStruct) -> Result<WItemStruct, Errors> {
        let item_span = WSpan::from_syn(&item);
        if item.generics != Generics::default() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Generics",
                &item.generics,
            )));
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
                            derives.push(self.fold_partial_path(parsed_path, None)?);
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

        let mut fields = Vec::new();

        for field in fields_named.named {
            let Some(field_ident) = field.ident else {
                panic!("Unexpected tuple struct");
            };

            let visibility = Self::fold_visibility(field.vis)?;
            let field_ident = WIdent::from_syn_ident(field_ident);
            let field = self
                .total_syn_type_id(field.ty, None)
                .map(|ty| (field_ident, WField { visibility, ty }));

            fields.push(field);
        }

        let fields = Errors::vec_result(fields)?;
        let fields = IndexMap::from_iter(fields);

        Ok(WItemStruct {
            visibility,
            derives,
            ident: self_ident,
            fields,
        })
    }

    pub fn fold_item_impl(&mut self, item: ItemImpl) -> Result<WItemImpl<YBuild>, Errors> {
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
        if item.generics != Generics::default() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Generics",
                &item.generics,
            )));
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

        if !matches!(*item.self_ty.clone(), Type::Path(_)) {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Non-path self type",
                &item.self_ty,
            )));
        }

        let self_ty = self.total_syn_type_id(*item.self_ty.clone(), None)?;

        for impl_item in item.items {
            let impl_item_span = WSpan::from_syn(&impl_item);
            let err_msg = match impl_item {
                ImplItem::Type(impl_item) => {
                    impl_item_types.push(self.fold_impl_item_type(impl_item));
                    None
                }
                ImplItem::Fn(impl_item) => {
                    impl_item_fns.push(self.fold_impl_item_fn(impl_item, self_ty));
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
        let impl_item_types = Errors::flat_single_result(impl_item_types);
        let impl_item_fns = Errors::flat_result(impl_item_fns);

        let (impl_item_types, impl_item_fns) =
            Errors::combine_and_vec(impl_item_types, impl_item_fns, errors)?;

        Ok(WItemImpl {
            self_ty,
            trait_,
            impl_item_types,
            impl_item_fns,
        })
    }

    pub fn fold_impl_item_type(&mut self, impl_item: ImplItemType) -> Result<WImplItemType, Error> {
        let visibility = Self::fold_visibility(impl_item.vis)?;

        if impl_item.generics != Generics::default() {
            return Err(Error::unsupported_syn_construct(
                "Generics",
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
            right_path: self.fold_partial_path(ty.path, None)?,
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
