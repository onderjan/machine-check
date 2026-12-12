use std::fmt::Debug;

mod attribute;
mod item;
mod item_fn;
mod path;

mod build;
mod property;

use machine_check_common::ir_common::IrTypeArray;
use syn::{Item, ItemMod};

use crate::{
    context::{base::base_items, lexical::WLexicalContext},
    wir::{
        WDefinitions, WFnId, WGeneric, WGenericPath, WGenericPathSegment, WIdent, WInferenceType,
        WItemFn, WItemImpl, WSpan, WType, WTypeId, YBuild,
    },
    Error, ErrorType, Errors,
};

#[derive(Debug)]
pub struct WOuterContext {
    definitions: WDefinitions<YBuild>,
    types: Vec<WInferenceType>,
}

impl WOuterContext {
    pub fn new() -> Self {
        Self {
            definitions: WDefinitions::empty(),
            types: Vec::new(),
        }
    }

    pub fn add_fn(&mut self, item_fn: WItemFn<YBuild>) -> WFnId {
        let fn_name = item_fn.signature.ident.clone();
        self.definitions
            .add_fn(fn_name.into_stripped_path(), item_fn)
    }

    fn new_partial_type_id(&mut self, ty: WInferenceType) -> WTypeId {
        let id = WTypeId::from_index(self.types.len());
        self.types.push(ty);
        id
    }

    fn new_known_type_id(&mut self, ty: WType) -> WTypeId {
        self.new_partial_type_id(WInferenceType::Inferred(ty))
    }

    fn new_wildcard_id(&mut self, span: WSpan) -> WTypeId {
        self.new_partial_type_id(WInferenceType::Infer(span))
    }

    fn new_generic_id(&mut self, generic: WGeneric) -> WTypeId {
        self.new_partial_type_id(WInferenceType::Inferred(WType::Generic(generic)))
    }

    fn new_reference_id(&mut self, ty: WTypeId) -> WTypeId {
        let id = WTypeId::from_index(self.types.len());
        let span = self.types[ty.index()].span();
        self.types
            .push(WInferenceType::Inferred(WType::Reference(ty, span)));
        id
    }

    pub fn new_bitvector(&mut self, width: Option<u32>) -> WTypeId {
        self.new_bitvector_like("Bitvector", width)
    }

    fn new_bitvector_like(&mut self, name: &str, width: Option<u32>) -> WTypeId {
        let generics = if let Some(width) = width {
            vec![self.new_known_type_id(WType::Number(width, WSpan::call_site()))]
        } else {
            vec![]
        };

        self.new_known_type_id(WType::Path(WGenericPath {
            leading_colon: Some(WSpan::call_site()),
            segments: vec![
                WGenericPathSegment {
                    ident: WIdent::new(String::from("machine_check"), WSpan::call_site()),
                    generics: None,
                },
                WGenericPathSegment {
                    ident: WIdent::new(String::from(name), WSpan::call_site()),
                    generics: Some(generics),
                },
            ],
        }))
    }

    pub fn new_array(&mut self, array: &IrTypeArray) -> WTypeId {
        let generics = vec![
            self.new_known_type_id(WType::Number(array.index_width, WSpan::call_site())),
            self.new_known_type_id(WType::Number(array.element_width, WSpan::call_site())),
        ];

        self.new_known_type_id(WType::Path(WGenericPath {
            leading_colon: Some(WSpan::call_site()),
            segments: vec![
                WGenericPathSegment {
                    ident: WIdent::new(String::from("machine_check"), WSpan::call_site()),
                    generics: None,
                },
                WGenericPathSegment {
                    ident: WIdent::new(String::from("BitvectorArray"), WSpan::call_site()),
                    generics: Some(generics),
                },
            ],
        }))
    }

    pub fn new_bool(&mut self) -> WTypeId {
        let span = WSpan::call_site();
        self.new_known_type_id(WType::Path(WGenericPath {
            leading_colon: Some(span),
            segments: vec![
                WGenericPathSegment {
                    ident: WIdent::new(String::from("core"), span),
                    generics: None,
                },
                WGenericPathSegment {
                    ident: WIdent::new(String::from("primitive"), span),
                    generics: None,
                },
                WGenericPathSegment {
                    ident: WIdent::new(String::from("bool"), span),
                    generics: None,
                },
            ],
        }))
    }

    pub fn add_base_items(&mut self) {
        let mut lexical_context = WLexicalContext::new();
        lexical_context
            .with_base(
                WGenericPath {
                    leading_colon: Some(WSpan::call_site()),
                    segments: Vec::new(),
                },
                |lexical_context| self.add_syn_items(lexical_context, base_items()),
            )
            .expect("Adding base items should succeed");
    }

    pub fn add_syn_items(
        &mut self,
        lexical_context: &mut WLexicalContext,
        items: Vec<Item>,
    ) -> Result<(), Errors> {
        let mut errors = Vec::new();
        for item in items {
            match self.add_syn_item(lexical_context, item) {
                Ok(()) => {}
                Err(errs) => errors.push(errs),
            }
        }
        Errors::errors_vec_to_result(errors)?;
        Ok(())
    }

    pub fn add_syn_item(
        &mut self,
        lexical_context: &mut WLexicalContext,
        item: Item,
    ) -> Result<(), Errors> {
        let mut errors = Vec::new();

        match item {
            Item::Struct(item) => {
                let path = WIdent::from_syn_ident(item.ident.clone())
                    .into_path()
                    .with_base(lexical_context.base())
                    .without_generics();

                match self.fold_item_struct(lexical_context, item) {
                    Ok(item_struct) => self.definitions.add_struct(path, item_struct),
                    Err(err) => errors.push(err),
                }
            }
            Item::Impl(item) => match self.fold_item_impl(lexical_context, item) {
                Ok(item_impl) => {
                    self.add_impl(lexical_context, item_impl)?;
                }
                Err(err) => errors.push(err),
            },
            Item::Mod(item) => self.process_mod(lexical_context, item)?,
            Item::Trait(item) => {
                let path = WIdent::from_syn_ident(item.ident.clone())
                    .into_path()
                    .with_base(lexical_context.base())
                    .without_generics();

                match self.fold_item_trait(lexical_context, item) {
                    Ok(item) => self.definitions.add_trait(path, item),
                    Err(err) => errors.push(err),
                }
            }
            _ => errors.push(Error::unsupported_syn_construct("Item kind", &item).into()),
        }

        Errors::errors_vec_to_result(errors)?;

        Ok(())
    }

    fn process_mod(
        &mut self,
        lexical_context: &mut WLexicalContext,
        item_mod: ItemMod,
    ) -> Result<(), Errors> {
        let Some((_, items)) = item_mod.content else {
            return Ok(());
        };
        let module_path = WGenericPath::from_ident(WIdent::from_syn_ident(item_mod.ident));
        let module_path = module_path.with_base(lexical_context.base());

        // update the base
        lexical_context.with_base(module_path, |lexical_context| {
            self.add_syn_items(lexical_context, items)
        })
    }

    fn add_impl(
        &mut self,
        lexical_context: &mut WLexicalContext,
        item_impl: WItemImpl<YBuild>,
    ) -> Result<(), Error> {
        let datatype_path = item_impl
            .self_ty
            .clone()
            .with_base(&lexical_context.base().clone().without_generics());
        let Some(self_datatype) = self.definitions.type_id(&datatype_path) else {
            return Err(Error::new(
                ErrorType::IllegalConstruct(String::from("Unknown self type")),
                item_impl.span(),
            ));
        };

        for impl_type in item_impl.impl_item_types {
            let assoc_name = impl_type.left_ident.clone();
            self.definitions.add_assoc_type(
                self_datatype,
                item_impl.trait_.clone(),
                assoc_name,
                impl_type,
            );
        }

        for impl_fn in item_impl.impl_item_fns {
            let fn_name = impl_fn.signature.ident.clone();
            self.definitions
                .add_impl_fn(self_datatype, item_impl.trait_.clone(), fn_name, impl_fn);
        }

        Ok(())
    }
}
