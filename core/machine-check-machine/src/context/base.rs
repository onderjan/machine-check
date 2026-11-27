use syn::{parse_quote, punctuated::Punctuated, Item, Token};

use crate::wir::{WPath, WSpan};

pub fn base_path() -> WPath {
    WPath {
        leading_colon: Some(WSpan::call_site()),
        segments: Vec::new(),
    }
}

pub fn base_items() -> Vec<Item> {
    // TODO: Clone: Sized
    let std: Punctuated<Item, Token![;]> = parse_quote!(
        pub mod std {
            pub mod clone {
                pub trait Clone {
                    fn clone(&self) -> Self;
                }
            }
        }
    );

    let items = std.into_iter().collect();
    eprintln!("Items: {:?}", items);
    items
}
