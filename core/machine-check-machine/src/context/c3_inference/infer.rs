use std::collections::{BTreeMap, BTreeSet};

use indexmap::IndexMap;
use union_find::{UnionBySize, UnionFind};

use crate::{
    context::{c3_inference::WConstraint, WInferenceContext, WTypedContext},
    wir::{WInferenceType, WType, WTypePath, WTypePathSegment},
    Error, ErrorType,
};

impl WInferenceContext {
    pub fn infer(mut self) -> Result<WTypedContext, Error> {
        for fn_index in 0..self.definitions.functions().len() {
            self.infer_fn(fn_index)?;
        }

        self.into_total()
    }

    fn infer_fn(&mut self, fn_index: usize) -> Result<(), Error> {
        let Some(item_fn) = &self.definitions.functions()[fn_index] else {
            return Ok(());
        };

        let mut types = BTreeMap::new();

        for arg in &item_fn.signature.inputs {
            types.insert(arg.ident.clone(), arg.ty);
        }
        if let Some(body) = &item_fn.body {
            types.extend(
                body.locals
                    .iter()
                    .map(|local| (local.ident.clone(), local.ty)),
            );
            self.resolve_block_constraints(fn_index, &types, &body.block.clone())?;
        }

        const MAX_ITERATIONS: u32 = 256;

        let mut i = 0;
        loop {
            i += 1;

            if i >= MAX_ITERATIONS {
                panic!("Too many inference iterations");
            }

            eprintln!("Inference iteration #{i}");

            self.unify_fn(fn_index)?;

            let noneq_constraints = std::mem::take(&mut self.fn_constraints[fn_index].noneq);

            eprintln!(
                "Unified, resolving non-equality constraints: {:?}",
                noneq_constraints
            );

            for constraint in &noneq_constraints {
                match constraint {
                    WConstraint::Assign(assign) => {
                        self.resolve_assignment_constraint(fn_index, &types, assign)?;
                    }
                }
            }

            let new_noneq_constraints = &self.fn_constraints[fn_index].noneq;

            eprintln!(
                "Resolved non-equality constraints: {:?}",
                new_noneq_constraints
            );

            if new_noneq_constraints == &noneq_constraints {
                eprintln!("Inference fixpoint reached");
                return Ok(());
            }
        }
    }

    fn unify_fn(&mut self, fn_index: usize) -> Result<(), Error> {
        let constraints = &mut self.fn_constraints[fn_index].eq;
        eprintln!("Unifying {:?}", constraints);

        while self.types.len() >= constraints.size() {
            constraints.insert(UnionBySize::default());
        }

        let mut united = IndexMap::new();

        for i in 0..self.types.len() {
            let current = self.types[i].clone();
            let root = constraints.find(i);

            let next = if let Some(previous) = united.get(&root) {
                join_type(&current, previous)?
            } else {
                current
            };

            united.insert(root, next);
        }

        let mut eq_classes = BTreeMap::<usize, BTreeSet<usize>>::new();

        for i in 0..self.types.len() {
            let root = constraints.find(i);
            let resolved = united
                .get(&root)
                .expect("Equality class root should have type");
            self.types[i] = resolved.clone();
            eq_classes.entry(root).or_default().insert(i);
        }

        for i in 0..self.types.len() {
            let root = constraints.find(i);

            eprintln!(
                "Type @{}: {:?} (root {}, equality class {:?})",
                i,
                &self.types[i],
                root,
                eq_classes.entry(root).or_default()
            );
        }

        Ok(())
    }

    fn into_total(self) -> Result<WTypedContext, Error> {
        let mut types = Vec::new();
        let WInferenceType::Inferred(stand_in) = self.types[self.boolean_type_id.index()].clone()
        else {
            panic!("Stand-in type should be inferred");
        };
        for ty in self.types {
            let span = ty.span();

            let ty = match ty {
                WInferenceType::Inferred(ty) => ty,
                WInferenceType::Infer(_span) => {
                    eprintln!("Inference failed on {:#?}", self.definitions);
                    return Err(Error::new(ErrorType::InferenceFailure, span));
                }
                WInferenceType::Generic(_) | WInferenceType::ConstU32(_) => {
                    // TODO: eliminate generic type
                    stand_in.clone()
                }
            };
            types.push(ty);
        }

        Ok(WTypedContext::new(
            self.definitions,
            types,
            self.boolean_type_id,
            self.panic_type_id,
        ))
    }
}

fn join_type(lhs: &WInferenceType, rhs: &WInferenceType) -> Result<WInferenceType, Error> {
    let span = lhs.span();
    match (lhs, rhs) {
        (WInferenceType::ConstU32(span), _) | (_, WInferenceType::ConstU32(span)) => {
            Ok(WInferenceType::ConstU32(*span))
        }
        (WInferenceType::Generic(span), _) | (_, WInferenceType::Generic(span)) => {
            Ok(WInferenceType::Generic(*span))
        }
        (WInferenceType::Infer(_), ty) | (ty, WInferenceType::Infer(_)) => Ok(ty.clone()),
        (WInferenceType::Inferred(lhs), WInferenceType::Inferred(rhs)) => {
            let result = match (lhs, rhs) {
                (WType::Path(lhs), WType::Path(rhs)) => {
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
                            (Some(generics), None) | (None, Some(generics)) => {
                                Some(generics.clone())
                            }
                            (Some(lhs), Some(rhs)) => {
                                if lhs.len() != rhs.len() {
                                    return Err(Error::new(ErrorType::InferenceFailure, span));
                                }
                                // do not go into the types
                                Some(lhs.clone())
                            }
                        };

                        segments.push(WTypePathSegment {
                            ident: lhs.ident.clone(),
                            generics,
                        });
                    }

                    WType::Path(WTypePath {
                        leading_colon: lhs.leading_colon,
                        segments,
                    })
                }
                (WType::Reference(lhs, _), WType::Reference(_rhs, _)) => {
                    /*let lhs = self.types[lhs.index()].clone();
                    let rhs = self.types[rhs.index()].clone();
                    let joined = self.join_type(&lhs, &rhs);*/
                    WType::Reference(*lhs, span)
                }
                (WType::Number(lhs, span), WType::Number(rhs, _)) => {
                    if lhs != rhs {
                        return Err(Error::new(ErrorType::InferenceFailure, *span));
                    }
                    WType::Number(*lhs, *span)
                }
                _ => return Err(Error::new(ErrorType::InferenceFailure, span)),
            };
            Ok(WInferenceType::Inferred(result))
        }
    }
}
