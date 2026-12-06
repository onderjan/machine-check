use std::{
    fmt::Debug,
    ops::{Add, BitAnd, BitOr, BitXor, Div, Mul, Not, Rem, Shl, Shr, Sub},
};

use mck::{
    concr::{self, IntoMck},
    misc::{CBound, PANIC_MSG_DIV_BY_ZERO, PANIC_MSG_REM_BY_ZERO},
};

use super::{Bitvector, Unsigned};
use crate::traits::Ext;

/// Signed bitvector.
///
/// The width (number of bits) is specified in the generic parameter W.
/// Signed bitvectors support bitwise operations and wrapping-arithmetic operations.
/// Arithmetic bit extension is also possible (the sign bit is copied into any bits above it).
/// Signed bitvectors can be converted into [`Unsigned`] or [`Bitvector`].
///
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub struct Signed<const W: u32>(pub(super) concr::SignedBitvector<CBound<W>>);

impl<const W: u32> Signed<W> {
    pub fn new(value: i64) -> Self {
        Self(concr::SignedBitvector::new(value, CBound))
    }

    /// Removes the signedness information.
    pub fn cast_bitvector(self) -> Bitvector<W> {
        Bitvector(self.0.cast_bitvector())
    }

    /// Reinterprets as an unsigned bitvector.
    pub fn cast_unsigned(self) -> Unsigned<W> {
        Unsigned(self.0.cast_bitvector().as_unsigned())
    }

    /// Converts to [`i64`], sign-extending to 64 bits.
    pub fn as_i64(self) -> i64 {
        self.0.to_i64()
    }
}

// --- BITWISE OPERATIONS ---

impl<const W: u32> Not for Signed<W> {
    type Output = Self;

    /// Performs bitwise NOT.
    fn not(self) -> Self::Output {
        Self(!self.0)
    }
}

impl<const W: u32> BitAnd<Signed<W>> for Signed<W> {
    type Output = Self;

    /// Performs bitwise AND.
    fn bitand(self, rhs: Signed<W>) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}
impl<const W: u32> BitOr<Signed<W>> for Signed<W> {
    type Output = Self;

    /// Performs bitwise OR.
    fn bitor(self, rhs: Signed<W>) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}
impl<const W: u32> BitXor<Signed<W>> for Signed<W> {
    type Output = Self;

    /// Performs bitwise XOR.
    fn bitxor(self, rhs: Signed<W>) -> Self::Output {
        Self(self.0 ^ rhs.0)
    }
}

// --- ARITHMETIC OPERATIONS ---

impl<const W: u32> Add<Signed<W>> for Signed<W> {
    type Output = Self;

    /// Performs wrapping addition.
    fn add(self, rhs: Signed<W>) -> Self::Output {
        Self(self.0.add(rhs.0))
    }
}

impl<const W: u32> Sub<Signed<W>> for Signed<W> {
    type Output = Self;

    /// Performs wrapping subtraction.
    fn sub(self, rhs: Signed<W>) -> Self::Output {
        Self(self.0.sub(rhs.0))
    }
}

impl<const W: u32> Mul<Signed<W>> for Signed<W> {
    type Output = Self;

    /// Performs wrapping multiplication.
    fn mul(self, rhs: Signed<W>) -> Self::Output {
        Self(self.0.mul(rhs.0))
    }
}

impl<const W: u32> Div<Signed<W>> for Signed<W> {
    type Output = Self;

    /// Performs wrapping signed division.
    ///
    /// This behaves as Rust `wrapping_div`, where the result of `MIN / -1`,
    /// which would be unrepresentable `-MIN`, is wrapped to `MIN`.
    ///
    /// # Panics
    ///
    /// Panics if `rhs` is zero.
    fn div(self, rhs: Signed<W>) -> Self::Output {
        let panic_result = self.0.div(rhs.0);
        if panic_result.panic.is_nonzero() {
            panic!("{}", PANIC_MSG_DIV_BY_ZERO)
        }
        Self(panic_result.result)
    }
}

impl<const W: u32> Rem<Signed<W>> for Signed<W> {
    type Output = Self;

    /// Performs wrapping signed division.
    ///
    /// This behaves as Rust `wrapping_rem`, where the result of `MIN % -1`,
    /// is defined as 0.
    ///
    /// # Panics
    ///
    /// Panics if `rhs` is zero.
    fn rem(self, rhs: Signed<W>) -> Self::Output {
        let panic_result = self.0.rem(rhs.0);
        if panic_result.panic.is_nonzero() {
            panic!("{}", PANIC_MSG_REM_BY_ZERO)
        }
        Self(panic_result.result)
    }
}

impl<const W: u32> Shl<Signed<W>> for Signed<W> {
    type Output = Self;

    /// Performs a left shift.
    ///
    /// Unlike a right shift, where the behaviour is dependent on signedness,
    /// the left shift has the same behaviour: shifted-out bits on the left
    /// are discarded and zeros are shifted in on the right.
    ///
    /// The right-hand side operand is interpreted as unsigned and if it
    /// is equal or greater to the bit-width, the result is all-zeros,
    /// as in Rust `unbounded_shl`. It is planned to restrict the bit-width
    /// in the future so that this edge case can never occur.
    ///
    /// Note that this means that shifting left with a negative right operand
    /// produces an all-zeros value.
    fn shl(self, rhs: Signed<W>) -> Self::Output {
        Self(self.0.shl(rhs.0))
    }
}

impl<const W: u32> Shr<Signed<W>> for Signed<W> {
    type Output = Self;

    /// Performs an arithmetic right shift.
    ///
    /// The right-hand side operand is interpreted as unsigned and if it
    /// is equal or greater to the bit-width, the result is all-zeros or
    /// all-ones depending on the original sign bit, as in Rust `unbounded_shr`
    /// on signed primitives.
    /// It is planned to restrict the bit-width in the future so that this edge
    /// case can never occur.
    ///
    /// Note that this means that shifting right with a negative right operand
    /// produces an all-zeros or all-ones value, depending on the original sign bit.
    fn shr(self, rhs: Signed<W>) -> Self::Output {
        Self(self.0.shr(rhs.0))
    }
}

// --- EXTENSION ---
impl<const W: u32, const X: u32> Ext<X> for Signed<W> {
    type Output = Signed<X>;

    /// Extends or narrows the bit-vector.
    ///
    /// If an extension is performed, the upper bits
    /// are the copy of the original sign bit.
    fn ext(self) -> Self::Output {
        Signed(self.0.ext(CBound::<X>))
    }
}

// --- ORDERING ---

impl<const W: u32> PartialOrd for Signed<W> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<const W: u32> Ord for Signed<W> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }
}

// --- CONVERSION ---
impl<const W: u32> From<Unsigned<W>> for Signed<W> {
    /// Converts the signedness information from `Unsigned` to `Signed`.
    fn from(value: Unsigned<W>) -> Self {
        Self(value.0.cast_bitvector().as_signed())
    }
}

impl<const W: u32> From<Bitvector<W>> for Signed<W> {
    /// Adds signedness information to `Bitvector`.
    fn from(value: Bitvector<W>) -> Self {
        Self(value.0.as_signed())
    }
}

// --- MISC ---

impl<const W: u32> Debug for Signed<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.0, f)
    }
}

// --- INTERNAL IMPLEMENTATIONS ---

#[doc(hidden)]
impl<const W: u32> IntoMck for Signed<W> {
    type Type = mck::concr::Bitvector<W>;

    fn into_mck(self) -> Self::Type {
        self.0.cast_bitvector()
    }
}
