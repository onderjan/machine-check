use indexmap::IndexMap;
use proc_macro2::Span;
use syn::{ImplItem, Item, ItemImpl, Token, Type, TypePath};

use crate::wir::{
    IntoTypedSyn, WIdent, WImplItemType, WItemFn, WItemImplTrait, WItemStruct, WItemTrait, WPath,
    WTypeId, YStage,
};

#[derive(Debug, Clone, Copy, Hash)]
pub struct WDatatypeId(usize);

impl WDatatypeId {
    pub fn index(&self) -> usize {
        self.0
    }

    pub fn from_index(index: usize) -> WDatatypeId {
        Self(index)
    }
}

#[derive(Debug, Clone, Copy, Hash)]
pub struct WFnId(usize);

#[derive(Debug, Clone, Default)]
pub struct WDatatypeImpl {
    pub assoc_types: IndexMap<WIdent, WImplItemType>,
    pub functions: IndexMap<WIdent, WFnId>,
}

#[derive(Debug, Clone)]
pub struct WStructDef {
    pub item: WItemStruct,
    pub impls: IndexMap<Option<WItemImplTrait>, WDatatypeImpl>,
}

#[derive(Debug, Clone)]
pub enum WTypeDef {
    Trait(WItemTrait),
    Struct(WStructDef),
}

#[derive(Debug, Clone)]
pub struct WDefinitions<Y: YStage> {
    types: IndexMap<WPath, WTypeDef>,
    functions: Vec<Option<WItemFn<Y>>>,
}

impl<Y: YStage> WDefinitions<Y> {
    pub fn empty() -> Self {
        Self {
            types: IndexMap::new(),
            functions: Vec::new(),
        }
    }

    pub fn remove_base(&mut self) {
        self.types.retain(|key, _value| key.leading_colon.is_none());
        eprintln!("Removed base from {:#?}", self);
    }

    pub fn functions(&self) -> &Vec<Option<WItemFn<Y>>> {
        &self.functions
    }

    pub fn types(&self) -> &IndexMap<WPath, WTypeDef> {
        &self.types
    }

    pub fn map_functions<Z: YStage, E>(
        self,
        mut map_fn: impl FnMut(usize, WItemFn<Y>) -> Result<Option<WItemFn<Z>>, E>,
    ) -> Result<WDefinitions<Z>, E> {
        let mut functions = Vec::new();

        for (index, item_fn) in self.functions.into_iter().enumerate() {
            let result = match item_fn {
                Some(item_fn) => map_fn(index, item_fn)?,
                None => None,
            };
            functions.push(result);
        }

        Ok(WDefinitions {
            types: self.types,
            functions,
        })
    }

    pub fn add_trait(&mut self, path: WPath, item: WItemTrait) {
        self.types.insert(path, WTypeDef::Trait(item));
    }

    pub fn add_struct(&mut self, path: WPath, def: WItemStruct) {
        self.types.insert(
            path,
            WTypeDef::Struct(WStructDef {
                item: def,
                impls: IndexMap::new(),
            }),
        );
    }

    pub fn add_fn(&mut self, _fn_path: WPath, def: WItemFn<Y>) -> WFnId {
        // TODO: add fn path
        let fn_id = WFnId(self.functions.len());
        self.functions.push(Some(def));
        fn_id
    }

    pub fn add_impl_fn(
        &mut self,
        datatype_id: WDatatypeId,
        trait_: Option<WItemImplTrait>,
        fn_name: WIdent,
        def: WItemFn<Y>,
    ) {
        let WTypeDef::Struct(datatype) = &mut self.types[datatype_id.0] else {
            panic!("Cannot add impl fn to trait");
        };

        let datatype_impl = datatype.impls.entry(trait_).or_default();
        let fn_id = WFnId(self.functions.len());
        self.functions.push(Some(def));
        datatype_impl.functions.insert(fn_name, fn_id);
    }

    pub fn add_assoc_type(
        &mut self,
        datatype_id: WDatatypeId,
        trait_: Option<WItemImplTrait>,
        assoc_name: WIdent,
        def: WImplItemType,
    ) {
        let WTypeDef::Struct(datatype) = &mut self.types[datatype_id.0] else {
            panic!("Cannot add assoc type to trait");
        };

        let datatype_impl = datatype.impls.entry(trait_).or_default();
        datatype_impl.assoc_types.insert(assoc_name, def);
    }

    pub fn type_def(&self, path: &WPath) -> Option<&WTypeDef> {
        self.types.get(path)
    }

    pub fn function_by_id(&self, id: WFnId) -> &WItemFn<Y> {
        self.functions[id.0]
            .as_ref()
            .expect("Function by id should be available")
    }

    pub fn function_by_path(&self, mut path: WPath) -> Option<&WItemFn<Y>> {
        // pop the last path segment and find the datatype
        let last = path.segments.pop()?;
        let WTypeDef::Struct(datatype) = self.type_def(&path)? else {
            panic!("Cannot add impl fn to trait");
        };
        let inherent_impl = datatype.impls.get(&None)?;
        let fn_id = inherent_impl.functions.get(&last)?;
        Some(self.function_by_id(*fn_id))
    }

    pub fn type_by_id(&self, id: WDatatypeId) -> Option<(&WPath, &WTypeDef)> {
        self.types.get_index(id.0)
    }

    pub fn type_id(&self, path: &WPath) -> Option<WDatatypeId> {
        self.types.get_index_of(path).map(WDatatypeId)
    }

    pub fn into_syn(self, type_fn: &impl Fn(WTypeId) -> Type) -> Vec<Item> {
        let mut items = Vec::new();
        for (_datatype_path, datatype) in self.types {
            let WTypeDef::Struct(struct_type) = datatype else {
                continue;
            };

            let ident = struct_type.item.ident.clone();
            items.push(Item::Struct(struct_type.item.into_typed_syn(type_fn)));
            for (impl_trait, datatype_impl) in struct_type.impls {
                let mut impl_items = Vec::new();

                for (_assoc_ident, assoc_type) in datatype_impl.assoc_types {
                    impl_items.push(ImplItem::Type(assoc_type.into_typed_syn(type_fn)))
                }

                for (_fn_ident, fn_id) in datatype_impl.functions {
                    if let Some(func) = self.functions[fn_id.0].clone() {
                        impl_items.push(ImplItem::Fn(func.into_typed_syn(type_fn)));
                    }
                }

                let trait_ = if let Some(impl_trait) = impl_trait {
                    let path = impl_trait.into_typed_syn(type_fn);
                    Some((None, path, Token![for](Span::call_site())))
                } else {
                    None
                };

                let self_ty = Box::new(Type::Path(TypePath {
                    qself: None,
                    path: ident.clone().into_path().into_typed_syn(type_fn),
                }));

                items.push(Item::Impl(ItemImpl {
                    attrs: vec![],
                    defaultness: None,
                    unsafety: None,
                    impl_token: Token![impl](Span::call_site()),
                    generics: Default::default(),
                    trait_,
                    self_ty,
                    brace_token: Default::default(),
                    items: impl_items,
                }));
            }
        }

        items
    }
}
