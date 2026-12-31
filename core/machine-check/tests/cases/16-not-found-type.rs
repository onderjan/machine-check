#[machine_check_macros::machine_description]
mod machine {
    struct A {
        a: ::machine_check::UnsupportedType,
        b: NotFoundType,
    }
}

fn main() {}
