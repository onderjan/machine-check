use proc_macro2::Span;
use syn::{visit::Visit, FnArg, Generics, Ident, ImplItemFn, ItemFn, Pat, Signature, TraitItemFn};

use crate::{
    context::{c2_outer::attribute::AttributeDisallower, lexical::WLexicalContext, WOuterContext},
    wir::{
        WFnArg, WFnSignature, WGeneric, WGenericKind, WGenericLocation, WIdent, WItemFn,
        WOptSynBlock, WSpan, WTraitItemFn, WTypeId, YBuild,
    },
    Error, ErrorType, Errors,
};

impl WOuterContext {
    pub fn fold_trait_fn(
        &mut self,
        lexical_context: &mut WLexicalContext,
        trait_fn: TraitItemFn,
    ) -> Result<WTraitItemFn<WTypeId>, Errors> {
        let self_ty = self.new_generic_id(WGeneric {
            kind: WGenericKind::Type,
            location: WGenericLocation::TraitSelf,
            span: WSpan::from_syn(&trait_fn),
        });

        // consider the self type when folding the signature
        let signature = lexical_context.with_self_ty(self_ty, |lexical_context| {
            self.fold_signature(lexical_context, trait_fn.sig)
        })?;

        Ok(WTraitItemFn { self_ty, signature })
    }

    pub fn fold_impl_item_fn(
        &mut self,
        lexical_context: &mut WLexicalContext,
        mut impl_item_fn: ImplItemFn,
    ) -> Result<WItemFn<YBuild>, Errors> {
        if impl_item_fn.defaultness.is_some() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Defaultness",
                &impl_item_fn.defaultness,
            )));
        }

        // do not disallow the 'allow' attributes
        impl_item_fn.attrs.retain(|attr| {
            let Ok(list) = attr.meta.require_list() else {
                return true;
            };

            !list.path.is_ident(&Ident::new("allow", Span::call_site()))
        });

        let mut item_fn = ItemFn {
            attrs: impl_item_fn.attrs,
            vis: impl_item_fn.vis,
            sig: impl_item_fn.sig,
            block: Box::new(impl_item_fn.block),
        };

        let internal = if let Some(internal) = item_fn
            .attrs
            .iter()
            .position(|attr| attr.meta.path().is_ident("machine_check_internal"))
        {
            item_fn.attrs.remove(internal);
            true
        } else {
            false
        };

        // disallow attributes
        let mut attribute_disallower = AttributeDisallower::new();
        attribute_disallower.visit_item_fn(&item_fn);
        attribute_disallower.into_result()?;

        // add the self context

        let visibility = Self::fold_visibility(item_fn.vis)?;
        let signature = self.fold_signature(lexical_context, item_fn.sig)?;

        Ok(WItemFn {
            impl_self_ty: Some(
                lexical_context
                    .self_ty()
                    .expect("Impl item should be in impl"),
            ),
            visibility,
            signature,
            body: WOptSynBlock(if internal { None } else { Some(*item_fn.block) }),
        })
    }

    fn fold_signature(
        &mut self,
        lexical_context: &mut WLexicalContext,
        signature: Signature,
    ) -> Result<WFnSignature<WTypeId>, Errors> {
        if signature.constness.is_some() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Constness",
                &signature.constness,
            )));
        }
        if signature.asyncness.is_some() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Asyncness",
                &signature.asyncness,
            )));
        }
        if signature.unsafety.is_some() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Unsafety",
                &signature.unsafety,
            )));
        }
        if signature.abi.is_some() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "ABI",
                &signature.abi,
            )));
        }
        if signature.generics != Generics::default() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Generics in signature",
                &signature.generics,
            )));
        }
        if signature.variadic.is_some() {
            return Err(Errors::single(Error::unsupported_syn_construct(
                "Variadic argument",
                &signature.variadic,
            )));
        }

        let signature_span = WSpan::from_syn(&signature);

        // fold

        let inputs: Vec<_> = signature
            .inputs
            .into_iter()
            .map(|fn_arg| self.fold_fn_arg(lexical_context, fn_arg))
            .collect();

        let inputs = Errors::flat_single_result(inputs)?;

        let output = match signature.output {
            syn::ReturnType::Default => {
                return Err(Errors::single(Error::unsupported_construct(
                    "Default return type",
                    signature_span,
                )))
            }
            syn::ReturnType::Type(_rarrow, ty) => self.fold_partial_type(*ty, lexical_context)?,
        };
        Ok(WFnSignature {
            ident: WIdent::from_syn_ident(signature.ident),
            inputs,
            output,
        })
    }

    fn fold_fn_arg(
        &mut self,
        lexical_context: &mut WLexicalContext,
        fn_arg: FnArg,
    ) -> Result<WFnArg<WTypeId>, Error> {
        let fn_arg = match &fn_arg {
            syn::FnArg::Receiver(receiver) => {
                let Some(self_ty) = lexical_context.self_ty() else {
                    return Err(Error::new(
                        ErrorType::IllegalConstruct(String::from(
                            "Self argument in non-impl function",
                        )),
                        WSpan::from_syn(&receiver),
                    ));
                };

                let self_ty = if let Some((_, reference_lifetime)) = &receiver.reference {
                    if let Some(lifetime) = &reference_lifetime {
                        return Err(Error::new(
                            ErrorType::UnsupportedConstruct(String::from("Receiver lifetime")),
                            WSpan::from_syn(&lifetime),
                        ));
                    };

                    // make the self type into a reference
                    self.new_reference_id(self_ty)
                } else {
                    self_ty
                };

                if let Some(mutability) = &receiver.mutability {
                    return Err(Error::new(
                        ErrorType::UnsupportedConstruct(String::from("Mutable receiver")),
                        WSpan::from_syn(&mutability),
                    ));
                };

                let receiver_span = WSpan::from_syn(receiver);

                // do not scope self, it is unnecessary
                let self_ident = WIdent::new(String::from("self"), receiver_span);

                WFnArg {
                    ident: self_ident,
                    ty: self_ty,
                }
            }
            syn::FnArg::Typed(pat_type) => {
                let pat_type = pat_type.clone();
                let Pat::Ident(pat_ident) = *pat_type.pat else {
                    return Err(Error::unsupported_syn_construct(
                        "Non-ident typed pattern",
                        &pat_type.pat,
                    ));
                };

                let original_ident = WIdent::from_syn_ident(pat_ident.ident);
                let ty = self.fold_partial_type(*pat_type.ty, lexical_context)?;

                WFnArg {
                    ident: original_ident,
                    ty,
                }
            }
        };

        Ok(fn_arg)
    }
}
