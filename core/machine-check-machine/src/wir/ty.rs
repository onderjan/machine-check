use std::fmt::Debug;

use crate::wir::{WGenericPath, WSpan};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WTypeId(usize);

impl WTypeId {
    pub fn from_index(index: usize) -> WTypeId {
        Self(index)
    }

    pub fn index(&self) -> usize {
        self.0
    }
}

#[derive(Clone, Hash, PartialEq, Eq, Debug)]
pub enum WGenericKind {
    Type,
    U32,
}

#[derive(Clone, Hash, PartialEq, Eq, Debug)]
pub enum WGenericLocation {
    TraitSelf,
    Type(usize),
    Impl(usize),
    // TODO: generic fns
    // Fn(usize),
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct WGeneric {
    pub kind: WGenericKind,
    pub location: WGenericLocation,
    pub span: WSpan,
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub enum WType {
    Path(WGenericPath<WTypeId>),
    Reference(WTypeId, WSpan),
    Number(u32, WSpan),
    Generic(WGeneric),
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub enum WInferenceType {
    Inferred(WType),
    IntLiteral(WSpan),
    Infer(WSpan),
}

impl WType {
    pub fn span(&self) -> WSpan {
        match self {
            WType::Path(path) => {
                if let Some(last) = path.segments.last() {
                    last.ident.span()
                } else {
                    WSpan::call_site()
                }
            }
            WType::Reference(_inner, span) => *span,
            WType::Number(_num, span) => *span,
            WType::Generic(generic) => generic.span,
        }
    }
}

impl WInferenceType {
    pub fn span(&self) -> WSpan {
        match self {
            WInferenceType::Inferred(ty) => ty.span(),
            WInferenceType::Infer(span) => *span,
            WInferenceType::IntLiteral(span) => *span,
        }
    }
}

impl Debug for WType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Path(path) => Debug::fmt(&path, f),
            Self::Reference(type_id, _span) => {
                write!(f, "&")?;
                Debug::fmt(&type_id, f)
            }
            WType::Number(num, _span) => write!(f, "number {}", num),
            WType::Generic(generic) => {
                write!(f, "generic {:?} at {:?}", generic.kind, generic.location)
            }
        }
    }
}

impl Debug for WInferenceType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Inferred(ty) => Debug::fmt(&ty, f),
            Self::IntLiteral(_span) => {
                write!(f, "(integer)")
            }
            Self::Infer(_span) => write!(f, "_"),
        }
    }
}

impl Debug for WTypeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "@{}", self.0)
    }
}
