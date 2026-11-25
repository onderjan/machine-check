mod base;
mod c1_name;
mod c2_outer;
mod c3_inference;
mod c4_typed;
mod c5_low;

pub use c1_name::WNameContext;
pub use c2_outer::WOuterContext;
pub use c3_inference::WInferenceContext;
pub use c4_typed::WTypedContext;
pub use c5_low::WLowContext;

use c5_low::WLoweredType;

use indexmap::IndexMap;
use syn::Item;

use machine_check_common::PropertyMacros;

use crate::{
    context::{
        base::{base_items, base_path},
        c1_name::expand_property,
    },
    wir::{WIdent, WProperty, WTypeId},
    Errors,
};

pub fn context_from_syn(items: Vec<Item>) -> Result<WLowContext, Errors> {
    let ctx = WNameContext::new(items);
    let ctx = ctx.resolve()?;
    let ctx = ctx.build(&IndexMap::new())?;
    let ctx = ctx.infer()?;
    ctx.lower()
}

pub fn create_property<D>(
    mut ctx: WOuterContext,
    expr: syn::Expr,
    globals: &IndexMap<WIdent, WTypeId>,
    property_macros: &PropertyMacros<D>,
) -> Result<WProperty, crate::Errors> {
    ctx.add_syn_items(base_path(), base_items())?;
    let property = expand_property(expr, property_macros)?;
    ctx.property_from_expr(globals, property)
}
