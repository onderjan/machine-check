use syn::{parse_quote, Item};

pub fn base_items() -> Vec<Item> {
    let core: Item = parse_quote!(
        pub mod core {
            pub mod primitive {
                #[machine_check_internal]
                pub struct u64 {}
                #[machine_check_internal]
                pub struct i64 {}
                #[machine_check_internal]
                pub struct bool {}
            }
        }
    );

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

            impl<const W: u32> Bitvector<W> {
                #[machine_check_internal]
                pub fn new(value: u64) -> Self {}

                #[machine_check_internal]
                pub fn as_unsigned(self) -> Unsigned<W> {}

                #[machine_check_internal]
                pub fn as_signed(self) -> Signed<W> {}

                #[machine_check_internal]
                pub fn as_u64(self) -> u64 {}

                #[machine_check_internal]
                pub fn as_i64(self) -> i64 {}
            }

            #[machine_check_internal]
            pub struct Unsigned<const W: u32> {}

            impl<const W: u32> Unsigned<W> {
                #[machine_check_internal]
                pub fn new(value: u64) -> Self {}

                #[machine_check_internal]
                pub fn cast_bitvector(self) -> Bitvector<W> {}

                #[machine_check_internal]
                pub fn cast_signed(self) -> Signed<W> {}

                #[machine_check_internal]
                pub fn as_u64(self) -> u64 {}
            }

            #[machine_check_internal]
            pub struct Signed<const W: u32> {}

            impl<const W: u32> Signed<W> {
                #[machine_check_internal]
                pub fn new(value: i64) -> Self {}

                #[machine_check_internal]
                pub fn cast_bitvector(self) -> Bitvector<W> {}

                #[machine_check_internal]
                pub fn cast_unsigned(self) -> Unsigned<W> {}

                #[machine_check_internal]
                pub fn as_i64(self) -> i64 {}
            }

            #[machine_check_internal]
            pub struct BitvectorArray<const I: u32, const W: u32> {}

            impl<const I: u32, const W: u32> BitvectorArray<I, W> {
                #[machine_check_internal]
                pub fn new_filled(element: Bitvector<W>) -> Self {
                    Self {}
                }
            }
        }
    );

    vec![core, std, machine_check]
}
