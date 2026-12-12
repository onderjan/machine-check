use std::{collections::BTreeMap, fmt::Debug};

use indexmap::IndexMap;
use machine_check_common::{
    iir::{
        description::{IDescription, IFnId, IStruct},
        ty::{IElementaryType, IGeneralType, IType, ITypeId},
    },
    ir_common::IrReference,
};
use proc_macro2::Span;
use syn::{
    punctuated::Punctuated, spanned::Spanned, AngleBracketedGenericArguments, Expr, ExprLit,
    GenericArgument, Ident, Item, Lit, LitInt, Path, PathArguments, PathSegment, Token, Type,
    TypePath, TypeReference,
};

use crate::{
    wir::{WDatatypeId, WDefinitions, WFnId, WTypeDef, YIr},
    Error,
};

mod expr;
mod func;
mod property;

#[derive(Debug, Clone)]
pub struct WLowContext {
    definitions: WDefinitions<YIr>,
    types: Vec<IGeneralType>,
    panic_messages: BTreeMap<u64, String>,
    fn_map: BTreeMap<WFnId, IFnId>,
}

impl WLowContext {
    pub(super) fn new(
        definitions: WDefinitions<YIr>,
        types: Vec<IGeneralType>,
        panic_messages: BTreeMap<u64, String>,
        fn_map: BTreeMap<WFnId, IFnId>,
    ) -> Self {
        Self {
            definitions,
            types,
            panic_messages,
            fn_map,
        }
    }

    pub fn iir_fn_id(&self, id: WFnId) -> IFnId {
        *self
            .fn_map
            .get(&id)
            .expect("IIR function id should be present")
    }

    pub fn definitions(&self) -> &WDefinitions<YIr> {
        &self.definitions
    }

    pub fn panic_messages(&self) -> &BTreeMap<u64, String> {
        &self.panic_messages
    }

    pub fn id_type_def(&self, id: ITypeId) -> &WTypeDef<ITypeId> {
        let ty = self.id_type(id);
        assert!(matches!(ty.reference, IrReference::None));
        let IElementaryType::Struct(struct_id) = ty.inner else {
            panic!("Definition type should be a struct");
        };

        let def_id = WDatatypeId::from_index(struct_id.index());

        let (_name, type_def) = self
            .definitions
            .type_by_id(def_id)
            .expect("Datatype should be found by id");

        type_def
    }

    pub fn id_general_type(&self, id: ITypeId) -> IGeneralType {
        self.types
            .get(id.index())
            .expect("Type id should be present")
            .clone()
    }

    pub fn is_type_copy(&self, id: ITypeId) -> bool {
        let ty = self.id_general_type(id);
        !matches!(
            ty,
            IGeneralType::Normal(IType {
                reference: IrReference::None,
                inner: IElementaryType::Array(_) | IElementaryType::Struct(_)
            })
        )
    }

    pub fn id_type(&self, id: ITypeId) -> IType {
        let result = self.id_general_type(id);
        match result {
            IGeneralType::Normal(ty) => ty,
            _ => {
                panic!("Expected normal IIR type, got {:?}", result)
            }
        }
    }

    pub fn id_syn_type(&self, id: ITypeId, submodule: &str) -> Type {
        enum Outer {
            None,
            PhiArg,
            PanicResult,
        }

        let (outer, itype) = match self.id_general_type(id) {
            IGeneralType::Normal(itype) => (Outer::None, itype),
            IGeneralType::PhiArg(itype) => (Outer::PhiArg, itype),
            IGeneralType::PanicResult(itype) => (Outer::PanicResult, itype),
        };

        let span = Span::call_site();

        let result = match itype.inner {
            IElementaryType::Bitvector(width) => {
                let path = Path {
                    leading_colon: Some(Token![::](span)),
                    segments: Punctuated::from_iter([
                        PathSegment {
                            ident: Ident::new("mck", span),
                            arguments: PathArguments::None,
                        },
                        PathSegment {
                            ident: Ident::new("forward", span),
                            arguments: PathArguments::None,
                        },
                        PathSegment {
                            ident: Ident::new("Bitvector", span),
                            arguments: PathArguments::AngleBracketed(
                                AngleBracketedGenericArguments {
                                    colon2_token: None,
                                    lt_token: Token![<](span),
                                    args: Punctuated::from_iter([GenericArgument::Const(
                                        Expr::Lit(ExprLit {
                                            attrs: Vec::new(),
                                            lit: Lit::Int(LitInt::new(&width.to_string(), span)),
                                        }),
                                    )]),
                                    gt_token: Token![>](span),
                                },
                            ),
                        },
                    ]),
                };
                Type::Path(TypePath { qself: None, path })
            }

            IElementaryType::Array(array) => {
                let path = Path {
                    leading_colon: Some(Token![::](span)),
                    segments: Punctuated::from_iter([
                        PathSegment {
                            ident: Ident::new("mck", span),
                            arguments: PathArguments::None,
                        },
                        PathSegment {
                            ident: Ident::new("forward", span),
                            arguments: PathArguments::None,
                        },
                        PathSegment {
                            ident: Ident::new("Array", span),
                            arguments: PathArguments::AngleBracketed(
                                AngleBracketedGenericArguments {
                                    colon2_token: None,
                                    lt_token: Token![<](span),
                                    args: Punctuated::from_iter([
                                        GenericArgument::Const(Expr::Lit(ExprLit {
                                            attrs: Vec::new(),
                                            lit: Lit::Int(LitInt::new(
                                                &array.index_width.to_string(),
                                                span,
                                            )),
                                        })),
                                        GenericArgument::Const(Expr::Lit(ExprLit {
                                            attrs: Vec::new(),
                                            lit: Lit::Int(LitInt::new(
                                                &array.element_width.to_string(),
                                                span,
                                            )),
                                        })),
                                    ]),
                                    gt_token: Token![>](span),
                                },
                            ),
                        },
                    ]),
                };
                Type::Path(TypePath { qself: None, path })
            }
            IElementaryType::Boolean => {
                let path = Path {
                    leading_colon: Some(Token![::](span)),
                    segments: Punctuated::from_iter([
                        PathSegment {
                            ident: Ident::new("mck", span),
                            arguments: PathArguments::None,
                        },
                        PathSegment {
                            ident: Ident::new("forward", span),
                            arguments: PathArguments::None,
                        },
                        PathSegment {
                            ident: Ident::new("Boolean", span),
                            arguments: PathArguments::None,
                        },
                    ]),
                };
                Type::Path(TypePath { qself: None, path })
            }
            IElementaryType::Struct(struct_id) => {
                let Some((_path, WTypeDef::Struct(type_struct))) = self
                    .definitions
                    .type_by_id(WDatatypeId::from_index(struct_id.index()))
                else {
                    todo!("Not a struct");
                };
                let path: Path = type_struct
                    .item
                    .ident
                    .clone()
                    .into_path()
                    .into_typed_syn(&|type_id| self.id_syn_type(type_id, submodule));
                Type::Path(TypePath { qself: None, path })
            }
        };
        let span = result.span();
        let result = match itype.reference {
            IrReference::Immutable => Type::Reference(TypeReference {
                and_token: Token![&](span),
                lifetime: None,
                mutability: None,
                elem: Box::new(result),
            }),
            IrReference::None => result,
        };

        match outer {
            Outer::None => result,
            Outer::PhiArg => {
                let phi_arg_path = Path {
                    leading_colon: Some(Token![::](span)),
                    segments: Punctuated::from_iter([
                        PathSegment {
                            ident: Ident::new("mck", span),
                            arguments: PathArguments::None,
                        },
                        PathSegment {
                            ident: Ident::new("forward", span),
                            arguments: PathArguments::None,
                        },
                        PathSegment {
                            ident: Ident::new("PhiArg", span),
                            arguments: PathArguments::AngleBracketed(
                                AngleBracketedGenericArguments {
                                    colon2_token: None,
                                    lt_token: Token![<](span),
                                    args: Punctuated::from_iter([GenericArgument::Type(result)]),
                                    gt_token: Token![>](span),
                                },
                            ),
                        },
                    ]),
                };
                Type::Path(TypePath {
                    qself: None,
                    path: phi_arg_path,
                })
            }
            Outer::PanicResult => {
                let phi_arg_path = Path {
                    leading_colon: Some(Token![::](span)),
                    segments: Punctuated::from_iter([
                        PathSegment {
                            ident: Ident::new("mck", span),
                            arguments: PathArguments::None,
                        },
                        PathSegment {
                            ident: Ident::new(submodule, span),
                            arguments: PathArguments::None,
                        },
                        PathSegment {
                            ident: Ident::new("PanicResult", span),
                            arguments: PathArguments::AngleBracketed(
                                AngleBracketedGenericArguments {
                                    colon2_token: None,
                                    lt_token: Token![<](span),
                                    args: Punctuated::from_iter([GenericArgument::Type(result)]),
                                    gt_token: Token![>](span),
                                },
                            ),
                        },
                    ]),
                };
                Type::Path(TypePath {
                    qself: None,
                    path: phi_arg_path,
                })
            }
        }
    }

    pub fn id_elementary_type(&self, id: ITypeId) -> IElementaryType {
        let result = self.id_type(id);
        if !matches!(result.reference, IrReference::None) {
            panic!(
                "Expected elementary type but received reference {:?}",
                result
            );
        }
        result.inner
    }

    pub fn into_syn(self, submodule: &str) -> Vec<Item> {
        self.definitions
            .clone()
            .into_syn(&|type_id: ITypeId| -> Type { self.id_syn_type(type_id, submodule) })
    }

    pub fn into_iir(self) -> Result<IDescription, Error> {
        let mut structs = IndexMap::new();

        for (_path, type_def) in self.definitions.types() {
            let WTypeDef::Struct(struct_def) = type_def else {
                continue;
            };
            let item_struct = &struct_def.item;
            let mut fields = IndexMap::new();
            for (field_name, field) in &item_struct.fields {
                fields.insert(
                    field_name.clone().into_iir(),
                    self.id_elementary_type(field.ty),
                );
            }
            structs.insert(item_struct.ident.clone().into_iir(), IStruct { fields });
        }

        let mut fns = Vec::new();

        for func in self.definitions.functions().iter().flatten() {
            let func = func.clone().into_iir(&self)?;
            fns.push(func);
        }

        Ok(IDescription { structs, fns })
    }
}

fn error(msg: String, span: crate::wir::WSpan) -> crate::Error {
    crate::Error {
        ty: crate::ErrorType::IIRConversionError(msg),
        span,
    }
}
