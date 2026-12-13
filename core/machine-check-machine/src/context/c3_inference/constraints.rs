use std::collections::BTreeMap;

use indexmap::IndexMap;
use machine_check_common::ir_common::IrStdBinaryOp;

use crate::{
    wir::{
        create_u64, WBlock, WCall, WExprHighCall, WGenericLocation, WGenericPathSegment, WHighExpr,
        WIdent, WInferenceType, WMacroableStmt, WMethodCall, WPlace, WProjection, WSpan,
        WStmtAssign, WType, WTypeDef, WTypeId, YTac,
    },
    Error, ErrorType,
};

impl super::WInferenceContext {
    pub(super) fn add_block_constraints(
        &mut self,
        fn_index: usize,
        block: &WBlock<YTac>,
    ) -> Result<(), Error> {
        for stmt in &block.stmts {
            match stmt {
                WMacroableStmt::Assign(assign) => {
                    // add constraints for the places
                    self.add_place_constraints(fn_index, &assign.left);
                    if let WHighExpr::Place(place) | WHighExpr::Reference { place } = &assign.right
                    {
                        self.add_place_constraints(fn_index, place)
                    }

                    // and for the assignment itself
                    self.add_assignment_constraint(fn_index, assign);
                }
                WMacroableStmt::If(stmt_if) => {
                    self.add_block_constraints(fn_index, &stmt_if.then_block)?;
                    self.add_block_constraints(fn_index, &stmt_if.else_block)?;
                }
                WMacroableStmt::PanicMacro(_stmt_panic_macro) => {
                    // panic macro returns a never type
                    // TODO: never type
                }
            }
        }
        Ok(())
    }

    fn add_place_constraints(&mut self, fn_index: usize, place: &WPlace) {
        for (projection_index, projection) in place.projections.iter().enumerate() {
            match projection {
                WProjection::Index(index_ident) => {
                    // the index needs an index constraint to its base place
                    let base_place = WPlace {
                        base: place.base.clone(),
                        projections: place.projections[0..projection_index].to_vec(),
                    };
                    self.add_index_constraint(fn_index, base_place, index_ident.clone());
                }
                WProjection::Deref | WProjection::Field(_) => {}
            }
        }
    }

    pub(super) fn resolve_assignment_constraint(
        &mut self,
        fn_index: usize,
        variables: &BTreeMap<WIdent, WTypeId>,
        assign: &WStmtAssign<YTac>,
    ) -> Result<(), Error> {
        let Some(left_ty) = self.place_type(variables, &assign.left)? else {
            // left type not resolved yet
            // add the constraint to constrants to resolve and return
            self.add_assignment_constraint(fn_index, assign);
            return Ok(());
        };

        let right = &assign.right;

        match right {
            WHighExpr::Place(place) => {
                // try to resolve the place type
                if let Some(right_ty) = self.place_type(variables, place)? {
                    // the left type and right type should be equal
                    self.add_eq_constraint(fn_index, left_ty, right_ty);
                    return Ok(());
                }
            }
            WHighExpr::Reference { place } => {
                // try to resolve the place type
                if let Some(right_ty) = self.place_type(variables, place)? {
                    // the left type is a reference of the right type
                    let ref_right_ty =
                        self.known_type_id(WType::Reference(right_ty, place.base.span()));
                    self.add_eq_constraint(fn_index, left_ty, ref_right_ty);
                    return Ok(());
                }
            }
            WHighExpr::Call(call) => {
                if self.resolve_call_constraint(fn_index, variables, left_ty, call)? {
                    return Ok(());
                }
            }
            WHighExpr::Struct(expr_struct) => {
                self.add_eq_constraint(fn_index, left_ty, expr_struct.ty);

                let struct_ty = &self.types[expr_struct.ty.index()];

                if let WInferenceType::Inferred(WType::Path(struct_path)) = struct_ty {
                    // add member constraints, this resolves the constraint
                    let struct_path = struct_path.clone().without_generics();
                    if let Some(WTypeDef::Struct(struct_def)) =
                        self.definitions.type_def(&struct_path).cloned()
                    {
                        for (member, value) in &expr_struct.fields {
                            let field = struct_def
                                .item
                                .fields
                                .get(member)
                                .expect("Member should be in structure");

                            let value_ty =
                                variables.get(value).expect("Struct value should be typed");
                            self.add_eq_constraint(fn_index, field.ty, *value_ty);
                        }
                    }

                    return Ok(());
                }
            }
            WHighExpr::Lit(expr_lit) => {
                // constrain left to be of the literal type
                let lit_ty = match &expr_lit.lit {
                    syn::Lit::Int(lit) => {
                        self.partial_type_id(WInferenceType::IntLiteral(WSpan::from_syn(&lit)))
                    }
                    syn::Lit::Bool(_) => self.boolean_type_id,
                    _ => {
                        return Err(Error::unsupported_syn_construct(
                            "Literal that is not integer/bool",
                            &expr_lit.lit,
                        ));
                    }
                };
                self.add_eq_constraint(fn_index, left_ty, lit_ty);
                return Ok(());
            }
        }

        // assignment constraint not resolved, add it
        self.add_assignment_constraint(fn_index, assign);
        Ok(())
    }

    fn resolve_call_constraint(
        &mut self,
        fn_index: usize,
        variables: &BTreeMap<WIdent, WTypeId>,
        left_ty: WTypeId,
        call: &WExprHighCall<WTypeId>,
    ) -> Result<bool, Error> {
        match call {
            WExprHighCall::Call(call) => {
                if let Some(result) =
                    self.resolve_special_call_constraint(fn_index, variables, left_ty, call)?
                {
                    return Ok(result);
                }
                self.resolve_normal_call_constraint(fn_index, variables, left_ty, call)
            }
            WExprHighCall::MethodCall(method_call) => {
                self.resolve_method_constraint(fn_index, variables, left_ty, method_call)
            }
            WExprHighCall::StdUnary(unary) => {
                // both not and neg return the same type as the operand
                let operand_ty = get_type(variables, &unary.operand)?;
                self.add_eq_constraint(fn_index, left_ty, operand_ty);
                Ok(true)
            }
            WExprHighCall::StdBinary(binary) => {
                let a_ty = get_type(variables, &binary.a)?;
                let b_ty = get_type(variables, &binary.b)?;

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
                        self.add_eq_constraint(fn_index, left_ty, self.boolean_type_id);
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
                        self.add_eq_constraint(fn_index, left_ty, a_ty);
                        self.add_eq_constraint(fn_index, left_ty, b_ty);
                    }
                }
                Ok(true)
            }
        }
    }

    fn instantiate(
        &mut self,
        type_id: WTypeId,
        generic_map: &mut IndexMap<WGenericLocation, WTypeId>,
    ) -> Result<WTypeId, Error> {
        let WInferenceType::Inferred(ty) = self.types[type_id.index()].clone() else {
            panic!("Instantiated type should be inferred");
        };

        Ok(match ty {
            WType::Path(mut path) => {
                // instantiate every type on the path
                let mut dirty = false;
                for segment in &mut path.segments {
                    if let Some(generics) = &mut segment.generics {
                        for type_id in generics {
                            let instantiated = self.instantiate(*type_id, generic_map)?;
                            if instantiated != *type_id {
                                *type_id = instantiated;
                                dirty = true;
                            }
                        }
                    }
                }
                if dirty {
                    self.known_type_id(WType::Path(path))
                } else {
                    type_id
                }
            }
            WType::Reference(referenced, span) => {
                // instantiate the referenced type
                let inst_referenced = self.instantiate(referenced, generic_map)?;
                if inst_referenced != referenced {
                    self.known_type_id(WType::Reference(inst_referenced, span))
                } else {
                    type_id
                }
            }
            WType::Number(..) => {
                // nothing to instantiate
                type_id
            }
            WType::Generic(generic) => {
                // get the generic argument from the map
                // so that every occurrence of the same argument has the same type (to be inferred)
                // if not in the map already, create the new type
                let entry = generic_map
                    .entry(generic.location)
                    .or_insert_with(|| self.partial_type_id(WInferenceType::Infer(generic.span)));
                *entry
            }
        })
    }

    fn resolve_method_constraint(
        &mut self,
        fn_index: usize,
        variables: &BTreeMap<WIdent, WTypeId>,
        left_ty: WTypeId,
        method_call: &WMethodCall,
    ) -> Result<bool, Error> {
        // look up the dereferenced receiver type
        let receiver_ty = get_type(variables, &method_call.receiver)?;
        let mut receiver_ty = &self.types[receiver_ty.index()];
        while let WInferenceType::Inferred(WType::Reference(ty, _span)) = receiver_ty {
            receiver_ty = &self.types[ty.index()];
        }

        let WInferenceType::Inferred(receiver_ty) = receiver_ty else {
            // receiver type not determined yet
            return Ok(false);
        };

        // we currently only support methods on path receivers
        let WType::Path(receiver_path) = receiver_ty else {
            return Err(Error::new(
                ErrorType::UnsupportedConstruct(String::from("Non-path method receiver type")),
                method_call.method.span(),
            ));
        };

        // construct the non-generic function path and look it up
        let mut fn_path = receiver_path.clone();
        fn_path.segments.push(WGenericPathSegment {
            ident: method_call.method.clone(),
            generics: None,
        });

        if self
            .definitions
            .function_id_by_path(fn_path.clone().without_generics())
            .is_some()
        {
            // found it, construct the corresponding non-method call
            // the actual receiver will be added as the first argument

            let mut args = vec![method_call.receiver.clone()];
            args.extend(method_call.args.iter().cloned());

            let call = WCall { fn_path, args };

            return self.resolve_normal_call_constraint(fn_index, variables, left_ty, &call);
        };

        // TODO: resolve trait methods
        Err(Error::new(
            ErrorType::UnsupportedConstruct(String::from(
                "Method call without defined inherent function",
            )),
            method_call.method.span(),
        ))
    }

    fn resolve_normal_call_constraint(
        &mut self,
        fn_index: usize,
        variables: &BTreeMap<WIdent, WTypeId>,
        left_ty: WTypeId,
        call: &WCall<WTypeId>,
    ) -> Result<bool, Error> {
        // find the function in function definitions
        let call_path = call.fn_path.clone().without_generics();
        let Some(fn_def) = self.definitions.function_by_path(call_path.clone()) else {
            // not found
            return Err(Error::new(
                ErrorType::UnknownCallFunction(format!("{:?}", call_path)),
                call_path.span(),
            ));
        };

        let signature = fn_def.signature.clone();

        // require: num of arguments == num of params
        let num_arguments = call.args.len();
        let num_params = signature.inputs.len();
        if num_arguments != num_params {
            return Err(Error::new(
                ErrorType::WrongNumberOfArguments {
                    num_arguments,
                    num_params,
                },
                call_path.span(),
            ));
        }

        // create an instantiation map for this call
        let mut inst_map = IndexMap::new();

        // constrain: call type path == instantiate(fn impl type)
        if let Some(impl_self_ty) = fn_def.impl_self_ty {
            let call_ty = {
                let mut path = call.fn_path.clone();
                // generics on the function itself are not supported yet
                if path
                    .segments
                    .last()
                    .is_some_and(|segment| segment.generics.is_some())
                {
                    todo!("Function generics (impl function)");
                };

                path.segments.pop();
                self.partial_type_id(WInferenceType::Inferred(WType::Path(path)))
            };
            let fn_ty = self.instantiate(impl_self_ty, &mut inst_map)?;
            self.add_eq_constraint(fn_index, call_ty, fn_ty);
        } else {
            // generics on the function itself are not supported yet
            if call
                .fn_path
                .segments
                .iter()
                .any(|segment| segment.generics.is_some())
            {
                todo!("Function generics (free function)");
            };
        }

        // constrain: left type == instantiate(output type)
        let inst_output = self.instantiate(signature.output, &mut inst_map)?;
        self.add_eq_constraint(fn_index, left_ty, inst_output);

        // constrain: argument type == instantiate(signature param type)
        for (call_arg, fn_param) in call.args.iter().zip(signature.inputs.iter()) {
            let arg_ty = get_type(variables, call_arg)?;
            let inst_param = self.instantiate(fn_param.ty, &mut inst_map)?;
            self.add_eq_constraint(fn_index, arg_ty, inst_param);
        }

        // done
        Ok(true)
    }

    fn resolve_special_call_constraint(
        &mut self,
        fn_index: usize,
        variables: &BTreeMap<WIdent, WTypeId>,
        left_ty: WTypeId,
        call: &WCall<WTypeId>,
    ) -> Result<Option<bool>, Error> {
        if call.fn_path.leading_colon.is_some() && call.fn_path.segments.len() == 3 {
            let segments = &call.fn_path.segments;

            if segments[0].ident.name() == "machine_check"
                && segments[1].ident.name() == "Ext"
                && segments[2].ident.name() == "ext"
            {
                let mut width = None;
                if let Some(generics) = &segments[1].generics {
                    if generics.len() == 1 {
                        let arg = &generics[0];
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
                let right_ty = get_type(variables, &call.args[0])?;

                // add constraints

                let right_ty = &self.types[right_ty.index()];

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

                            self.add_eq_constraint(fn_index, left_ty, type_id);
                        }
                        return Ok(Some(true));
                    }
                    _ => {
                        // TODO: non-path ext
                    }
                }

                return Ok(Some(false));
            }
        }

        if call.fn_path.leading_colon.is_some() && call.fn_path.segments.len() == 4 {
            let segments = &call.fn_path.segments;
            if segments[0].ident.name() == "std"
                && segments[1].ident.name() == "convert"
                && segments[2].ident.name() == "Into"
                && segments[3].ident.name() == "into"
            {
                // TODO: check whether the Into conversion is permitted

                if let Some(generics) = &segments[2].generics {
                    if generics.len() == 1 {
                        // add constraint for the left type
                        let into_ty = generics[0];
                        self.add_eq_constraint(fn_index, left_ty, into_ty);
                    }
                }

                return Ok(Some(true));
            }

            if segments[0].ident.name() == "std"
                && segments[1].ident.name() == "clone"
                && segments[2].ident.name() == "Clone"
                && segments[3].ident.name() == "clone"
            {
                let span = call.fn_path.span();
                if call.args.len() != 1 {
                    return Err(Error::new(
                        ErrorType::IllegalConstruct(String::from("Expected exactly 1 argument")),
                        span,
                    ));
                }
                // the right type is a reference of left type
                let right_ty = get_type(variables, &call.args[0])?;

                let left_ty_reference = self.known_type_id(WType::Reference(left_ty, span));
                self.add_eq_constraint(fn_index, left_ty_reference, right_ty);

                return Ok(Some(true));
            }
        }

        Ok(None)
    }

    pub(super) fn resolve_index_constraint(
        &mut self,
        fn_index: usize,
        variables: &BTreeMap<WIdent, WTypeId>,
        base: &WPlace,
        index: &WIdent,
    ) -> Result<(), Error> {
        let span = index.span();
        let base_ty = self
            .place_type(variables, base)?
            .and_then(|base_ty| self.autoderef_type(base_ty));
        let Some(base_ty) = base_ty else {
            // base type not inferred yet, re-add the constraint
            self.add_index_constraint(fn_index, base.clone(), index.clone());
            return Ok(());
        };

        let index_type_id = *variables.get(index).expect("Index should be in variables");
        let index_ty = &self.types[index_type_id.index()];

        let path = match index_ty {
            WInferenceType::Inferred(WType::Path(path)) => path,
            WInferenceType::IntLiteral(int_literal) => {
                // make the path u64 for now
                &create_u64(*int_literal)
            }
            WInferenceType::Infer(_) => {
                // was not able to infer yet, re-add the constraint
                self.add_index_constraint(fn_index, base.clone(), index.clone());
                return Ok(());
            }
            _ => return Err(Error::new(ErrorType::InferenceFailure, span)),
        };

        let allowed_index_types = self.definitions.allowed_index_types(base_ty, span)?;
        let nongeneric_path = path.clone().without_generics();
        let Some(allowed_ty) = allowed_index_types
            .into_iter()
            .find(|allowed| nongeneric_path == allowed.clone().without_generics())
        else {
            // path not allowed
            return Err(Error::new(ErrorType::InferenceFailure, span));
        };

        // constraint can be resolved to equality constraint by the allowed type
        let resolved_type_id = self.known_type_id(WType::Path(allowed_ty));
        self.add_eq_constraint(fn_index, index_type_id, resolved_type_id);
        Ok(())
    }

    fn place_type(
        &mut self,
        variables: &BTreeMap<WIdent, WTypeId>,
        place: &WPlace,
    ) -> Result<Option<WTypeId>, Error> {
        let span = place.base.span();
        let mut current_ty = get_type(variables, &place.base)?;
        for projection in &place.projections {
            let ty = &self.types[current_ty.index()];
            let next_ty = match projection {
                WProjection::Deref => {
                    // the type must be a reference
                    if let WInferenceType::Inferred(ty) = ty {
                        if let WType::Reference(type_id, _) = ty {
                            Some(*type_id)
                        } else {
                            return Err(Error::new(ErrorType::ExpectedReferenceType, span));
                        }
                    } else {
                        None
                    }
                }
                WProjection::Field(member) => self.field_type(current_ty, member)?,
                WProjection::Index(index) => self.array_element_type(current_ty, index.span())?,
            };
            let Some(next_ty) = next_ty else {
                // not inferred yet
                return Ok(None);
            };
            current_ty = next_ty;
        }
        Ok(Some(current_ty))
    }

    fn field_type(&self, base_ty: WTypeId, member: &WIdent) -> Result<Option<WTypeId>, Error> {
        let Some(base_ty) = self.autoderef_type(base_ty) else {
            return Ok(None);
        };
        self.definitions.field_type(base_ty, member).map(Some)
    }

    fn array_element_type(
        &mut self,
        base_ty: WTypeId,
        span: WSpan,
    ) -> Result<Option<WTypeId>, Error> {
        let Some(base_ty) = self.autoderef_type(base_ty) else {
            return Ok(None);
        };
        let element_path = self.definitions.array_element_type(base_ty, span)?;
        let element_ty = self.known_type_id(WType::Path(element_path));
        Ok(Some(element_ty))
    }

    fn autoderef_type(&self, base_ty: WTypeId) -> Option<&WType> {
        // strip references
        let mut base_ty = &self.types[base_ty.index()];
        while let WInferenceType::Inferred(WType::Reference(ty, _span)) = base_ty {
            base_ty = &self.types[ty.index()];
        }
        if let WInferenceType::Inferred(base_ty) = base_ty {
            Some(base_ty)
        } else {
            // not inferred yet
            None
        }
    }
}

fn get_type(variables: &BTreeMap<WIdent, WTypeId>, ident: &WIdent) -> Result<WTypeId, Error> {
    match variables.get(ident) {
        Some(ty) => Ok(*ty),
        None => Err(Error::new(
            ErrorType::UndefinedVariable(ident.name().to_string()),
            ident.span(),
        )),
    }
}
