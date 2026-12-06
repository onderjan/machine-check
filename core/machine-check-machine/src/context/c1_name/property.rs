use indexmap::IndexMap;
use machine_check_common::PropertyMacros;
use proc_macro2::Span;
use quote::ToTokens;
use syn::{
    punctuated::Punctuated,
    spanned::Spanned,
    visit_mut::VisitMut,
    Expr::{self},
    ExprPath, Ident, Path, PathArguments, PathSegment, Token,
};

use crate::{
    context::c1_name::{macros::expand_property_macros, WNameContext},
    util::path_matches_global_names,
    wir::{WExprProperty, WExprSubproperty, WExprSubpropertyFunc},
    Errors,
};

pub fn expand_property<D>(
    expr: syn::Expr,
    property_macros: &PropertyMacros<D>,
) -> Result<WExprProperty, Errors> {
    let span = expr.span();

    // use the property use map
    let use_map = property_use_map(span);

    // expand macros
    let display = expr.to_token_stream().to_string();
    let mut property = WExprProperty {
        subproperties: vec![WExprSubproperty::Expr(WExprSubpropertyFunc {
            parent: None,
            expr,
            dependencies: Vec::new(),
            display: Some(display),
        })],
    };

    loop {
        let mut expanded_some_macro = false;

        resolve_property_use(&mut property, &use_map)?;
        expanded_some_macro |= expand_property_macros(&mut property, property_macros)?;
        resolve_property_use(&mut property, &use_map)?;
        for subproperty in &mut property.subproperties {
            if let WExprSubproperty::Expr(subproperty_func) = subproperty {
                expanded_some_macro |=
                    WNameContext::expand_macros_in_expr(&mut subproperty_func.expr)?;
            }
        }

        if !expanded_some_macro {
            break;
        }
    }

    // rename the fixed-point variables from original names to __mck_subproperty_N
    // as expected by the rest of the property pipeline

    for property_index in 0..property.subproperties.len() {
        // only subproperty functions need to be considered for renaming
        if !matches!(
            property.subproperties[property_index],
            WExprSubproperty::Expr(_)
        ) {
            continue;
        }

        let mut next = Some(property_index);
        let mut rewrite_visitor = RewriteVisitor {
            map: IndexMap::new(),
        };
        while let Some(current) = next {
            let property = &property.subproperties[current];
            if let WExprSubproperty::FixedPoint(fixed_point) = property {
                // remember that the variable ident should be rewritten
                // but do not override an already existing rewrite
                if !rewrite_visitor
                    .map
                    .contains_key(fixed_point.variable.name())
                {
                    let subproperty_name = format!("__mck_subproperty_{}", current);
                    rewrite_visitor
                        .map
                        .insert(fixed_point.variable.name().to_string(), subproperty_name);
                }
            }
            next = property.parent();
        }
        // rewrite the property according to the map
        let WExprSubproperty::Expr(subproperty_func) = &mut property.subproperties[property_index]
        else {
            panic!("Subproperty should have been ensured a function");
        };
        rewrite_visitor.visit_expr_mut(&mut subproperty_func.expr);
    }

    // KLUDGE: expand as_unsigned and as_signed to the Bitvector functions
    struct Visitor;

    impl VisitMut for Visitor {
        fn visit_expr_call_mut(&mut self, expr_call: &mut syn::ExprCall) {
            if let Expr::Path(expr_path) = &mut *expr_call.func {
                let is_as_unsigned =
                    path_matches_global_names(&expr_path.path, &["machine_check", "as_unsigned"]);
                let is_as_signed =
                    path_matches_global_names(&expr_path.path, &["machine_check", "as_signed"]);

                if is_as_unsigned || is_as_signed {
                    expr_path.path = if is_as_unsigned {
                        syn::parse_quote!(::machine_check::Bitvector::as_unsigned)
                    } else {
                        syn::parse_quote!(::machine_check::Bitvector::as_signed)
                    };
                }
            }

            syn::visit_mut::visit_expr_call_mut(self, expr_call);
        }
    }

    for subproperty in &mut property.subproperties {
        if let WExprSubproperty::Expr(subproperty_func) = subproperty {
            Visitor.visit_expr_mut(&mut subproperty_func.expr)
        }
    }

    Ok(property)
}

struct RewriteVisitor {
    map: IndexMap<String, String>,
}

impl VisitMut for RewriteVisitor {
    fn visit_expr_mut(&mut self, expr: &mut syn::Expr) {
        if let Expr::Path(ExprPath {
            attrs: _,
            qself: None,
            path,
        }) = expr
        {
            if path.leading_colon.is_none()
                && path.segments.len() == 1
                && path.segments[0].arguments.is_none()
            {
                let ident = &mut path.segments[0].ident;
                // ident, try to rewrite
                if let Some(replacement) = self.map.get(&ident.to_string()) {
                    *ident = Ident::new(replacement, ident.span())
                }
            }
        }

        syn::visit_mut::visit_expr_mut(self, expr);
    }
}

pub fn resolve_property_use(
    property: &mut WExprProperty,
    use_map: &IndexMap<Ident, Path>,
) -> Result<(), Errors> {
    for subproperty in &mut property.subproperties {
        if let WExprSubproperty::Expr(subproperty_func) = subproperty {
            WNameContext::resolve_use_expr(&mut subproperty_func.expr, use_map)?;
        }
    }
    Ok(())
}

fn property_use_map(span: Span) -> IndexMap<Ident, Path> {
    let machine_check_ident = Ident::new("machine_check", span);

    let mut use_map = IndexMap::new();
    for use_name in PROPERTY_USE_MACHINE_CHECK {
        let path = Path {
            leading_colon: Some(Token![::](span)),
            segments: Punctuated::from_iter([
                PathSegment {
                    ident: machine_check_ident.clone(),
                    arguments: PathArguments::None,
                },
                PathSegment {
                    ident: Ident::new(use_name, span),
                    arguments: PathArguments::None,
                },
            ]),
        };
        use_map.insert(Ident::new(use_name, span), path);
    }
    use_map
}

const PROPERTY_USE_MACHINE_CHECK: [&str; 17] = [
    "Bitvector",
    "Unsigned",
    "Signed",
    "lfp",
    "gfp",
    "AX",
    "AG",
    "AF",
    "AR",
    "AU",
    "EX",
    "EG",
    "EF",
    "ER",
    "EU",
    "as_signed",
    "as_unsigned",
];
