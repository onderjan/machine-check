use std::collections::BTreeMap;

use indexmap::IndexMap;

use crate::{
    wir::{WGenericPath, WIdent, WTypeId},
    Error, ErrorType,
};

pub struct WLexicalContext {
    self_ty: Option<WTypeId>,
    base: WGenericPath<WTypeId>,
    generic_types: BTreeMap<WIdent, WTypeId>,
}

impl WLexicalContext {
    pub fn new() -> Self {
        Self {
            self_ty: None,
            base: WGenericPath::empty(),
            generic_types: BTreeMap::new(),
        }
    }

    pub fn base(&self) -> &WGenericPath<WTypeId> {
        &self.base
    }

    pub fn with_base<T>(
        &mut self,
        mut base: WGenericPath<WTypeId>,
        closure: impl FnOnce(&mut Self) -> T,
    ) -> T {
        std::mem::swap(&mut self.base, &mut base);
        let result = closure(self);
        std::mem::swap(&mut self.base, &mut base);
        result
    }

    pub fn self_ty(&self) -> Option<WTypeId> {
        self.self_ty
    }

    pub fn with_opt_self_ty<T>(
        &mut self,
        mut self_ty: Option<WTypeId>,
        closure: impl FnOnce(&mut Self) -> T,
    ) -> T {
        std::mem::swap(&mut self.self_ty, &mut self_ty);
        let result = closure(self);
        std::mem::swap(&mut self.self_ty, &mut self_ty);
        result
    }

    pub fn with_self_ty<T>(&mut self, self_ty: WTypeId, closure: impl FnOnce(&mut Self) -> T) -> T {
        self.with_opt_self_ty(Some(self_ty), closure)
    }

    pub fn with_generic_types<T>(
        &mut self,
        types: &IndexMap<WIdent, WTypeId>,
        closure: impl FnOnce(&mut Self) -> T,
    ) -> Result<T, Error> {
        // ensure there is no prohibited shadowing
        for (ident, _) in types {
            if self.generic_types.contains_key(ident) {
                return Err(Error::new(
                    ErrorType::ShadowingGeneric(ident.name().to_string()),
                    ident.span(),
                ));
            }
        }

        // insert given generic types
        for (ident, id) in types {
            self.generic_types.insert(ident.clone(), *id);
        }

        // run the closure
        let result = closure(self);

        // remove given generic types
        for (ident, _) in types {
            assert!(self.generic_types.remove(ident).is_some());
        }

        Ok(result)
    }

    pub fn generic_types(&self) -> &BTreeMap<WIdent, WTypeId> {
        &self.generic_types
    }
}
