use machine_check_common::{
    ir_common::{IrMckBinaryOp, IrMckUnaryOp, IrStdBinaryOp, IrStdUnaryOp, IrTypeArray},
    Signedness,
};

use crate::{
    wir::{
        WCall, WExpr, WExprField, WExprHighCall, WExprLowCall, WGenericPathSegment, WIdent,
        WMckBinary, WMckExt, WMckNew, WMckUnary, WMethodCall, WStdBinary, WStdUnary, WStmt,
        WStmtAssign, WType, WTypeId, YLowered,
    },
    Error, ErrorType,
};

const CONVERT_MOVE: [[&str; 3]; 6] = [
    ["machine_check", "Bitvector", "as_unsigned"],
    ["machine_check", "Bitvector", "as_signed"],
    ["machine_check", "Unsigned", "cast_bitvector"],
    ["machine_check", "Unsigned", "cast_signed"],
    ["machine_check", "Signed", "cast_bitvector"],
    ["machine_check", "Signed", "cast_unsigned"],
];

const CONVERT_U64: [[&str; 3]; 2] = [
    ["machine_check", "Bitvector", "as_u64"],
    ["machine_check", "Unsigned", "as_u64"],
];

const CONVERT_I64: [[&str; 3]; 2] = [
    ["machine_check", "Bitvector", "as_i64"],
    ["machine_check", "Signed", "as_i64"],
];

impl super::FnLowerer<'_> {
    pub fn lower_call(
        &mut self,
        stmts: &mut Vec<WStmt<YLowered>>,
        left: &WIdent,
        call: WExprHighCall<WTypeId>,
    ) -> Result<WExpr<WTypeId, WExprLowCall<WTypeId>>, Error> {
        match call {
            WExprHighCall::Call(call) => self.lower_normal_call(stmts, left, call),
            WExprHighCall::StdUnary(call) => self.lower_unary(call),
            WExprHighCall::StdBinary(call) => self.lower_binary(stmts, left, call),
            WExprHighCall::MethodCall(call) => self.lower_method_call(stmts, left, call),
        }
    }

    fn lower_method_call(
        &mut self,
        stmts: &mut Vec<WStmt<YLowered>>,
        left: &WIdent,
        call: WMethodCall,
    ) -> Result<WExpr<WTypeId, WExprLowCall<WTypeId>>, Error> {
        // dereference the receiver type first
        let mut receiver_ty = self.local_type(&call.receiver);
        while let WType::Reference(inner, _) = receiver_ty {
            receiver_ty = self.ctx.wir_type(inner)
        }

        // only inherent methods are supported
        // so we lower simply by rewriting to <receiver path>.<method>
        let WType::Path(mut fn_path) = receiver_ty else {
            panic!("Dereferenced receiver type should be a path");
        };
        fn_path.segments.push(WGenericPathSegment {
            ident: call.method,
            generics: None,
        });

        // the receiver must be added as the first argument
        let mut args = vec![call.receiver];
        args.extend(call.args);

        // lower as a normal call
        self.lower_normal_call(stmts, left, WCall { fn_path, args })
    }

    fn lower_normal_call(
        &mut self,
        stmts: &mut Vec<WStmt<YLowered>>,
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

        if CONVERT_MOVE
            .iter()
            .any(|segments| call.fn_path.matches_absolute(segments))
        {
            // Bitvector, Unsigned, Signed have become the same lowered Bitvector type
            // just move
            return Ok(WExpr::Move(call.args[0].clone()));
        }

        let convert64 = if CONVERT_U64
            .iter()
            .any(|segments| call.fn_path.matches_absolute(segments))
        {
            Some(false)
        } else if CONVERT_I64
            .iter()
            .any(|segments| call.fn_path.matches_absolute(segments))
        {
            Some(true)
        } else {
            None
        };

        if let Some(signed) = convert64 {
            // extend to 64 bits with the given signedness
            return Ok(WExpr::Call(WExprLowCall::MckExt(WMckExt {
                signed,
                width: 64,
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
        // it returns a PanicResult, so we need to squash it
        let expr = WExpr::Call(WExprLowCall::Call(call));
        Ok(self.squash_panic_result(stmts, left, expr))
    }

    fn lower_unary(&self, call: WStdUnary) -> Result<WExpr<WTypeId, WExprLowCall<WTypeId>>, Error> {
        let op = match call.op {
            IrStdUnaryOp::Not => IrMckUnaryOp::Not,
            IrStdUnaryOp::Neg => IrMckUnaryOp::Neg,
        };
        Ok(WExpr::Call(WExprLowCall::MckUnary(WMckUnary {
            op,
            operand: call.operand,
        })))
    }

    fn lower_binary(
        &mut self,
        stmts: &mut Vec<WStmt<YLowered>>,
        left: &WIdent,
        call: WStdBinary,
    ) -> Result<WExpr<WTypeId, WExprLowCall<WTypeId>>, Error> {
        let mut arg_a = call.a;
        let mut arg_b = call.b;

        let span = arg_a.span();

        let divrem = matches!(call.op, IrStdBinaryOp::Div | IrStdBinaryOp::Rem);

        let op = match call.op {
            IrStdBinaryOp::BitAnd => IrMckBinaryOp::BitAnd,
            IrStdBinaryOp::BitOr => IrMckBinaryOp::BitOr,
            IrStdBinaryOp::BitXor => IrMckBinaryOp::BitXor,
            IrStdBinaryOp::Shl => IrMckBinaryOp::LogicShl,
            IrStdBinaryOp::Shr => match self.signedness(&arg_a) {
                Some(Signedness::Signed) => IrMckBinaryOp::ArithShr,
                Some(Signedness::Unsigned) => IrMckBinaryOp::LogicShr,
                _ => {
                    return Err(Error::new(
                        ErrorType::CallConversionError("Cannot determine right shift signedness"),
                        span,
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
                    std::mem::swap(&mut arg_a, &mut arg_b);
                }

                let includes_equality = matches!(call.op, IrStdBinaryOp::Le | IrStdBinaryOp::Ge);

                let (Some(left_signedness), Some(right_signedness)) =
                    (self.signedness(&arg_a), self.signedness(&arg_b))
                else {
                    return Err(Error::new(
                        ErrorType::CallConversionError("Cannot determine comparison signedness"),
                        span,
                    ));
                };
                if left_signedness != right_signedness {
                    return Err(Error::new(
                        ErrorType::CallConversionError(
                            "Signedness of compared types does not match",
                        ),
                        span,
                    ));
                }

                match left_signedness {
                    Signedness::None => {
                        return Err(Error::new(
                            ErrorType::CallConversionError(
                                "Cannot compare bitvectors without signedness",
                            ),
                            span,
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
            IrStdBinaryOp::Div => match self.signedness(&arg_a) {
                Some(Signedness::Signed) => IrMckBinaryOp::Sdiv,
                Some(Signedness::Unsigned) => IrMckBinaryOp::Udiv,
                _ => {
                    return Err(Error::new(
                        ErrorType::CallConversionError("Cannot determine division signedness"),
                        span,
                    ))
                }
            },
            IrStdBinaryOp::Rem => match self.signedness(&arg_a) {
                Some(Signedness::Signed) => IrMckBinaryOp::Srem,
                Some(Signedness::Unsigned) => IrMckBinaryOp::Urem,
                _ => {
                    return Err(Error::new(
                        ErrorType::CallConversionError("Cannot determine remainder signedness"),
                        span,
                    ))
                }
            },
        };

        let mut expr = WExpr::Call(WExprLowCall::MckBinary(WMckBinary {
            op,
            a: arg_a,
            b: arg_b,
        }));
        if divrem {
            // the expr returns a PanicResult, replace panic if zero and return the actual result
            expr = self.squash_panic_result(stmts, left, expr);
        }
        Ok(expr)
    }

    fn squash_panic_result(
        &mut self,
        stmts: &mut Vec<WStmt<YLowered>>,
        left: &WIdent,
        expr: WExpr<WTypeId, WExprLowCall<WTypeId>>,
    ) -> WExpr<WTypeId, WExprLowCall<WTypeId>> {
        let span = left.span();
        let left_ty = self.ctx.new_panic_result_id(
            *self
                .local_types
                .get(left)
                .expect("Left arg should be in local types"),
        );

        let panic_result = self.ident_creator.create_temporary_ident(span, left_ty);
        stmts.push(WStmt::Assign(WStmtAssign {
            left: panic_result.clone(),
            right: expr,
        }));

        stmts.extend(self.replace_panic_if_zero(
            WExpr::Field(WExprField {
                base: panic_result.clone(),
                member: WIdent::new(String::from("panic"), span),
            }),
            span,
        ));

        WExpr::Field(WExprField {
            base: panic_result,
            member: WIdent::new(String::from("result"), span),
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
