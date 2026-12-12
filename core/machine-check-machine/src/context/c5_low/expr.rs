use crate::{
    context::{
        c5_low::{error, func::WFnData},
        WLowContext,
    },
    wir::{
        WDatatypeId, WExpr, WExprField, WExprLowCall, WExprReference, WExprStruct, WIdent, WMckNew,
        WSpan, WTypeDef,
    },
    Error,
};

use machine_check_common::iir::{
    expr::{
        call::{IArrayRead, IArrayWrite, ICall, IExprCall, IMckNew, IPhi},
        op::{IMckBinary, IMckExt, IMckUnary},
        IExpr, IExprField, IExprReference, IExprStruct,
    },
    ty::{IElementaryType, IGeneralType, IType, ITypeId},
    variable::IVarId,
};

impl WExpr<ITypeId> {
    pub(super) fn into_iir(
        self,
        ctx: &WLowContext,
        fn_data: &WFnData,
    ) -> Result<Option<IExpr>, Error> {
        Ok(Some(match self {
            WExpr::Move(ident) => {
                let var_id = from_variable_map(ident, fn_data)?;
                IExpr::Move(var_id)
            }
            WExpr::Call(expr_call) => match expr_call {
                WExprLowCall::Call(call) => {
                    let fn_id = ctx
                        .definitions()
                        .function_id_by_path(call.fn_path.clone().without_generics())
                        .expect("Call function should be present");
                    let fn_id = ctx.iir_fn_id(fn_id);

                    let args = call
                        .args
                        .into_iter()
                        .map(|arg| {
                            from_variable_map(arg, fn_data).expect("Arg should be in variable map")
                        })
                        .collect();

                    IExpr::Call(IExprCall::Call(ICall { func: fn_id, args }))
                }
                WExprLowCall::MckUnary(unary) => {
                    let operand = from_variable_map(unary.operand, fn_data)?;
                    IExpr::Call(IExprCall::MckUnary(IMckUnary {
                        op: unary.op,
                        operand,
                    }))
                }
                WExprLowCall::MckBinary(binary) => {
                    let a = from_variable_map(binary.a, fn_data)?;
                    let b = from_variable_map(binary.b, fn_data)?;

                    IExpr::Call(IExprCall::MckBinary(IMckBinary {
                        op: binary.op,
                        a,
                        b,
                    }))
                }
                WExprLowCall::MckExt(mck_ext) => {
                    let inner = from_variable_map(mck_ext.from, fn_data)?;

                    IExpr::Call(IExprCall::MckExt(IMckExt {
                        signed: mck_ext.signed,
                        width: mck_ext.width,
                        inner,
                    }))
                }
                WExprLowCall::MckNew(mck_new) => IExpr::Call(IExprCall::MckNew(match mck_new {
                    WMckNew::Bitvector(bitvector) => IMckNew::Bitvector(bitvector),
                    WMckNew::BitvectorArray(ir_type_array, element) => {
                        let element = from_variable_map(element, fn_data)?;
                        IMckNew::BitvectorArray(ir_type_array, element)
                    }
                })),
                WExprLowCall::BooleanNew(value) => IExpr::Call(IExprCall::BooleanNew(value)),
                WExprLowCall::Phi(phi) => {
                    let condition = from_variable_map(phi.condition, fn_data)?;
                    let left = from_variable_map(phi.then_ident, fn_data)?;
                    let right = from_variable_map(phi.else_ident, fn_data)?;
                    IExpr::Call(IExprCall::Phi(IPhi {
                        condition,
                        then_var_id: left,
                        else_var_id: right,
                    }))
                }
                WExprLowCall::PhiTaken(taken) => {
                    // translate as a move, ignore condition
                    let var_id = from_variable_map(taken.ident, fn_data)?;
                    return Ok(Some(IExpr::Move(var_id)));
                }
                WExprLowCall::PhiNotTaken => {
                    // do not translate to IIR as it is not needed there
                    return Ok(None);
                }
                WExprLowCall::StdClone(ident) | WExprLowCall::StdCloneValue(ident) => {
                    // there is no difference between reference and value in IIR
                    // translate as move
                    let var_id = from_variable_map(ident, fn_data)?;
                    return Ok(Some(IExpr::Move(var_id)));
                }
                WExprLowCall::ArrayRead(read) => {
                    let base = from_variable_map(read.base, fn_data)?;
                    let index = from_variable_map(read.index, fn_data)?;
                    IExpr::Call(IExprCall::ArrayRead(IArrayRead { base, index }))
                }
                WExprLowCall::ArrayWrite(write) => {
                    let base = from_variable_map(write.base, fn_data)?;
                    let element = from_variable_map(write.element, fn_data)?;
                    let index = from_variable_map(write.index, fn_data)?;
                    IExpr::Call(IExprCall::ArrayWrite(IArrayWrite {
                        base,
                        element,
                        index,
                    }))
                }
            },
            WExpr::Field(expr_field) => IExpr::Field(expr_field.into_iir(ctx, fn_data)?),
            WExpr::Struct(expr_struct) => IExpr::Struct(expr_struct.into_iir(ctx, fn_data)?),
            WExpr::Reference(expr_reference) => IExpr::Reference(match expr_reference {
                WExprReference::Ident(ident) => {
                    IExprReference::Ident(from_variable_map(ident, fn_data)?)
                }
                WExprReference::Field(expr_field) => {
                    IExprReference::Field(expr_field.into_iir(ctx, fn_data)?)
                }
            }),
            WExpr::Lit(_) => {
                // literals should have been converted previously
                panic!("Cannot convert literal into IIR");
            }
        }))
    }
}

impl WExprField {
    pub(super) fn into_iir(
        self,
        ctx: &WLowContext,
        fn_data: &WFnData,
    ) -> Result<IExprField, Error> {
        let base_span = self.base.span();
        let base_var_id = from_variable_map(self.base, fn_data)?;
        let base_var_info = fn_data.var_data(base_var_id);

        let member_index = match &base_var_info.ty {
            IGeneralType::Normal(IType { inner, .. }) => {
                let unresolved_base =
                    || Err(error(String::from("Unresolved field base"), base_span));

                let IElementaryType::Struct(base_struct_id) = inner else {
                    return unresolved_base();
                };

                let datatype_id = WDatatypeId::from_index(base_struct_id.index());

                let Some((_base_ty_path, WTypeDef::Struct(base_ty))) =
                    ctx.definitions().type_by_id(datatype_id)
                else {
                    return unresolved_base();
                };

                let Some(member_index) = base_ty.item.fields.get_index_of(&self.member) else {
                    return Err(error(
                        String::from("Unresolved field member"),
                        self.member.span(),
                    ));
                };
                member_index
            }
            IGeneralType::PhiArg(_) => {
                panic!(
                    "Field variable type {:?} should be not be phi arg",
                    base_var_info.ty
                )
            }
            IGeneralType::PanicResult(_) => match self.member.name() {
                "panic" => 0,
                "result" => 1,
                _ => {
                    panic!(
                        "Panic result field should be 'panic' or 'result', not {:?}",
                        self.member
                    )
                }
            },
        };

        Ok(IExprField {
            base: base_var_id,
            member_index,
        })
    }
}

impl WExprStruct<ITypeId> {
    pub(super) fn into_iir(
        self,
        ctx: &WLowContext,
        fn_data: &WFnData,
    ) -> Result<IExprStruct, Error> {
        let general_type = ctx.id_general_type(self.ty);
        if let IGeneralType::PanicResult(_ty) = general_type {
            // TODO: resolve this normally
            let mut result = None;
            let mut panic = None;

            for (field_key, field_value) in self.fields {
                let field_var = from_variable_map(field_value, fn_data)?;
                match field_key.name() {
                    "panic" => {
                        panic = Some(field_var);
                    }
                    "result" => {
                        result = Some(field_var);
                    }
                    _ => {
                        panic!("Unexpected panic result field {:?}", field_key);
                    }
                }
            }

            let panic = panic.expect("Expected panic field in panic result");
            let result = result.expect("Expected result field in panic result");

            return Ok(IExprStruct {
                fields: vec![panic, result],
            });
        }

        let WTypeDef::Struct(base_ty) = ctx.id_type_def(self.ty) else {
            panic!("Struct expression should have struct type");
        };

        let num_fields = base_ty.item.fields.len();

        let mut fields = vec![None; num_fields];

        for (field_key, field_value) in self.fields {
            let field_key_span = field_key.span();
            let Some(member_index) = base_ty.item.fields.get_index_of(&field_key) else {
                return Err(error(String::from("Field not in struct"), field_key_span));
            };

            let field_var = from_variable_map(field_value, fn_data)?;

            fields[member_index] = Some(field_var);
        }

        let mut result = Vec::with_capacity(num_fields);

        for field in fields {
            let Some(field) = field else {
                return Err(error(
                    String::from("Missing struct field"),
                    WSpan::call_site(),
                ));
            };
            result.push(field);
        }

        Ok(IExprStruct { fields: result })
    }
}

fn from_variable_map(ident: WIdent, fn_data: &WFnData) -> Result<IVarId, Error> {
    let span = ident.span();
    let ident = ident.into_iir();
    if let Some(local_var_id) = fn_data.ident_var(&ident) {
        Ok(local_var_id)
    } else {
        Err(error(
            String::from("Identifier not found in variables"),
            span,
        ))
    }
}
