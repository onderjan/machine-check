use indexmap::IndexMap;
use syn::{
    AngleBracketedGenericArguments, Expr, GenericArgument, Lit, Path, PathArguments, Type, TypePath,
};

use crate::{
    context::WOuterContext,
    wir::{
        WGenericPath, WGenericPathSegment, WIdent, WPath, WPathGenerics, WSpan, WType, WTypeId,
        WTypePath, WTypePathSegment,
    },
    Error, ErrorType,
};

pub struct WPathContext {
    self_ty: Option<WTypeId>,
    base: Option<WPath>,
    generic_types: IndexMap<WIdent, WTypeId>,
}

impl WPathContext {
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

impl WOuterContext {
    pub fn fold_partial_type(
        &mut self,
        ty: Type,
        path_context: &WPathContext,
    ) -> Result<WTypeId, Error> {
        let ty_span = WSpan::from_syn(&ty);
        match ty {
            Type::Path(type_path) => {
                let mut type_path = self.fold_type_path(type_path, path_context)?;
                if type_path.leading_colon.is_none() && type_path.segments.len() == 1 {
                    let ident = &type_path.segments[0].ident;
                    if let Some(generic_ty) = path_context.generic_types.get(ident) {
                        eprintln!("Found generic type: {:?}", generic_ty);
                        return Ok(*generic_ty);
                    }
                }

                if let Some(self_ty) = path_context.self_ty {
                    if type_path.matches_relative(&["Self"]) {
                        return Ok(self_ty);
                    }
                }

                if type_path.leading_colon.is_none() {
                    if let Some(base) = &path_context.base {
                        type_path.leading_colon = base.leading_colon;
                        let mut segments: Vec<WTypePathSegment> = base
                            .segments
                            .iter()
                            .map(|ident| WTypePathSegment {
                                ident: ident.clone(),
                                generics: None,
                            })
                            .collect();
                        segments.append(&mut type_path.segments);
                        type_path.segments = segments;
                    }
                }

                Ok(self.new_known_type_id(WType::Path(type_path)))
            }
            Type::Reference(type_reference) => {
                let span = WSpan::from_syn(&type_reference);
                if type_reference.lifetime.is_some() {
                    return Err(Error::unsupported_construct(
                        "Reference with lifetime",
                        ty_span,
                    ));
                }
                if type_reference.mutability.is_some() {
                    return Err(Error::unsupported_construct(
                        "Reference with mutability",
                        ty_span,
                    ));
                }
                let inner = self.fold_partial_type(*type_reference.elem, path_context)?;
                Ok(self.new_known_type_id(WType::Reference(inner, span)))
            }
            _ => Err(Error::unsupported_construct("Type", ty_span)),
        }
    }

    pub fn fold_type_path(
        &mut self,
        type_path: TypePath,
        path_context: &WPathContext,
    ) -> Result<WTypePath, Error> {
        if let Some(qself) = type_path.qself {
            return Err(Error::unsupported_construct(
                "Qualified self",
                WSpan::from_syn(&qself.ty),
            ));
        }

        let path = self.fold_partial_path(type_path.path, path_context)?;

        let mut segments = Vec::new();
        for segment in path.segments {
            let generics = if let Some(generics) = segment.generics {
                if generics.turbofish.is_some() {
                    return Err(Error::new(
                        ErrorType::IllegalConstruct(String::from("Turbofish in type")),
                        segment.ident.span(),
                    ));
                }
                Some(generics.arguments)
            } else {
                None
            };
            segments.push(WTypePathSegment {
                ident: segment.ident,
                generics,
            });
        }

        Ok(WTypePath {
            leading_colon: path.leading_colon,
            segments,
        })
    }

    pub fn fold_partial_path(
        &mut self,
        path: Path,
        path_context: &WPathContext,
    ) -> Result<WGenericPath, Error> {
        let leading_colon = path.leading_colon.map(|c| WSpan::from_syn(&c));
        let mut segments = Vec::new();
        for segment in path.segments.into_iter() {
            if segment.ident == "super" || segment.ident == "crate" || segment.ident == "$crate" {
                return Err(Error::unsupported_construct(
                    "Path segment super / crate / $crate",
                    WSpan::from_span(segment.ident.span()),
                ));
            }

            let generics = match segment.arguments {
                PathArguments::None => None,
                PathArguments::AngleBracketed(arguments) => {
                    Some(self.fold_partial_path_arguments(arguments, path_context)?)
                }
                PathArguments::Parenthesized(parenthesized) => {
                    return Err(Error::unsupported_construct(
                        "Function generics",
                        WSpan::from_syn(&parenthesized),
                    ))
                }
            };

            segments.push(WGenericPathSegment {
                ident: WIdent::from_syn_ident(segment.ident),
                generics,
            })
        }

        Ok(WGenericPath {
            leading_colon,
            segments,
        })
    }

    fn fold_partial_path_arguments(
        &mut self,
        generics: AngleBracketedGenericArguments,
        path_context: &WPathContext,
    ) -> Result<WPathGenerics, Error> {
        let turbofish = generics
            .colon2_token
            .map(|turbofish| WSpan::from_syn(&turbofish));
        let mut arguments: Vec<WTypeId> = Vec::new();
        for argument in generics.args {
            let arg_span = WSpan::from_syn(&argument);
            let arg_result = match argument {
                GenericArgument::Const(expr) => match expr {
                    Expr::Lit(expr_lit) => match expr_lit.lit {
                        Lit::Int(lit_int) => {
                            let Ok(num) = lit_int.base10_parse::<u32>() else {
                                return Err(Error::unsupported_construct(
                                    "Const generic argument not fitting in u32",
                                    arg_span,
                                ));
                            };

                            self.new_known_type_id(WType::Number(num, arg_span))
                        }
                        _ => {
                            return Err(Error::unsupported_construct(
                                "Non-integer const generic argument",
                                arg_span,
                            ))
                        }
                    },
                    Expr::Infer(infer) => self.new_wildcard_id(WSpan::from_syn(&infer)),
                    _ => {
                        return Err(Error::unsupported_construct(
                            "Non-literal const generic argument",
                            arg_span,
                        ))
                    }
                },
                GenericArgument::Type(Type::Infer(infer)) => {
                    self.new_wildcard_id(WSpan::from_syn(&infer))
                }
                GenericArgument::Type(ty) => self.fold_partial_type(ty, path_context)?,
                _ => {
                    return Err(Error::unsupported_construct(
                        "Type of generic argument",
                        arg_span,
                    ))
                }
            };

            arguments.push(arg_result);
        }
        Ok(WPathGenerics {
            turbofish,
            arguments,
        })
    }
}
