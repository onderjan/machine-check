use std::{collections::BTreeMap, fmt::Debug};

use mck::panic::message::{
    PANIC_MSG_DIV_BY_ZERO, PANIC_MSG_REM_BY_ZERO, PANIC_NUM_DIV_BY_ZERO, PANIC_NUM_FIRST_NORMAL,
    PANIC_NUM_REM_BY_ZERO,
};

use crate::wir::{WDefinitions, WGenericPath, WGenericPathSegment, WIdent, WType, WTypeId, YTac};

mod convert;
mod lower;

#[derive(Debug)]
pub struct WTypedContext {
    definitions: WDefinitions<YTac>,
    types: Vec<crate::wir::WType>,
    boolean_type_id: WTypeId,
    panic_type_id: WTypeId,
    panic_messages: BTreeMap<u64, String>,
    next_panic_num: u64,
}

impl WTypedContext {
    pub(super) fn new(
        definitions: WDefinitions<YTac>,
        types: Vec<WType>,
        boolean_type_id: WTypeId,
        panic_type_id: WTypeId,
    ) -> Self {
        let panic_messages = BTreeMap::from_iter([
            (PANIC_NUM_DIV_BY_ZERO, String::from(PANIC_MSG_DIV_BY_ZERO)),
            (PANIC_NUM_REM_BY_ZERO, String::from(PANIC_MSG_REM_BY_ZERO)),
        ]);
        let next_panic_num = PANIC_NUM_FIRST_NORMAL;

        Self {
            definitions,
            types,
            boolean_type_id,
            panic_type_id,
            panic_messages,
            next_panic_num,
        }
    }

    pub fn boolean_type_id(&self) -> WTypeId {
        self.boolean_type_id
    }

    pub fn panic_type_id(&self) -> WTypeId {
        self.panic_type_id
    }

    pub fn wir_type(&self, id: WTypeId) -> WType {
        self.types[id.index()].clone()
    }

    pub fn definitions(&self) -> &WDefinitions<YTac> {
        &self.definitions
    }

    fn new_type_id(&mut self, ty: WType) -> WTypeId {
        let type_id = WTypeId::from_index(self.types.len());
        self.types.push(ty);
        type_id
    }

    fn new_phi_arg_id(&mut self, inner: WTypeId) -> WTypeId {
        let inner_ty = self.types[inner.index()].clone();
        let span = inner_ty.span();

        let ty = WType::Path(WGenericPath {
            leading_colon: Some(span),
            segments: vec![
                WGenericPathSegment {
                    ident: WIdent::new(String::from("mck"), span),
                    generics: None,
                },
                WGenericPathSegment {
                    ident: WIdent::new(String::from("forward"), span),
                    generics: None,
                },
                WGenericPathSegment {
                    ident: WIdent::new(String::from("PhiArg"), span),
                    generics: Some(vec![inner]),
                },
            ],
        });
        self.new_type_id(ty)
    }

    fn new_panic_result_id(&mut self, inner: WTypeId) -> WTypeId {
        let inner_ty = self.types[inner.index()].clone();
        let span = inner_ty.span();

        let ty = WType::Path(WGenericPath {
            leading_colon: Some(span),
            segments: vec![
                WGenericPathSegment {
                    ident: WIdent::new(String::from("mck"), span),
                    generics: None,
                },
                WGenericPathSegment {
                    ident: WIdent::new(String::from("concr"), span),
                    generics: None,
                },
                WGenericPathSegment {
                    ident: WIdent::new(String::from("PanicResult"), span),
                    generics: Some(vec![inner]),
                },
            ],
        });
        self.new_type_id(ty)
    }
}
