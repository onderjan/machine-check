use machine_check_common::{
    iir::{
        description::IStructId,
        ty::{IElementaryType, IGeneralType, IType},
    },
    ir_common::{IrReference, IrTypeArray},
};

use super::WTypedContext;
use crate::{wir::WType, Error, ErrorType};

impl WTypedContext {
    pub fn lower_type(&self, ty: WType) -> Result<IGeneralType, Error> {
        match ty {
            WType::Path(path) => {
                if path.matches_absolute(&["machine_check", "Bitvector"])
                    || path.matches_absolute(&["machine_check", "Unsigned"])
                    || path.matches_absolute(&["machine_check", "Signed"])
                {
                    if let Some(generics) = &path.segments[1].generics {
                        if generics.len() == 1 {
                            if let WType::Number(width, _span) = self.wir_type(generics[0]) {
                                return Ok(IGeneralType::Normal(IType {
                                    reference: IrReference::None,
                                    inner: IElementaryType::Bitvector(width),
                                }));
                            }
                        }
                    }
                }

                if path.matches_absolute(&["machine_check", "BitvectorArray"]) {
                    if let Some(generics) = &path.segments[1].generics {
                        if generics.len() == 2 {
                            if let (
                                WType::Number(index_width, _),
                                WType::Number(element_width, _),
                            ) = (self.wir_type(generics[0]), self.wir_type(generics[1]))
                            {
                                return Ok(IGeneralType::Normal(IType {
                                    reference: IrReference::None,
                                    inner: IElementaryType::Array(IrTypeArray {
                                        index_width,
                                        element_width,
                                    }),
                                }));
                            }
                        }
                    }
                }

                if path.matches_absolute(&["mck", "forward", "PhiArg"]) {
                    if let Some(generics) = &path.segments[2].generics {
                        if generics.len() == 1 {
                            let inner = self.wir_type(generics[0]);
                            let inner = self.lower_type(inner.clone())?;
                            let inner = match inner {
                                IGeneralType::Normal(ty) => ty,
                                _ => panic!(
                                    "Expected normal type as phi arg lowered, got {:?}",
                                    inner
                                ),
                            };
                            return Ok(IGeneralType::PhiArg(inner));
                        }
                    }
                }

                if path.matches_absolute(&["mck", "concr", "PanicResult"]) {
                    if let Some(generics) = &path.segments[2].generics {
                        if generics.len() == 1 {
                            let inner = self.wir_type(generics[0]);
                            let inner = self.lower_type(inner.clone())?;
                            let inner = match inner {
                                IGeneralType::Normal(ty) => ty,
                                _ => panic!(
                                    "Expected normal type as panic result lowered, got {:?}",
                                    inner
                                ),
                            };
                            return Ok(IGeneralType::PanicResult(inner));
                        }
                    }
                }

                if path.matches_absolute(&["core", "primitive", "u64"])
                    || path.matches_absolute(&["core", "primitive", "i64"])
                {
                    return Ok(IGeneralType::Normal(IType {
                        reference: IrReference::None,
                        inner: IElementaryType::Bitvector(64),
                    }));
                }

                if path.matches_absolute(&["core", "primitive", "bool"]) {
                    return Ok(IGeneralType::Normal(IType {
                        reference: IrReference::None,
                        inner: IElementaryType::Boolean,
                    }));
                }

                let path = path.clone().without_generics();

                let Some(type_id) = self.definitions.type_id(&path) else {
                    return Err(Error::new(
                        ErrorType::UnknownType(format!("{:?}", path)),
                        path.span(),
                    ));
                };
                Ok(IGeneralType::Normal(IType {
                    reference: IrReference::None,
                    inner: IElementaryType::Struct(IStructId::from_index(type_id.index())),
                }))
            }
            WType::Reference(inner, _span) => {
                let inner = self.wir_type(inner);
                let inner = self.lower_type(inner)?;
                let mut inner = match inner {
                    IGeneralType::Normal(ty) => ty,
                    _ => panic!("Expected normal type as reference lowered, got {:?}", inner),
                };
                inner.reference = IrReference::Immutable;
                Ok(IGeneralType::Normal(inner))
            }
            WType::Number(_num, _wspan) => {
                // add something unused
                Ok(IGeneralType::Normal(IType {
                    reference: IrReference::None,
                    inner: IElementaryType::Boolean,
                }))
            }
            WType::Generic(_generic) => {
                panic!("Cannot lower generic type")
            }
        }
    }
}
