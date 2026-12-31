#[machine_check_macros::machine_description]
mod machine {
    struct A {}

    impl A {
        fn a() -> u32 {
            undefined_result
        }
    }
}

fn main() {}
