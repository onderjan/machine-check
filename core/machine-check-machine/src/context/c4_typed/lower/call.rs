use machine_check_common::{
    ir_common::{IrMckBinaryOp, IrMckUnaryOp, IrStdBinaryOp, IrStdUnaryOp, IrTypeArray},
    Signedness,
};

use crate::{
    wir::{
        WCall, WExpr, WExprHighCall, WExprLowCall, WIdent, WMckBinary, WMckExt, WMckNew, WMckUnary,
        WStdBinary, WStdUnary, WType, WTypeId,
    },
    Error, ErrorType,
};

impl super::FnLowerer<'_> {
    pub fn lower_call(
        &self,
        left: &WIdent,
        call: WExprHighCall<WTypeId>,
    ) -> Result<WExpr<WTypeId, WExprLowCall<WTypeId>>, Error> {
        Ok(WExpr::Call(match call {
            WExprHighCall::Call(call) => return self.lower_normal_call(left, call),
            WExprHighCall::StdUnary(call) => WExprLowCall::MckUnary(self.lower_unary(call)),
            WExprHighCall::StdBinary(call) => WExprLowCall::MckBinary(self.lower_binary(call)?),
        }))
    }

    fn lower_normal_call(
        &self,
        left: &WIdent,
        call: WCall<WTypeId>,
    ) -> Result<WExpr<WTypeId, WExprLowCall<WTypeId>>, Error> {
        let left_ty = self.local_type(left);

        let is_bitvector_new =
            call.fn_path
                .matches_absolute(&["machine_check", "Bitvector", "new"]);
        let is_unsigned_new = call
            .fn_path
            .matches_absolute(&["machine_check", "Unsigned", "new"]);
        let is_signed_new = call
            .fn_path
            .matches_absolute(&["machine_check", "Signed", "new"]);

        if (is_bitvector_new || is_unsigned_new || is_signed_new) && call.args.len() == 1 {
            let widths = self.extract_widths(&left_ty);
            assert_eq!(widths.len(), 1);
            // just make into an extension of what will be in the integer argument
            return Ok(WExpr::Call(WExprLowCall::MckExt(WMckExt {
                signed: is_signed_new,
                width: widths[0],
                from: call.args[0].clone(),
            })));
        }

        if call
            .fn_path
            .matches_absolute(&["machine_check", "BitvectorArray", "new_filled"])
            && call.args.len() == 1
        {
            let widths = self.extract_widths(&left_ty);
            assert_eq!(widths.len(), 2);

            let array = IrTypeArray {
                index_width: widths[0],
                element_width: widths[1],
            };
            return Ok(WExpr::Call(WExprLowCall::MckNew(WMckNew::BitvectorArray(
                array,
                call.args[0].clone(),
            ))));
        }

        if call
            .fn_path
            .matches_absolute(&["std", "convert", "Into", "into"])
            && call.args.len() == 1
        {
            // TODO: check types
            // just make into move
            return Ok(WExpr::Move(call.args[0].clone()));
        }

        if call
            .fn_path
            .matches_absolute(&["machine_check", "Ext", "ext"])
            && call.args.len() == 1
        {
            let arg = &call.args[0];
            // signedness is determined by the argument
            let signedness = self
                .signedness(arg)
                .expect("Ext argument should have signedness established");

            let signed = match signedness {
                Signedness::None => panic!("Ext argument should be signed or unsigned"),
                Signedness::Unsigned => false,
                Signedness::Signed => true,
            };

            // the extension width is the result (left type) width
            let widths = self.extract_widths(&left_ty);
            assert_eq!(widths.len(), 1);

            return Ok(WExpr::Call(WExprLowCall::MckExt(WMckExt {
                signed,
                width: widths[0],
                from: arg.clone(),
            })));
        }

        if call
            .fn_path
            .matches_absolute(&["std", "clone", "Clone", "clone"])
            && call.args.len() == 1
        {
            let call = WExprLowCall::StdClone(call.args[0].clone());
            return Ok(WExpr::Call(call));
        }

        let without_generics = call.fn_path.clone().without_generics();

        // TODO: signature error
        if self
            .ctx
            .definitions()
            .function_by_path(without_generics)
            .is_none()
        {
            panic!(
                "Call should be in signatures due to constraints: {:?}",
                call
            );
        }

        // must be a correct call due to the constraints placed
        Ok(WExpr::Call(WExprLowCall::Call(call)))
    }

    fn lower_unary(&self, call: WStdUnary) -> WMckUnary {
        let op = match call.op {
            IrStdUnaryOp::Not => IrMckUnaryOp::Not,
            IrStdUnaryOp::Neg => IrMckUnaryOp::Neg,
        };
        WMckUnary {
            op,
            operand: call.operand,
        }
    }

    fn lower_binary(&self, call: WStdBinary) -> Result<WMckBinary, Error> {
        let mut left_arg = call.a;
        let mut right_arg = call.b;

        let op = match call.op {
            IrStdBinaryOp::BitAnd => IrMckBinaryOp::BitAnd,
            IrStdBinaryOp::BitOr => IrMckBinaryOp::BitOr,
            IrStdBinaryOp::BitXor => IrMckBinaryOp::BitXor,
            IrStdBinaryOp::Shl => IrMckBinaryOp::LogicShl,
            IrStdBinaryOp::Shr => match self.signedness(&left_arg) {
                Some(Signedness::Signed) => IrMckBinaryOp::ArithShr,
                Some(Signedness::Unsigned) => IrMckBinaryOp::LogicShr,
                _ => {
                    return Err(Error::new(
                        ErrorType::CallConversionError("Cannot determine right shift signedness"),
                        left_arg.span(),
                    ))
                }
            },
            IrStdBinaryOp::Add => IrMckBinaryOp::Add,
            IrStdBinaryOp::Sub => IrMckBinaryOp::Sub,
            IrStdBinaryOp::Mul => IrMckBinaryOp::Mul,
            IrStdBinaryOp::Eq => IrMckBinaryOp::Eq,
            IrStdBinaryOp::Ne => IrMckBinaryOp::Ne,
            IrStdBinaryOp::Lt | IrStdBinaryOp::Le | IrStdBinaryOp::Gt | IrStdBinaryOp::Ge => {
                if matches!(call.op, IrStdBinaryOp::Gt | IrStdBinaryOp::Ge) {
                    // swap arguments
                    std::mem::swap(&mut left_arg, &mut right_arg);
                }

                let includes_equality = matches!(call.op, IrStdBinaryOp::Le | IrStdBinaryOp::Ge);

                let (Some(left_signedness), Some(right_signedness)) =
                    (self.signedness(&left_arg), self.signedness(&right_arg))
                else {
                    return Err(Error::new(
                        ErrorType::CallConversionError("Cannot determine comparison signedness"),
                        left_arg.span(),
                    ));
                };
                if left_signedness != right_signedness {
                    return Err(Error::new(
                        ErrorType::CallConversionError(
                            "Signedness of compared types does not match",
                        ),
                        left_arg.span(),
                    ));
                }

                match left_signedness {
                    Signedness::None => {
                        return Err(Error::new(
                            ErrorType::CallConversionError(
                                "Cannot compare bitvectors without signedness",
                            ),
                            left_arg.span(),
                        ))
                    }
                    Signedness::Unsigned => {
                        if includes_equality {
                            IrMckBinaryOp::Ule
                        } else {
                            IrMckBinaryOp::Ult
                        }
                    }
                    Signedness::Signed => {
                        if includes_equality {
                            IrMckBinaryOp::Sle
                        } else {
                            IrMckBinaryOp::Slt
                        }
                    }
                }
            }
            IrStdBinaryOp::Div => match self.signedness(&left_arg) {
                Some(Signedness::Signed) => IrMckBinaryOp::Sdiv,
                Some(Signedness::Unsigned) => IrMckBinaryOp::Udiv,
                _ => {
                    return Err(Error::new(
                        ErrorType::CallConversionError("Cannot determine division signedness"),
                        left_arg.span(),
                    ))
                }
            },
            IrStdBinaryOp::Rem => match self.signedness(&left_arg) {
                Some(Signedness::Signed) => IrMckBinaryOp::Srem,
                Some(Signedness::Unsigned) => IrMckBinaryOp::Urem,
                _ => {
                    return Err(Error::new(
                        ErrorType::CallConversionError("Cannot determine remainder signedness"),
                        left_arg.span(),
                    ))
                }
            },
        };

        Ok(WMckBinary {
            op,
            a: left_arg,
            b: right_arg,
        })
    }

    fn extract_widths(&self, left_ty: &WType) -> Vec<u32> {
        let WType::Path(left_ty) = left_ty else {
            panic!("Type should be a path");
        };
        let Some(generics) = left_ty
            .segments
            .last()
            .and_then(|last| last.generics.as_ref())
        else {
            panic!("Type should have last segment generics");
        };
        let mut widths = Vec::new();
        for arg in generics {
            let WType::Number(width, _) = self.ctx.wir_type(*arg) else {
                panic!("Generic argument should contain width as a number");
            };
            widths.push(width);
        }
        widths
    }
}
