use proc_macro2::Span;
use std::fmt::Debug;
use std::hash::Hash;
use syn::{
    punctuated::Punctuated, AngleBracketedGenericArguments, GenericArgument, Path, PathArguments,
    PathSegment, Token, Type,
};

use crate::wir::{ident::WIdent, WSpan};

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct WGenericPathSegment<T: Clone> {
    pub ident: WIdent,
    pub generics: Option<Vec<T>>,
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct WGenericPath<T: Clone> {
    pub leading_colon: Option<WSpan>,
    pub segments: Vec<WGenericPathSegment<T>>,
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct WPath {
    pub leading_colon: Option<WSpan>,
    pub segments: Vec<WIdent>,
}

impl<T: Clone> WGenericPathSegment<T> {
    pub fn remap<R: Clone>(self, remap_fn: &mut impl FnMut(T) -> R) -> WGenericPathSegment<R> {
        let generics = self
            .generics
            .map(|generics| generics.into_iter().map(remap_fn).collect());

        WGenericPathSegment {
            ident: self.ident,
            generics,
        }
    }
}

impl<T: Clone + Debug> Debug for WGenericPathSegment<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        Debug::fmt(&self.ident, f)?;
        if let Some(generics) = &self.generics {
            // turbofish is not retained here
            // it is supplemented by outer context
            write!(f, "<")?;
            let mut first = true;
            for arg in generics {
                if first {
                    first = false;
                } else {
                    write!(f, ",")?;
                }
                Debug::fmt(&arg, f)?;
            }

            write!(f, ">")?;
        }
        Ok(())
    }
}

impl<T: Clone> WGenericPath<T> {
    pub fn empty() -> Self {
        WGenericPath {
            leading_colon: None,
            segments: Vec::new(),
        }
    }

    pub fn from_ident(ident: WIdent) -> Self {
        WGenericPath {
            leading_colon: None,
            segments: vec![WGenericPathSegment {
                ident,
                generics: None,
            }],
        }
    }

    pub fn with_base(mut self, base: &Self) -> Self {
        if self.leading_colon.is_some() {
            // the path is already complete by itself
            return self;
        }

        self.leading_colon = base.leading_colon;
        let mut segments = base.segments.clone();
        segments.append(&mut self.segments);
        self.segments = segments;
        self
    }

    pub fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> Path {
        let leading_span = if let Some(leading_colon) = self.leading_colon {
            leading_colon.first()
        } else {
            Span::call_site()
        };
        Path {
            leading_colon: if self.leading_colon.is_some() {
                Some(Token![::](leading_span))
            } else {
                None
            },

            segments: Punctuated::from_iter(self.segments.into_iter().map(|segment| {
                let arguments = match segment.generics {
                    Some(generics) => {
                        let span = segment.ident.span();
                        let args = Punctuated::from_iter(
                            generics
                                .into_iter()
                                .map(|arg| GenericArgument::Type(type_fn(arg))),
                        );
                        // turbofish is not retained here
                        // it must be supplemented from outer context if necessary
                        PathArguments::AngleBracketed(AngleBracketedGenericArguments {
                            colon2_token: None,
                            lt_token: Token![<](span.first()),
                            args,
                            gt_token: Token![>](span.first()),
                        })
                    }
                    None => PathArguments::None,
                };
                PathSegment {
                    ident: segment.ident.into(),
                    arguments,
                }
            })),
        }
    }

    pub fn resolve_self(self, self_path: &WGenericPath<T>) -> Self {
        if self.leading_colon.is_some() {
            return self;
        }

        let Some(first_segment) = self.segments.first() else {
            return self;
        };

        if first_segment.ident.name() == "Self" && first_segment.generics.is_none() {
            //let span = first_segment.ident.span();
            let mut result = self_path.clone();
            //result.set_span(span);
            result.segments.extend(self.segments.into_iter().skip(1));

            result
        } else {
            self
        }
    }

    pub fn without_generics(self) -> WPath {
        WPath {
            leading_colon: self.leading_colon,
            segments: self
                .segments
                .into_iter()
                .map(|segment| segment.ident)
                .collect(),
        }
    }

    pub fn span(&self) -> WSpan {
        if let Some(leading_colon) = self.leading_colon {
            leading_colon
        } else {
            self.segments
                .first()
                .map(|first| first.ident.span())
                .unwrap_or(WSpan::call_site())
        }
    }

    pub fn get_ident(&self) -> Option<&WIdent> {
        if self.leading_colon.is_none()
            && self.segments.len() == 1
            && self.segments[0].generics.is_none()
        {
            Some(&self.segments[0].ident)
        } else {
            None
        }
    }

    /// Returns true if the path is absolute and the segment idents start with the given strings.
    ///
    /// Does not take generics into account.
    pub fn starts_with_absolute(&self, segments: &[&str]) -> bool {
        if self.leading_colon.is_none() {
            return false;
        }
        if self.segments.len() < segments.len() {
            return false;
        }
        for (self_segment, other_segment) in self.segments.iter().zip(segments.iter()) {
            if self_segment.ident.name() != *other_segment {
                return false;
            }
        }
        true
    }

    /// Returns true if the path is absolute and the segment idents match the given strings.
    ///
    /// Does not take generics into account.
    pub fn matches_absolute(&self, segments: &[&str]) -> bool {
        if self.leading_colon.is_none() {
            return false;
        }
        if self.segments.len() != segments.len() {
            return false;
        }
        for (self_segment, other_segment) in self.segments.iter().zip(segments.iter()) {
            if self_segment.ident.name() != *other_segment {
                return false;
            }
        }
        true
    }

    /// Returns true if the path is relative and the segment idents match the given strings.
    ///
    /// Does not take generics into account.
    pub fn matches_relative(&self, segments: &[&str]) -> bool {
        if self.leading_colon.is_some() {
            return false;
        }
        if self.segments.len() != segments.len() {
            return false;
        }
        for (self_segment, other_segment) in self.segments.iter().zip(segments.iter()) {
            if self_segment.ident.name() != *other_segment {
                return false;
            }
        }
        true
    }

    pub fn remap<R: Clone>(self, remap_fn: &mut impl FnMut(T) -> R) -> WGenericPath<R> {
        let leading_colon = self.leading_colon;
        let segments = self
            .segments
            .into_iter()
            .map(|segment| segment.remap(remap_fn))
            .collect();
        WGenericPath {
            leading_colon,
            segments,
        }
    }
}

impl<T: Clone + Debug> Debug for WGenericPath<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut skip_leading = self.leading_colon.is_none();
        for segment in &self.segments {
            if skip_leading {
                skip_leading = false;
            } else {
                write!(f, "::")?;
            }
            Debug::fmt(&segment, f)?;
        }
        Ok(())
    }
}

impl WPath {
    pub fn empty() -> Self {
        WPath {
            leading_colon: None,
            segments: Vec::new(),
        }
    }

    pub fn from_ident(ident: WIdent) -> Self {
        Self {
            leading_colon: None,
            segments: vec![ident],
        }
    }

    pub fn span(&self) -> WSpan {
        if let Some(leading_colon) = self.leading_colon {
            leading_colon
        } else {
            self.segments
                .first()
                .map(|first| first.span())
                .unwrap_or(WSpan::call_site())
        }
    }

    pub fn with_base(mut self, base: &Self) -> Self {
        if self.leading_colon.is_some() {
            // the path is already complete by itself
            return self;
        }

        self.leading_colon = base.leading_colon;
        let mut segments = base.segments.clone();
        segments.append(&mut self.segments);
        self.segments = segments;
        self
    }

    pub fn into_generic<T: Clone>(self) -> WGenericPath<T> {
        WGenericPath {
            leading_colon: self.leading_colon,
            segments: self
                .segments
                .into_iter()
                .map(|ident| WGenericPathSegment {
                    ident,
                    generics: None,
                })
                .collect(),
        }
    }

    pub fn into_syn(self) -> Path {
        let leading_span = if let Some(leading_colon) = self.leading_colon {
            leading_colon.first()
        } else {
            Span::call_site()
        };
        Path {
            leading_colon: if self.leading_colon.is_some() {
                Some(Token![::](leading_span))
            } else {
                None
            },

            segments: Punctuated::from_iter(self.segments.into_iter().map(|segment| PathSegment {
                ident: segment.into(),
                arguments: PathArguments::None,
            })),
        }
    }
}

impl Debug for WPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.leading_colon.is_some() {
            f.write_str("::")?;
        }

        let mut first = true;
        for ident in &self.segments {
            if first {
                first = false;
            } else {
                f.write_str("::")?;
            }
            Debug::fmt(&ident, f)?;
        }
        Ok(())
    }
}
