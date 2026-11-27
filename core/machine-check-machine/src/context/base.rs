use syn::{parse_quote, Item};

use crate::wir::{WPath, WSpan};

pub fn base_path() -> WPath {
    WPath {
        leading_colon: Some(WSpan::call_site()),
        segments: Vec::new(),
    }
}

pub fn base_items() -> Vec<Item> {
    // TODO: Clone: Sized
    let std: Item = parse_quote!(
        pub mod std {
            pub mod clone {
                pub trait Clone {
                    fn clone(&self) -> Self;
                }
            }
        }
    );

    let machine_check: Item = parse_quote!(
        pub mod machine_check {
            #[machine_check_internal]
            pub struct Bitvector<const W: u32> {}

            #[machine_check_internal]
            pub struct Unsigned<const W: u32> {}

            #[machine_check_internal]
            pub struct Signed<const W: u32> {}

            #[machine_check_internal]
            pub struct BitvectorArray<const I: u32, const W: u32> {}
        }
    );

    vec![std, machine_check]
}
