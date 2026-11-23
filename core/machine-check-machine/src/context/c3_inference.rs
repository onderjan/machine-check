use std::fmt::Debug;

use union_find::{QuickUnionUf, UnionBySize, UnionFind};

use crate::wir::{
    WDefinitions, WIdent, WInferenceType, WSpan, WStmtAssign, WType, WTypeId, WTypePath,
    WTypePathSegment, YTac,
};

mod constraints;
mod infer;

#[derive(Debug, PartialEq, Eq, Clone)]
enum WConstraint {
    Assign(WStmtAssign<YTac>),
}

#[derive(Debug, Clone)]
pub struct WFunctionConstraints {
    eq: QuickUnionUf<UnionBySize>,
    noneq: Vec<WConstraint>,
}

#[derive(Debug)]
pub struct WInferenceContext {
    definitions: WDefinitions<YTac>,
    types: Vec<WInferenceType>,
    fn_constraints: Vec<WFunctionConstraints>,

    boolean_type_id: WTypeId,
    panic_type_id: WTypeId,
}

impl WInferenceContext {
    pub fn new(
        definitions: WDefinitions<YTac>,
        types: Vec<WInferenceType>,
        boolean_type_id: WTypeId,
        panic_type_id: WTypeId,
    ) -> Self {
        let fn_constraints = vec![
            WFunctionConstraints {
                eq: QuickUnionUf::new(0),
                noneq: Vec::new()
            };
            definitions.functions().len()
        ];
        Self {
            definitions,
            types,
            fn_constraints,
            boolean_type_id,
            panic_type_id,
        }
    }

    fn known_type_id(&mut self, ty: WType) -> WTypeId {
        self.partial_type_id(WInferenceType::Inferred(ty))
    }

    fn partial_type_id(&mut self, ty: WInferenceType) -> WTypeId {
        let id = WTypeId::from_index(self.types.len());
        self.types.push(ty);
        id
    }

    fn add_eq_constraint(&mut self, fn_index: usize, a: WTypeId, b: WTypeId) {
        let constraints = &mut self.fn_constraints[fn_index];
        let max = a.index().max(b.index());
        while max >= constraints.eq.size() {
            constraints.eq.insert(UnionBySize::default());
        }

        constraints.eq.union(a.index(), b.index());
    }

    fn add_assignment_constraint(&mut self, fn_index: usize, stmt: &WStmtAssign<YTac>) {
        let constraints = &mut self.fn_constraints[fn_index];
        constraints.noneq.push(WConstraint::Assign(stmt.clone()));
    }

    fn new_bitvector(&mut self, width: Option<u32>) -> WTypeId {
        self.new_bitvector_like("Bitvector", width)
    }

    fn new_unsigned(&mut self, width: Option<u32>) -> WTypeId {
        self.new_bitvector_like("Unsigned", width)
    }

    fn new_signed(&mut self, width: Option<u32>) -> WTypeId {
        self.new_bitvector_like("Signed", width)
    }

    fn new_bitvector_like(&mut self, name: &str, width: Option<u32>) -> WTypeId {
        //let arg = WPartialPathArgument::Uint(width, WSpan::call_site());
        let generics = if let Some(width) = width {
            vec![self.known_type_id(WType::Number(width, WSpan::call_site()))]
        } else {
            vec![]
        };
        let ty = WType::Path(WTypePath {
            leading_colon: Some(WSpan::call_site()),
            segments: vec![
                WTypePathSegment {
                    ident: WIdent::new(String::from("machine_check"), WSpan::call_site()),
                    generics: None,
                },
                WTypePathSegment {
                    ident: WIdent::new(String::from(name), WSpan::call_site()),
                    generics: Some(generics),
                },
            ],
        });

        self.known_type_id(ty)
    }

    fn new_bool(&mut self) -> WTypeId {
        let ty = WType::Path(WTypePath {
            leading_colon: None,
            segments: vec![WTypePathSegment {
                ident: WIdent::new(String::from("bool"), WSpan::call_site()),
                generics: None,
            }],
        });
        self.known_type_id(ty)
    }
}
