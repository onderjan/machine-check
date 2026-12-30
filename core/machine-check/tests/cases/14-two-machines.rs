#[machine_check_macros::machine_description]
mod machine {
    use ::std::{
        clone::Clone,
        cmp::{Eq, PartialEq},
        fmt::Debug,
        hash::Hash,
    };

    #[derive(Clone, PartialEq, Eq, Hash, Debug)]
    pub struct A {}

    impl A {
        pub fn new() -> A {
            A {}
        }
    }

    impl ::machine_check::Machine for A {
        type Input = A;
        type State = A;
        type Param = A;

        #[allow(unused_variables)]
        fn init(&self, _input: &A, _param: &A) -> A {
            A {}
        }

        fn next(&self, _state: &A, _input: &A, _param: &A) -> A {
            A::new()
        }
    }

    #[derive(Clone, PartialEq, Eq, Hash, Debug)]
    pub struct B {}

    impl B {
        pub fn new() -> B {
            B {}
        }
    }

    impl ::machine_check::Machine for B {
        type Input = B;
        type State = B;
        type Param = B;

        #[allow(unused_variables)]
        fn init(&self, _input: &B, _param: &B) -> B {
            B {}
        }

        fn next(&self, _state: &B, _input: &B, _param: &B) -> B {
            B::new()
        }
    }
}

// It should be possible to run machine-check with either system.

#[allow(dead_code)]
fn run_a() {
    machine_check::run(machine::A::new());
}

#[allow(dead_code)]
fn run_b() {
    machine_check::run(machine::B::new());
}

fn main() {}
