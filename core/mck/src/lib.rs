#![doc = include_str!("../README.md")]

mod array;
mod bitvector;
mod boolean;
mod traits;
mod value;

pub mod panic;

pub use value::{KnownParamValuation, ParamValuation, ThreeValued};

#[doc(hidden)]
pub mod concr {
    pub use super::array::concr::*;
    pub use super::bitvector::concr::*;
    pub use super::boolean::concr::*;
    pub use super::panic::concr::*;
    pub use super::traits::concr::*;

    pub type Bitvector<const W: u32> = super::bitvector::concr::CConcreteBitvector<W>;
}

#[doc(hidden)]
pub mod abstr {
    pub use super::array::abstr::*;
    pub use super::bitvector::abstr::*;
    pub use super::boolean::abstr::*;
    pub use super::panic::abstr::*;
    pub use super::traits::abstr::*;
    pub use super::value::abstr::*;
}

#[doc(hidden)]
pub mod refin {
    pub use super::array::refin::*;
    pub use super::bitvector::refin::*;
    pub use super::boolean::refin::*;
    pub use super::value::refin::*;
}

#[doc(hidden)]
pub mod forward {

    pub use super::traits::forward::*;

    pub type Bitvector<const W: u32> = super::abstr::CBitvector<W>;
    pub type Array<const I: u32, const E: u32> = super::abstr::CArray<I, E>;
    pub type Boolean = super::abstr::Boolean;

    pub use super::panic::abstr::*;
    pub use super::traits::abstr::*;
}

#[doc(hidden)]
pub mod backward {
    pub use super::array::refin::*;
    pub use super::bitvector::refin::*;
    pub use super::boolean::refin::*;
    pub use super::traits::backward::*;
}

#[doc(hidden)]
pub mod misc {
    pub use super::array::light::*;
    pub use super::bitvector::{BitvectorBound, CBound, RBound};
    pub use super::panic::message::*;
    pub use super::traits::misc::*;
    pub use super::value::Interpretation;
}
