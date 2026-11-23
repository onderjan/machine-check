#![doc = include_str!("../README.md")]

mod abstr;
mod concr;
mod context;
mod process;
mod property;
mod util;
mod wir;

pub use util::machine_error::{Error, ErrorType};

pub type Errors = crate::util::error_list::ErrorList<Error>;

pub use process::*;
pub use property::*;
