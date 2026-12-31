use indexmap::IndexMap;
use union_find::{UnionBySize, UnionFind};

use crate::{
    context::{c3_inference::WConstraint, WInferenceContext, WTypedContext},
    wir::{WGenericPath, WGenericPathSegment, WInferenceType, WType, WTypeId},
    Error, ErrorType, Errors,
};

impl WInferenceContext {
    pub fn infer(mut self) -> Result<WTypedContext, Errors> {
        let mut errors = Vec::new();

        for fn_index in 0..self.definitions.functions().len() {
            match self.infer_fn(fn_index) {
                Ok(()) => {}
                Err(err) => errors.extend(err),
            }
        }

        Errors::iter_to_result(errors)?;

        if log::log_enabled!(log::Level::Trace) {
            let types: IndexMap<_, _> = IndexMap::from_iter(
                (0..self.types.len()).map(|type_id| (type_id, &self.types[type_id])),
            );
            log::trace!("Inferred types: {:#?}", types);
        }

        self.into_total()
    }

    fn infer_fn(&mut self, fn_index: usize) -> Result<(), Errors> {
        let Some(item_fn) = &self.definitions.functions()[fn_index] else {
            return Ok(());
        };
        let span = item_fn.signature.ident.span();

        log::trace!("Inferring on {:#?}", item_fn);

        let variables = item_fn.variables();

        if let Some(body) = &item_fn.body.0 {
            let output_ty = item_fn.signature.output;
            let Some(result_ty) = variables.get(&body.result).copied() else {
                return Err(Errors::single(Error::new(
                    ErrorType::UndefinedVariable(body.result.name().to_string()),
                    body.result.span(),
                )));
            };

            self.add_block_constraints(fn_index, &body.block.clone())?;

            // signature output gives the result type
            self.add_eq_constraint(fn_index, output_ty, result_ty);
        }

        const MAX_ITERATIONS: u32 = 256;

        let mut i = 0;
        loop {
            i += 1;

            if i >= MAX_ITERATIONS {
                panic!("Too many inference iterations");
            }

            self.unify_fn(fn_index)?;

            let noneq_constraints = std::mem::take(&mut self.fn_constraints[fn_index].noneq);

            for constraint in &noneq_constraints {
                match constraint {
                    WConstraint::Assign(assign) => {
                        self.resolve_assignment_constraint(fn_index, &variables, assign)?;
                    }
                    WConstraint::Index { base, index } => {
                        self.resolve_index_constraint(fn_index, &variables, base, index)?;
                    }
                }
            }

            let new_noneq_constraints = &self.fn_constraints[fn_index].noneq;

            if new_noneq_constraints == &noneq_constraints {
                break;
            }
        }

        // fixpoint reached, check that no noneq constraint remains unsolved
        if !self.fn_constraints[fn_index].noneq.is_empty() {
            return Err(Errors::single(Error::new(
                ErrorType::InferenceFailure,
                span,
            )));
        }

        log::trace!("Inference fixpoint reached after {} iterations", i);

        Ok(())
    }

    fn unify_fn(&mut self, fn_index: usize) -> Result<(), Error> {
        let eq_constraints = &mut self.fn_constraints[fn_index].eq;

        while self.types.len() >= eq_constraints.size() {
            eq_constraints.insert(UnionBySize::default());
        }

        let mut united = IndexMap::new();
        let mut eq_pairs = Vec::new();

        loop {
            // join equal types, remember the result at root index
            for i in 0..self.types.len() {
                let current = self.types[i].clone();
                let root = eq_constraints.find(i);

                let next = if let Some(previous) = united.get(&root) {
                    join_types(&current, previous, &mut eq_pairs)?
                } else {
                    current
                };

                united.insert(root, next);
            }

            // write the join result to types
            for i in 0..self.types.len() {
                let root = eq_constraints.find(i);
                let resolved = united
                    .get(&root)
                    .expect("Equality class root should have type");
                self.types[i] = resolved.clone();
            }

            united.clear();

            // convert the new equality pairs to equality constraints
            let mut dirty = false;
            for (lhs, rhs) in eq_pairs.drain(..) {
                if eq_constraints.union(lhs.index(), rhs.index()) {
                    dirty = true;
                }
            }
            if !dirty {
                // no new equality constraints, we are done
                return Ok(());
            }
        }
    }

    fn into_total(self) -> Result<WTypedContext, Errors> {
        let mut types = Vec::new();
        let mut errors = Vec::new();
        for ty in self.types {
            let span = ty.span();

            if let WInferenceType::Inferred(ty) = ty {
                types.push(ty);
            } else {
                errors.push(Error::new(ErrorType::InferenceFailure, span));
            };
        }

        Errors::iter_to_result(errors)?;
        Ok(WTypedContext::new(
            self.definitions,
            types,
            self.boolean_type_id,
            self.panic_type_id,
        ))
    }
}

fn join_types(
    lhs: &WInferenceType,
    rhs: &WInferenceType,
    unify: &mut Vec<(WTypeId, WTypeId)>,
) -> Result<WInferenceType, Error> {
    let span = lhs.span();

    match (lhs, rhs) {
        (WInferenceType::Infer(_), ty) | (ty, WInferenceType::Infer(_)) => Ok(ty.clone()),
        (WInferenceType::Inferred(lhs), WInferenceType::Inferred(rhs)) => {
            let result = match (lhs, rhs) {
                (WType::Path(lhs), WType::Path(rhs)) => {
                    WType::Path(join_type_paths(lhs, rhs, unify)?)
                }
                (WType::Reference(lhs, _), WType::Reference(rhs, _)) => {
                    // the referenced types should be unified
                    unify.push((*lhs, *rhs));
                    WType::Reference(*lhs, span)
                }
                (WType::Number(lhs, span), WType::Number(rhs, _)) => {
                    if lhs != rhs {
                        return Err(Error::new(ErrorType::InferenceFailure, *span));
                    }
                    WType::Number(*lhs, *span)
                }
                (WType::Generic(lhs), WType::Generic(rhs)) if lhs == rhs => {
                    WType::Generic(lhs.clone())
                }
                _ => return Err(Error::new(ErrorType::InferenceFailure, span)),
            };
            Ok(WInferenceType::Inferred(result))
        }
        (WInferenceType::Inferred(ty), WInferenceType::IntLiteral(_))
        | (WInferenceType::IntLiteral(_), WInferenceType::Inferred(ty)) => {
            // the type must be either signed or unsigned int
            let WType::Path(path) = ty else {
                return Err(Error::new(ErrorType::InferenceFailure, span));
            };

            let signed_int = path.matches_absolute(&["core", "primitive", "i64"]);
            let unsigned_int = path.matches_absolute(&["core", "primitive", "u64"]);

            if signed_int || unsigned_int {
                Ok(WInferenceType::Inferred(ty.clone()))
            } else {
                Err(Error::new(ErrorType::InferenceFailure, span))
            }
        }
        (WInferenceType::IntLiteral(_), WInferenceType::IntLiteral(_)) => {
            Ok(WInferenceType::IntLiteral(span))
        }
    }
}

fn join_type_paths(
    lhs: &WGenericPath<WTypeId>,
    rhs: &WGenericPath<WTypeId>,
    unify: &mut Vec<(WTypeId, WTypeId)>,
) -> Result<WGenericPath<WTypeId>, Error> {
    // the paths must be the same, join the generic types

    let span = lhs.clone().without_generics().span();
    if lhs.leading_colon.is_some() != rhs.leading_colon.is_some()
        || lhs.segments.len() != rhs.segments.len()
    {
        return Err(Error::new(ErrorType::InferenceFailure, span));
    }

    let mut segments = Vec::new();

    for (lhs, rhs) in lhs.segments.iter().zip(rhs.segments.iter()) {
        if lhs.ident != rhs.ident {
            return Err(Error::new(ErrorType::InferenceFailure, span));
        }

        let generics = match (&lhs.generics, &rhs.generics) {
            (None, None) => None,
            (Some(generics), None) | (None, Some(generics)) => Some(generics.clone()),
            (Some(lhs), Some(rhs)) => {
                if lhs.len() != rhs.len() {
                    return Err(Error::new(ErrorType::InferenceFailure, span));
                }
                // join types
                for (lhs_ty, rhs_ty) in lhs.iter().copied().zip(rhs.iter().copied()) {
                    unify.push((lhs_ty, rhs_ty));
                }
                Some(lhs.clone())
            }
        };

        segments.push(WGenericPathSegment {
            ident: lhs.ident.clone(),
            generics,
        });
    }

    Ok(WGenericPath {
        leading_colon: lhs.leading_colon,
        segments,
    })
}
