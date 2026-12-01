use indexmap::IndexMap;

use crate::wir::{WIdent, WPath, WTypeId};

pub struct WLexicalContext {
    pub self_ty: Option<WTypeId>,
    pub base: Option<WPath>,
    pub generic_types: IndexMap<WIdent, WTypeId>,
}

impl WLexicalContext {
    pub fn outside() -> Self {
        Self {
            self_ty: None,
            base: None,
            generic_types: IndexMap::new(),
        }
    }

    pub fn inside(self_ty: Option<WTypeId>) -> Self {
        Self {
            self_ty,
            base: None,
            generic_types: IndexMap::new(),
        }
    }

    pub fn add_base(&mut self, base: WPath) {
        self.base = Some(base);
    }

    pub fn add_generic_type(&mut self, ident: WIdent, ty: WTypeId) {
        self.generic_types.insert(ident, ty);
    }
}
