#[machine_check_macros::machine_description]
mod machine {
    struct A {}

    impl A {
        fn without_return_statement() -> u32 {}
    }
}

fn main() {}
