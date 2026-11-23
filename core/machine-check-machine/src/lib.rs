#![doc = include_str!("../README.md")]

mod abstr;
mod concr;
mod context;
mod process;
mod property;
mod util;
mod wir;

pub use util::{Error, ErrorType};
pub type Errors = util::ErrorList<Error>;

pub use process::*;
pub use property::*;
