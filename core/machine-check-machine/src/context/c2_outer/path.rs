use syn::{
    AngleBracketedGenericArguments, Expr, GenericArgument, Lit, Path, PathArguments, Type, TypePath,
};

use crate::{
    context::WOuterContext,
    wir::{
        WIdent, WInferenceType, WPath, WPathGenerics, WPathSegment, WSpan, WType, WTypeId,
        WTypePath, WTypePathSegment,
    },
    Error, ErrorType,
};

impl WOuterContext {
    pub fn fold_partial_type(
        &mut self,
        ty: Type,
        self_ty: Option<WTypeId>,
    ) -> Result<WTypeId, Error> {
        let ty_span = WSpan::from_syn(&ty);
        match ty {
            Type::Path(type_path) => {
                let type_path = self.fold_type_path(type_path, self_ty)?;
                if let Some(self_ty) = self_ty {
                    if type_path.matches_relative(&["Self"]) {
                        return Ok(self_ty);
                    }
                }
                let ty = WInferenceType::Inferred(WType::Path(type_path));
                Ok(self.partial_type_id(ty))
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
                let inner = self.fold_partial_type(*type_reference.elem, self_ty)?;
                let ty = WInferenceType::Inferred(WType::Reference(inner, span));
                Ok(self.partial_type_id(ty))
            }
            _ => Err(Error::unsupported_construct("Type", ty_span)),
        }
    }

    pub fn fold_type_path(
        &mut self,
        type_path: TypePath,
        self_ty: Option<WTypeId>,
    ) -> Result<WTypePath, Error> {
        if let Some(qself) = type_path.qself {
            return Err(Error::unsupported_construct(
                "Qualified self",
                WSpan::from_syn(&qself.ty),
            ));
        }

        let path = self.fold_partial_path(type_path.path, self_ty)?;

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
        self_ty: Option<WTypeId>,
    ) -> Result<WPath, Error> {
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
                    Some(self.fold_partial_path_arguments(arguments, self_ty)?)
                }
                PathArguments::Parenthesized(parenthesized) => {
                    return Err(Error::unsupported_construct(
                        "Function generics",
                        WSpan::from_syn(&parenthesized),
                    ))
                }
            };

            segments.push(WPathSegment {
                ident: WIdent::from_syn_ident(segment.ident),
                generics,
            })
        }

        Ok(WPath {
            leading_colon,
            segments,
        })
    }

    fn fold_partial_path_arguments(
        &mut self,
        generics: AngleBracketedGenericArguments,
        self_ty: Option<WTypeId>,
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

                            let ty = WInferenceType::Inferred(WType::Number(num, arg_span));
                            self.partial_type_id(ty)
                        }
                        _ => {
                            return Err(Error::unsupported_construct(
                                "Non-integer const generic argument",
                                arg_span,
                            ))
                        }
                    },
                    Expr::Infer(infer) => {
                        let ty = WInferenceType::Infer(WSpan::from_syn(&infer));
                        self.partial_type_id(ty)
                    }
                    _ => {
                        return Err(Error::unsupported_construct(
                            "Non-literal const generic argument",
                            arg_span,
                        ))
                    }
                },
                GenericArgument::Type(Type::Infer(infer)) => {
                    let ty = WInferenceType::Infer(WSpan::from_syn(&infer));
                    self.partial_type_id(ty)
                }
                GenericArgument::Type(ty) => self.fold_partial_type(ty, self_ty)?,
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
