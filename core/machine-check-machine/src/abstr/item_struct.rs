use machine_check_common::iir::ty::ITypeId;
use syn::{punctuated::Punctuated, Generics, Ident, ImplItem, ItemImpl, Path, Stmt, Token};
use syn_path::path;

use crate::{
    abstr::item_struct::phi::phi_impl,
    context::WLowContext,
    util::{
        create_arg, create_expr_call, create_expr_field_named, create_expr_ident,
        create_expr_logical_and, create_expr_path, create_impl_item_fn, create_item_impl,
        create_path_from_ident, create_path_segment, create_path_with_last_generic_type,
        create_self, create_self_arg, create_type_path, ArgType,
    },
    wir::{WIdent, WItemStruct},
};

use self::from_concrete::from_concrete_fn;
use self::runtime::{from_runtime_fn, to_runtime_fn};

mod from_concrete;
mod phi;
mod runtime;

pub fn process_item_struct(
    mut item_struct: WItemStruct<ITypeId>,
    ctx: &WLowContext,
) -> (WItemStruct<ITypeId>, Vec<ItemImpl>) {
    let mut has_derived_eq = false;
    let mut has_derived_partial_eq = false;
    // look for derives of PartialEq and Eq
    // only if they were derived, we can derive corresponding abstract traits
    let mut passthrough_derives = Vec::new();
    for derive in item_struct.derives.drain(..) {
        let passthrough_names_list = [
            ["std", "clone", "Clone"],
            ["std", "hash", "Hash"],
            ["std", "fmt", "Debug"],
        ];

        if derive.starts_with_absolute(&["std", "cmp", "PartialEq"]) {
            has_derived_partial_eq = true;
        } else if derive.starts_with_absolute(&["std", "cmp", "Eq"]) {
            has_derived_eq = true;
        } else {
            let mut passthrough = false;
            for passthrough_names in &passthrough_names_list {
                if derive.starts_with_absolute(passthrough_names) {
                    passthrough = true;
                    break;
                }
            }
            if passthrough {
                passthrough_derives.push(derive);
            }
        }
    }
    item_struct.derives = passthrough_derives;

    let abstr_impl = create_abstr(&item_struct, ctx);

    if has_derived_partial_eq && has_derived_eq {
        // add phi and meta-eq implementations
        let phi_impl = phi_impl(&item_struct, ctx);
        let meta_eq_impl = meta_eq_impl(&item_struct);

        (item_struct, vec![abstr_impl, meta_eq_impl, phi_impl])
    } else {
        (item_struct, vec![abstr_impl])
    }
}

fn create_abstr(item_struct: &WItemStruct<ITypeId>, ctx: &WLowContext) -> ItemImpl {
    let span = item_struct.ident.span();

    let mut concr_segments = Punctuated::new();
    concr_segments.push(create_path_segment(
        WIdent::new(String::from("super"), span).to_syn(),
    ));
    concr_segments.push(create_path_segment(item_struct.ident.to_syn()));
    let concr_path = Path {
        leading_colon: None,
        segments: concr_segments,
    };
    let concr_ty = create_type_path(concr_path);
    let abstr_path =
        create_path_with_last_generic_type(path!(::mck::abstr::Abstr), concr_ty.clone());

    let from_concrete_fn = ImplItem::Fn(from_concrete_fn(item_struct, concr_ty, ctx));
    let from_runtime_fn = ImplItem::Fn(from_runtime_fn(item_struct, ctx));
    let to_runtime_fn = ImplItem::Fn(to_runtime_fn(item_struct));

    ItemImpl {
        attrs: vec![],
        defaultness: None,
        unsafety: None,
        impl_token: Token![impl](span.first()),
        generics: Generics::default(),
        trait_: Some((None, abstr_path, Token![for](span.first()))),
        self_ty: Box::new(create_type_path(create_path_from_ident(
            item_struct.ident.to_syn(),
        ))),
        brace_token: Default::default(),
        items: vec![from_concrete_fn, from_runtime_fn, to_runtime_fn],
    }
}

pub fn meta_eq_impl(item_struct: &WItemStruct<ITypeId>) -> ItemImpl {
    let span = item_struct.ident.span();

    // two underscores to avoid unused variable warning if there are no fields
    let other_ident = Ident::new("__other", span.first());

    let mut result_expr = None;

    for (field_name, _field) in item_struct.fields.iter() {
        let left = create_expr_field_named(create_self(), field_name.clone().into());
        let right = create_expr_field_named(
            create_expr_ident(other_ident.clone()),
            field_name.clone().into(),
        );
        let eq_expr = create_expr_call(
            create_expr_path(path!(::mck::misc::MetaEq::meta_eq)),
            vec![(ArgType::Reference, left), (ArgType::Reference, right)],
        );

        if let Some(previous_expr) = result_expr.take() {
            // short-circuiting and for simplicity
            result_expr = Some(create_expr_logical_and(previous_expr, eq_expr));
        } else {
            result_expr = Some(eq_expr);
        }
    }

    let eq_fn = create_impl_item_fn(
        Ident::new("meta_eq", span.first()),
        vec![
            create_self_arg(ArgType::Reference),
            create_arg(ArgType::Reference, other_ident, None),
        ],
        Some(create_type_path(path!(bool))),
        vec![Stmt::Expr(
            result_expr.unwrap_or_else(|| create_expr_path(path!(true))),
            None,
        )],
    );

    create_item_impl(
        Some(path!(::mck::misc::MetaEq)),
        create_path_from_ident(item_struct.ident.clone().into()),
        vec![ImplItem::Fn(eq_fn)],
    )
}
