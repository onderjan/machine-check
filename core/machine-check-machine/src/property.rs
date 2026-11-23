use indexmap::IndexMap;
use machine_check_common::iir::description::IMachine;
use machine_check_common::iir::property::IProperty;
use machine_check_common::iir::ty::IElementaryType;
use machine_check_common::PropertyMacros;
use syn::{parse_quote, Expr};

use crate::context::{create_property, WOuterContext};
use crate::wir::{WIdent, WSpan};
use crate::{Error, ErrorType, Errors};

pub fn inherent_property() -> IProperty {
    let mut ctx = WOuterContext::new();

    let property_macros = PropertyMacros::empty();

    let mut global_basic_types = IndexMap::new();

    let panic_type_id = ctx.new_bitvector(Some(32));

    global_basic_types.insert(
        WIdent::new(String::from("__panic"), WSpan::call_site()),
        panic_type_id,
    );

    let expr = parse_quote!(AG![__panic == ::machine_check::Bitvector::<32>::new(0)]);

    let property = create_property(ctx, expr, &global_basic_types, &property_macros)
        .expect("Inherent property should be created");
    property
        .into_iir()
        .expect("Inherent property should not produce an error")
}

pub fn process_property<D>(
    machine: &IMachine,
    property: &str,
    property_macros: &PropertyMacros<D>,
) -> Result<IProperty, Errors> {
    let expr: Expr = syn::parse_str(property).map_err(|err| {
        Errors::single(Error::new(
            ErrorType::ExpressionParseError(err.to_string()),
            WSpan::from_span(err.span()),
        ))
    })?;

    let global_ident_types = machine.state().fields.clone();

    let mut global_basic_types = IndexMap::new();

    let mut ctx = WOuterContext::new();

    // TODO: add global basic types
    for (global_ident, elementary_type) in &global_ident_types {
        let ty = match elementary_type {
            IElementaryType::Bitvector(width) => ctx.new_bitvector(Some(*width)),
            IElementaryType::Array(_type_array) => todo!("Array"),
            IElementaryType::Boolean => ctx.new_bool(),
            IElementaryType::Struct(_struct_id) => {
                todo!("Support nested structs")
            }
        };
        global_basic_types.insert(
            WIdent::new(global_ident.name().to_string(), WSpan::call_site()),
            ty,
        );
    }

    // TODO: do something with the panic messages
    let property = create_property(ctx, expr, &global_basic_types, property_macros)?;
    let property = property.into_iir();

    Ok(property?)
}
