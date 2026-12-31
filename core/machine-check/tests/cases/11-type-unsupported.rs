#[machine_check_macros::machine_description]
mod machine {
    struct A {
        b: [ArrayElementType; 1],
        c: &mut u32,
    }

    impl A {
        fn b() -> [ArrayElementType; 2] {}
        fn c() -> &mut u32 {}

        fn d(&mut self) -> u32 {}

        fn f(a: [ArrayElementType; 1]) -> u32 {}
        fn g(a: &mut u32) -> u32 {}
    }
}

fn main() {}
