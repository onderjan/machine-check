use indexmap::IndexMap;
use machine_check_common::iir::ty::ITypeId;
use proc_macro2::Span;
use syn::{ImplItem, Item, ItemImpl, Token, Type, TypePath};

use crate::{
    wir::{
        IntoTypedSyn, WGenericPath, WGenericPathSegment, WIdent, WImplItemType, WItemFn,
        WItemImplTrait, WItemStruct, WItemTrait, WPath, WSpan, WType, WTypeId, YStage,
    },
    Error, ErrorType, Errors,
};

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct WDatatypeId(usize);

impl WDatatypeId {
    pub fn index(&self) -> usize {
        self.0
    }

    pub fn from_index(index: usize) -> WDatatypeId {
        Self(index)
    }
}

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct WFnId(usize);

impl WFnId {
    #[allow(dead_code)]
    pub fn index(&self) -> usize {
        self.0
    }

    pub fn from_index(index: usize) -> Self {
        Self(index)
    }
}

#[derive(Debug, Clone)]
pub struct WDatatypeImpl<T: Clone> {
    pub assoc_types: IndexMap<WIdent, WImplItemType<T>>,
    pub functions: IndexMap<WIdent, WFnId>,
}

impl<T: Clone> Default for WDatatypeImpl<T> {
    fn default() -> Self {
        Self {
            assoc_types: Default::default(),
            functions: Default::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct WStructDef<T: Clone> {
    pub item: WItemStruct<T>,
    pub impls: IndexMap<Option<WItemImplTrait>, WDatatypeImpl<T>>,
}

#[derive(Debug, Clone)]
pub enum WTypeDef<T: Clone> {
    Trait(WItemTrait<T>),
    Struct(WStructDef<T>),
}

#[derive(Debug, Clone)]
pub struct WDefinitions<Y: YStage> {
    types: IndexMap<WPath, WTypeDef<Y::TypeId>>,
    functions: Vec<Option<WItemFn<Y>>>,
}

impl WDatatypeImpl<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WDatatypeImpl<ITypeId> {
        let assoc_types = self
            .assoc_types
            .into_iter()
            .map(|(ident, assoc_type)| (ident, assoc_type.remap(remap_fn)))
            .collect();
        let functions = self.functions;
        WDatatypeImpl {
            assoc_types,
            functions,
        }
    }
}

impl WStructDef<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WStructDef<ITypeId> {
        let item = self.item.remap(remap_fn);
        let impls = self
            .impls
            .into_iter()
            .map(|(key, value)| (key, value.remap(remap_fn)))
            .collect();

        WStructDef { item, impls }
    }
}

impl WTypeDef<WTypeId> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WTypeDef<ITypeId> {
        match self {
            WTypeDef::Trait(def) => WTypeDef::Trait(def.remap(remap_fn)),
            WTypeDef::Struct(def) => WTypeDef::Struct(def.remap(remap_fn)),
        }
    }
}

impl<Y: YStage> WDefinitions<Y> {
    pub fn new(
        types: IndexMap<WPath, WTypeDef<Y::TypeId>>,
        functions: Vec<Option<WItemFn<Y>>>,
    ) -> Self {
        Self { types, functions }
    }

    pub fn empty() -> Self {
        Self {
            types: IndexMap::new(),
            functions: Vec::new(),
        }
    }

    pub fn remove_base(&mut self) {
        self.types.retain(|key, _value| key.leading_colon.is_none());
    }

    pub fn functions(&self) -> &Vec<Option<WItemFn<Y>>> {
        &self.functions
    }

    pub fn types(&self) -> &IndexMap<WPath, WTypeDef<Y::TypeId>> {
        &self.types
    }

    pub fn map_functions<Z: YStage<TypeId = Y::TypeId>>(
        self,
        mut map_fn: impl FnMut(usize, WItemFn<Y>) -> Result<Option<WItemFn<Z>>, Errors>,
    ) -> Result<WDefinitions<Z>, Errors> {
        let mut functions = Vec::new();
        for (index, item_fn) in self.functions.into_iter().enumerate() {
            let result = match item_fn {
                Some(item_fn) => map_fn(index, item_fn),
                None => Ok(None),
            };
            functions.push(result);
        }

        Ok(WDefinitions {
            types: self.types,
            functions: Errors::flat_result(functions)?,
        })
    }

    pub fn add_trait(&mut self, path: WPath, item: WItemTrait<Y::TypeId>) {
        self.types.insert(path, WTypeDef::Trait(item));
    }

    pub fn add_struct(&mut self, path: WPath, def: WItemStruct<Y::TypeId>) {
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
        def: WImplItemType<Y::TypeId>,
    ) {
        let WTypeDef::Struct(datatype) = &mut self.types[datatype_id.0] else {
            panic!("Cannot add assoc type to trait");
        };

        let datatype_impl = datatype.impls.entry(trait_).or_default();
        datatype_impl.assoc_types.insert(assoc_name, def);
    }

    pub fn type_def(&self, path: &WPath) -> Option<&WTypeDef<Y::TypeId>> {
        self.types.get(path)
    }

    pub fn field_type(&self, base_ty: &WType, member: &WIdent) -> Result<Y::TypeId, Error> {
        let span = member.span();
        let WType::Path(base_path) = base_ty else {
            return Err(Error::new(ErrorType::NotAStruct, span));
        };

        let base_path = base_path.clone().without_generics();
        let Some(WTypeDef::Struct(base_def)) = self.type_def(&base_path) else {
            return Err(Error::new(ErrorType::NotAStruct, span));
        };

        let Some(field) = base_def.item.fields.get(member) else {
            return Err(Error::new(
                ErrorType::NoSuchField(member.name().to_string()),
                span,
            ));
        };

        Ok(field.ty)
    }

    pub fn allowed_index_types(
        &self,
        indexed_ty: &WType,
        span: WSpan,
    ) -> Result<[WGenericPath<WTypeId>; 2], Error> {
        let (index_width, _element_width) = self.array_width_types(indexed_ty, span)?;

        Ok([create_u64(span), create_bitvec(index_width, span)])
    }

    pub fn array_element_type(
        &self,
        indexed_ty: &WType,
        span: WSpan,
    ) -> Result<WGenericPath<WTypeId>, Error> {
        let (_index_width, element_width) = self.array_width_types(indexed_ty, span)?;
        Ok(create_bitvec(element_width, span))
    }

    pub fn array_width_types(
        &self,
        indexed_ty: &WType,
        span: WSpan,
    ) -> Result<(WTypeId, WTypeId), Error> {
        // TODO: generic indexable types
        let WType::Path(path) = indexed_ty else {
            return Err(Error::new(ErrorType::NotIndexable, span));
        };

        if !path.matches_absolute(&["machine_check", "BitvectorArray"]) {
            return Err(Error::new(ErrorType::NotIndexable, span));
        }
        let Some(generics) = &path.segments[1].generics else {
            return Err(Error::new(ErrorType::NotIndexable, span));
        };
        if generics.len() != 2 {
            return Err(Error::new(ErrorType::NotIndexable, span));
        }
        Ok((generics[0], generics[1]))
    }

    pub fn function_by_id(&self, id: WFnId) -> &WItemFn<Y> {
        self.functions[id.0]
            .as_ref()
            .expect("Function by id should be available")
    }

    pub fn function_id_by_path(&self, mut path: WPath) -> Option<WFnId> {
        // pop the last path segment and find the datatype
        let last = path.segments.pop()?;
        let WTypeDef::Struct(datatype) = self.type_def(&path)? else {
            panic!("Cannot add impl fn to trait");
        };
        let inherent_impl = datatype.impls.get(&None)?;
        inherent_impl.functions.get(&last).copied()
    }

    pub fn function_by_path(&self, path: WPath) -> Option<&WItemFn<Y>> {
        let fn_id = self.function_id_by_path(path)?;
        Some(self.function_by_id(fn_id))
    }

    pub fn type_by_id(&self, id: WDatatypeId) -> Option<(&WPath, &WTypeDef<Y::TypeId>)> {
        self.types.get_index(id.0)
    }

    pub fn type_id(&self, path: &WPath) -> Option<WDatatypeId> {
        self.types.get_index_of(path).map(WDatatypeId)
    }

    pub fn into_syn(self, type_fn: &impl Fn(Y::TypeId) -> Type) -> Vec<Item> {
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

pub fn create_u64(span: WSpan) -> WGenericPath<WTypeId> {
    WGenericPath {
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
                ident: WIdent::new(String::from("u64"), span),
                generics: None,
            },
        ],
    }
}

pub fn create_bitvec(width: WTypeId, span: WSpan) -> WGenericPath<WTypeId> {
    WGenericPath {
        leading_colon: Some(span),
        segments: vec![
            WGenericPathSegment {
                ident: WIdent::new(String::from("machine_check"), span),
                generics: None,
            },
            WGenericPathSegment {
                ident: WIdent::new(String::from("Bitvector"), span),
                generics: Some(vec![width]),
            },
        ],
    }
}
