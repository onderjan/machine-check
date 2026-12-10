mod call;
mod expr;
mod ident;
mod impl_item;
mod item;
mod path;
mod place;
mod span;
mod stmt;
mod ty;

mod property;
mod signature;
mod stage;

pub use call::*;
pub use expr::*;
pub use ident::*;
pub use impl_item::*;
pub use item::*;
pub use path::*;
pub use place::*;
pub use span::*;
pub use stmt::*;
pub use ty::*;

pub use property::*;
pub use signature::*;
pub use stage::*;

use syn::Type;

pub trait IntoTypedSyn<T, S> {
    fn into_typed_syn(self, type_fn: &impl Fn(T) -> Type) -> S;
}
