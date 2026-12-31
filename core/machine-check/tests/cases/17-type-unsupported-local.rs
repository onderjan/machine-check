#[machine_check_macros::machine_description]
mod machine {
    struct A {}

    impl A {
        fn h() -> u32 {
            let b: [ArrayElementType; 1];
            let c: &mut u32;
            let d: <A as B>::Q;
            0
        }
    }
}

fn main() {}
