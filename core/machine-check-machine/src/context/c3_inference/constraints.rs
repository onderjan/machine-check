use std::collections::BTreeMap;

use machine_check_common::ir_common::IrStdBinaryOp;

use crate::{
    wir::{
        WBlock, WCall, WCallArg, WExpr, WExprHighCall, WIdent, WIndexedExpr, WIndexedIdent,
        WInferenceType, WMacroableStmt, WStmtAssign, WType, WTypeId, YTac,
    },
    Error, ErrorType,
};

impl super::WInferenceContext {
    pub(super) fn resolve_block_constraints(
        &mut self,
        fn_index: usize,
        types: &BTreeMap<WIdent, WTypeId>,
        block: &WBlock<YTac>,
    ) -> Result<(), Error> {
        eprintln!("Adding constraints for block {:?}", block);
        for stmt in &block.stmts {
            eprintln!("Should add constraints for statement {:#?}", stmt);

            match stmt {
                WMacroableStmt::Assign(assign) => {
                    self.resolve_assignment_constraint(fn_index, types, assign)?;
                }
                WMacroableStmt::If(stmt_if) => {
                    eprintln!("Should add constraints for if {:#?}", stmt_if);
                    self.resolve_block_constraints(fn_index, types, &stmt_if.then_block)?;
                    self.resolve_block_constraints(fn_index, types, &stmt_if.else_block)?;
                }
                WMacroableStmt::PanicMacro(_stmt_panic_macro) => {
                    // panic macro returns a never type
                    // TODO: never type
                }
            }
        }
        Ok(())
    }

    pub fn resolve_assignment_constraint(
        &mut self,
        fn_index: usize,
        types: &BTreeMap<WIdent, WTypeId>,
        assign: &WStmtAssign<YTac>,
    ) -> Result<(), Error> {
        eprintln!("Resolving assignment constraint: {:?}", assign);
        let left = match &assign.left {
            WIndexedIdent::Indexed(_wident, _wident1) => {
                //todo!("Constraints for indexed left")
                return Ok(());
            }
            WIndexedIdent::NonIndexed(ident) => ident,
        };
        let right = match &assign.right {
            WIndexedExpr::Indexed(_base_expr, _ident) => {
                //todo!("Constraints for indexed right")
                return Ok(());
            }
            WIndexedExpr::NonIndexed(expr) => expr,
        };
        eprintln!(
            "Should add constraints for left {:?}, right {:?}",
            left, right
        );

        let left_ty = get_type(types, left)?;

        match right {
            WExpr::Move(right) => {
                let right_ty = get_type(types, right)?;
                self.add_eq_constraint(fn_index, left_ty, right_ty);
                return Ok(());
            }
            WExpr::Call(call) => {
                if self.resolve_call_constraint(fn_index, types, left_ty, call)? {
                    return Ok(());
                }
            }
            WExpr::Field(expr_field) => {
                let base_ty = get_type(types, &expr_field.base)?;
                // TODO: this should be in fixpoint to work with inference well
                let mut base_ty = &self.types[base_ty.index()];

                eprintln!("Field {:?}: base type {:?}", expr_field, base_ty);

                while let WInferenceType::Inferred(WType::Reference(ty, _span)) = base_ty {
                    base_ty = &self.types[ty.index()];
                }

                if let WInferenceType::Inferred(WType::Path(base_path)) = base_ty {
                    eprintln!("Field {:?}: base path {:?}", expr_field, base_path);
                    let base_path = base_path.clone().without_generics();
                    let base_def = self.definitions.datatype(&base_path);
                    eprintln!("Base def: {:?}", base_def);
                    if let Some(base_def) = base_def {
                        if let Some(field) = base_def.def.fields.get(&expr_field.member) {
                            // TODO: dereference
                            eprintln!("Member type: {:?}", field);
                            self.add_eq_constraint(fn_index, left_ty.clone(), field.ty.clone());
                            return Ok(());
                        }
                    }
                }
            }
            WExpr::Struct(expr_struct) => {
                self.add_eq_constraint(fn_index, left_ty, expr_struct.ty.clone());

                let struct_ty = &self.types[expr_struct.ty.index()];

                if let WInferenceType::Inferred(WType::Path(struct_path)) = struct_ty {
                    // add member constraints, this resolves the constraint
                    let struct_path = struct_path.clone().without_generics();
                    if let Some(struct_def) = self.definitions.datatype(&struct_path).cloned() {
                        eprintln!("Struct def: {:?}", struct_def);
                        for (member, value) in &expr_struct.fields {
                            let field = struct_def
                                .def
                                .fields
                                .get(member)
                                .expect("Member should be in structure");

                            let value_ty = types.get(value).expect("Struct value should be typed");
                            self.add_eq_constraint(fn_index, field.ty.clone(), value_ty.clone());
                        }
                    }

                    return Ok(());
                }
            }
            WExpr::Reference(_wexpr_reference) => {
                // TODO: process references
                return Ok(());
            }
            WExpr::Lit(_) => {
                // TODO: process literals
                return Ok(());
                /*if is_property {
                    // ignore
                } else {
                    todo!("Literal")
                }*/
            }
        }

        // assignment constraint not resolved, add it
        self.add_assignment_constraint(fn_index, assign);
        Ok(())
    }

    fn resolve_call_constraint(
        &mut self,
        fn_index: usize,
        types: &BTreeMap<WIdent, WTypeId>,
        left_ty: WTypeId,
        call: &WExprHighCall,
    ) -> Result<bool, Error> {
        eprintln!("Call");
        match call {
            WExprHighCall::Call(call) => {
                self.resolve_normal_call_constraint(fn_index, types, left_ty, call)
            }
            WExprHighCall::StdUnary(unary) => {
                // both not and neg return the same type as the operand
                let operand_ty = get_type(types, &unary.operand)?;
                self.add_eq_constraint(fn_index, left_ty, operand_ty);
                Ok(true)
            }
            WExprHighCall::StdBinary(binary) => {
                let a_ty = get_type(types, &binary.a)?;
                let b_ty = get_type(types, &binary.b)?;

                match binary.op {
                    IrStdBinaryOp::Eq
                    | IrStdBinaryOp::Ne
                    | IrStdBinaryOp::Lt
                    | IrStdBinaryOp::Le
                    | IrStdBinaryOp::Gt
                    | IrStdBinaryOp::Ge => {
                        // constrain the inputs to be of the same type
                        self.add_eq_constraint(fn_index, a_ty, b_ty);
                        // constrain the output to be a Boolean
                        let bool_ty = self.new_bool();
                        self.add_eq_constraint(fn_index, left_ty, bool_ty);
                    }
                    IrStdBinaryOp::BitAnd
                    | IrStdBinaryOp::BitOr
                    | IrStdBinaryOp::BitXor
                    | IrStdBinaryOp::Shl
                    | IrStdBinaryOp::Shr
                    | IrStdBinaryOp::Add
                    | IrStdBinaryOp::Sub
                    | IrStdBinaryOp::Mul
                    | IrStdBinaryOp::Div
                    | IrStdBinaryOp::Rem => {
                        // constrain both inputs to output
                        self.add_eq_constraint(fn_index, left_ty.clone(), a_ty);
                        self.add_eq_constraint(fn_index, left_ty, b_ty);
                    }
                }
                Ok(true)
            }
        }
    }

    fn resolve_normal_call_constraint(
        &mut self,
        fn_index: usize,
        types: &BTreeMap<WIdent, WTypeId>,
        left_ty: WTypeId,
        call: &WCall,
    ) -> Result<bool, Error> {
        eprintln!("Resolving normal call constraint for call {:?}", call);
        if call.fn_path.leading_colon.is_some() && call.fn_path.segments.len() == 3 {
            let segments = &call.fn_path.segments;
            let is_bitvector = segments[1].ident.name() == "Bitvector";
            let is_unsigned = segments[1].ident.name() == "Unsigned";
            let is_signed = segments[1].ident.name() == "Signed";

            eprintln!(
                "Bitvector: {}, unsigned: {}, signed: {}",
                is_bitvector, is_unsigned, is_signed
            );

            if segments[0].ident.name() == "machine_check"
                && (is_bitvector || is_unsigned || is_signed)
                && segments[2].ident.name() == "new"
            {
                let mut width = None;
                if let Some(generics) = &segments[1].generics {
                    if generics.arguments.len() == 1 {
                        let arg = &generics.arguments[0];
                        if let WInferenceType::Inferred(WType::Number(num, _span)) =
                            self.types[arg.index()]
                        {
                            width = Some(num)
                        }
                    }
                }
                let bitvector_ty = if is_bitvector {
                    self.new_bitvector(width)
                } else if is_unsigned {
                    self.new_unsigned(width)
                } else {
                    self.new_signed(width)
                };

                // constrain the output to be a bitvector of the given width
                self.add_eq_constraint(fn_index, left_ty.clone(), bitvector_ty);
                return Ok(true);
            }

            if segments[0].ident.name() == "machine_check"
                && segments[1].ident.name() == "BitvectorArray"
                && segments[2].ident.name() == "new_filled"
                && call.args.len() == 1
            {
                eprintln!("Making new filled {:?}", call);

                // TODO: add constraints
                return Ok(true);
            }

            if segments[0].ident.name() == "machine_check"
                && segments[1].ident.name() == "Ext"
                && segments[2].ident.name() == "ext"
            {
                let mut width = None;
                if let Some(generics) = &segments[1].generics {
                    if generics.arguments.len() == 1 {
                        let arg = &generics.arguments[0];
                        if let WInferenceType::Inferred(WType::Number(num, span)) =
                            self.types[arg.index()]
                        {
                            width = Some((num, span))
                        }
                    }
                }
                let span = call.fn_path.span();
                if call.args.len() != 1 {
                    return Err(Error::new(
                        ErrorType::IllegalConstruct(String::from("Expected exactly 1 argument")),
                        span,
                    ));
                }
                let WCallArg::Ident(ident) = &call.args[0] else {
                    return Err(Error::new(
                        ErrorType::IllegalConstruct(String::from("Expected ident in argument")),
                        span,
                    ));
                };
                let right_ty = get_type(types, ident)?;

                // add constraints

                let right_ty = &self.types[right_ty.index()];

                eprintln!("Should add ext constraints, right type: {:?}", right_ty);
                match right_ty {
                    WInferenceType::Inferred(WType::Path(path)) => {
                        if path.matches_absolute(&["machine_check", "Bitvector"])
                            || path.matches_absolute(&["machine_check", "Signed"])
                            || path.matches_absolute(&["machine_check", "Unsigned"])
                        {
                            // remake the generics
                            let mut path = path.clone();

                            path.segments[1].generics = if let Some((width_arg, span)) = width {
                                let width_ty = self.known_type_id(WType::Number(width_arg, span));
                                Some(vec![width_ty])
                            } else {
                                None
                            };

                            let ty = WType::Path(path);
                            let type_id = self.known_type_id(ty);

                            self.add_eq_constraint(fn_index, left_ty.clone(), type_id);
                        }
                        return Ok(true);
                    }
                    _ => {
                        // non-path ext
                        eprintln!(
                            "Non-path ext right type {:?} from ident {:?}",
                            right_ty, ident
                        );
                    }
                }

                return Ok(false);
            }
        }

        if call.fn_path.leading_colon.is_some() && call.fn_path.segments.len() == 4 {
            let segments = &call.fn_path.segments;
            if segments[0].ident.name() == "std"
                && segments[1].ident.name() == "convert"
                && segments[2].ident.name() == "Into"
                && segments[3].ident.name() == "into"
            {
                let span = call.fn_path.span();
                let WCallArg::Ident(_ident) = &call.args[0] else {
                    return Err(Error::new(
                        ErrorType::IllegalConstruct(String::from("Expected ident in argument")),
                        span,
                    ));
                };
                // TODO: check whether the Into conversion is permitted
                //let right_ty = get_type(types, ident)?;

                if let Some(generics) = &segments[2].generics {
                    if generics.arguments.len() == 1 {
                        // add constraint for the left type
                        let into_ty = generics.arguments[0].clone();
                        eprintln!("Adding Into constraint: {:?} == {:?}", left_ty, into_ty);
                        self.add_eq_constraint(fn_index, left_ty, into_ty);
                    }
                }

                return Ok(true);
            }

            if segments[0].ident.name() == "std"
                && segments[1].ident.name() == "clone"
                && segments[2].ident.name() == "Clone"
                && segments[3].ident.name() == "clone"
            {
                eprintln!("Processing Clone");
                let span = call.fn_path.span();
                if call.args.len() != 1 {
                    return Err(Error::new(
                        ErrorType::IllegalConstruct(String::from("Expected exactly 1 argument")),
                        span,
                    ));
                }
                let WCallArg::Ident(ident) = &call.args[0] else {
                    return Err(Error::new(
                        ErrorType::IllegalConstruct(String::from("Expected ident in argument")),
                        span,
                    ));
                };
                // the right type is a reference of left type
                let right_ty = get_type(types, ident)?;

                let left_ty_reference = self.known_type_id(WType::Reference(left_ty, span));
                self.add_eq_constraint(fn_index, left_ty_reference, right_ty);

                /*let left_type = &self.types[left_ty.index()];
                let right_type = &self.types[right_ty.index()];

                if let Ok(left_type) = left_type.clone().try_into_total() {
                    let left_ty_reference = self.known_type_id(WType::Reference(left_ty, span));
                    self.add_eq_constraint(fn_index, left_ty_reference, right_ty);
                }
                if let Ok(right_type) = right_type.clone().try_into_total() {
                    panic!(
                        "std clone left: {:?}, total right: {:?}",
                        left_type, right_type
                    );
                }*/

                return Ok(true);
            }
        }

        let call_path = call.fn_path.clone().without_generics();

        if let Some(fn_def) = self.definitions.function_by_path(call_path.clone()) {
            let signature = &fn_def.signature;

            let num_expected = signature.inputs.len();
            let num_provided = call.args.len();

            if num_expected != num_provided {
                return Err(Error::new(
                    ErrorType::WrongNumberOfArguments(num_expected, num_provided),
                    call_path.span(),
                ));
            }

            let output_ty = signature.output.clone();

            // constrain left with output
            let mut constraints = vec![(left_ty, output_ty)];

            // constrain each argument
            for (arg_ident, arg) in call.args.iter().zip(signature.inputs.iter()) {
                let constrain_ty = &arg.ty;
                match arg_ident {
                    WCallArg::Ident(ident) => {
                        let arg_ty = get_type(types, ident)?;
                        constraints.push((arg_ty, constrain_ty.clone()));
                    }
                    WCallArg::Literal(_lit) => {
                        // TODO: constrain literal call argument
                    }
                }
            }

            for (type_a, type_b) in constraints {
                self.add_eq_constraint(fn_index, type_a, type_b);
            }

            Ok(true)
        } else {
            // not found
            Err(Error::new(
                ErrorType::UnknownCallFunction(format!("{:?}", call_path)),
                call_path.span(),
            ))
        }
    }
}

fn get_type(types: &BTreeMap<WIdent, WTypeId>, ident: &WIdent) -> Result<WTypeId, Error> {
    if let Some(global_ty) = types.get(ident) {
        return Ok(global_ty.clone());
    }

    Err(Error::new(
        ErrorType::UndefinedVariable(ident.name().to_string()),
        ident.span(),
    ))
}
