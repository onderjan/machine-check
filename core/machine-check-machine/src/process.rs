use proc_macro2::{Ident, Span};
use quote::{quote, ToTokens};
use std::path::PathBuf;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit_mut::{self, VisitMut};
use syn::{Attribute, Item, ItemMod, Meta, MetaList, PathSegment};
use syn_path::path;

use crate::abstr::create_abstract_items;
use crate::context::context_from_syn;
use crate::util::{create_item_mod, path_matches_global_names};
use crate::wir::{WIdent, WItemImplTrait, WSpan, WTypeDef};
use crate::{Error, ErrorType, Errors};

pub fn process_file(mut file: syn::File) -> Result<syn::File, Errors> {
    process_items(&mut file.items)?;
    Ok(file)
}

pub fn process_module(mut module: ItemMod) -> Result<ItemMod, Errors> {
    let Some((_, items)) = &mut module.content else {
        return Err(Errors::single(Error::new(
            ErrorType::ModuleWithoutContent,
            WSpan::from_syn(&module),
        )));
    };
    process_items(items)?;
    Ok(module)
}

fn process_items(items: &mut Vec<Item>) -> Result<(), Errors> {
    let out_dir: Option<PathBuf> = if cfg!(feature = "write_machine") {
        out_dir()
    } else {
        None
    };

    let ctx = context_from_syn(items.clone())?;
    let panic_messages = ctx.panic_messages().clone();

    if let Some(out_dir) = &out_dir {
        eprintln!("Writing machine files to directory {:?}", out_dir);
        std::fs::write(
            out_dir.join("description.rs"),
            unparse(ctx.clone().into_syn("concr")),
        )
        .expect("SSA machine file should be writable");
    }

    // get the init and next functions

    let mut machine_fns = None;

    for def in ctx.definitions().types().values() {
        if let WTypeDef::Struct(def) = def {
            for (def_trait, def_impl) in &def.impls {
                if !matches!(def_trait, Some(WItemImplTrait::Machine(_))) {
                    continue;
                }
                if machine_fns.is_some() {
                    return Err(Errors::single(Error::new(
                        ErrorType::MultipleMachines,
                        def.item.span(),
                    )));
                }
                let init_fn = def_impl
                    .functions
                    .get(&WIdent::new(String::from("init"), WSpan::call_site()));
                let next_fn = def_impl
                    .functions
                    .get(&WIdent::new(String::from("next"), WSpan::call_site()));

                let (Some(init_fn), Some(next_fn)) = (init_fn, next_fn) else {
                    return Err(Errors::single(Error::new(
                        ErrorType::MissingMachineFns,
                        def.item.span(),
                    )));
                };

                machine_fns = Some((*init_fn, *next_fn));
            }
        }
    }

    let Some((init_fn, next_fn)) = machine_fns else {
        return Err(Errors::single(Error::new(
            ErrorType::NoMachine,
            WSpan::call_site(),
        )));
    };

    let init_id = ctx.iir_fn_id(init_fn);
    let next_id = ctx.iir_fn_id(next_fn);

    let iir = ctx.clone().into_iir()?;

    let mut abstract_items = create_abstract_items(&ctx);

    if let Some(out_dir) = &out_dir {
        std::fs::write(
            out_dir.join("description_abstr.rs"),
            unparse(abstract_items.clone()),
        )
        .expect("Abstract machine file should be writable");
    }

    strip_machine(&mut abstract_items)?;
    crate::concr::process_items(items, &panic_messages, iir, init_id, next_id)?;
    items.push(create_machine_module("__mck_mod_abstr", abstract_items));
    redirect_mck(items)?;

    if let Some(out_dir) = &out_dir {
        std::fs::write(out_dir.join("description_full.rs"), unparse(items.clone()))
            .expect("Full machine file should be writable");
    }

    Ok(())
}

fn redirect_mck(items: &mut [Item]) -> Result<(), Error> {
    let mut redirect_visitor = RedirectVisitor;
    for item in items.iter_mut() {
        redirect_visitor.visit_item_mut(item);
    }

    Ok(())
}

struct RedirectVisitor;

impl VisitMut for RedirectVisitor {
    fn visit_path_mut(&mut self, path: &mut syn::Path) {
        if path.leading_colon.is_some() {
            let first_segment = path
                .segments
                .first()
                .expect("Path should have first segment");
            if first_segment.ident == "mck" {
                let span = first_segment.span();
                // add machine_check before it
                path.segments.insert(
                    0,
                    PathSegment {
                        ident: Ident::new("machine_check", span),
                        arguments: syn::PathArguments::None,
                    },
                );
            }
        }
        visit_mut::visit_path_mut(self, path);
    }

    fn visit_macro_mut(&mut self, mac: &mut syn::Macro) {
        // ensure paths in ::std::vec![...] are correctly redirected
        if path_matches_global_names(&mac.path, &["std", "vec"]) {
            let mut parsed = mac
                .parse_body_with(Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated)
                .expect("Macro ::std::vec! should be parseable");
            for expr in &mut parsed {
                visit_mut::visit_expr_mut(self, expr);
            }
            mac.tokens = parsed.into_token_stream();
        }
        visit_mut::visit_macro_mut(self, mac);
    }
}

fn create_machine_module(name: &str, items: Vec<Item>) -> Item {
    let mut module = create_item_mod(
        syn::Visibility::Public(Default::default()),
        Ident::new(name, Span::call_site()),
        items,
    );
    // Turn off some warnings due to the form of the rewritten modules.
    // Note that they can still fire for the original code.
    module.attrs.push(Attribute {
        pound_token: Default::default(),
        style: syn::AttrStyle::Outer,
        bracket_token: Default::default(),
        meta: Meta::List(MetaList {
            path: path!(allow),
            delimiter: syn::MacroDelimiter::Paren(Default::default()),
            tokens: quote!(
                non_snake_case, // _a can become __mck__a and violate snake-casing
                clippy::all,    // turn off clippy altogether to speed up
            ),
        }),
    });

    Item::Mod(module)
}

pub fn strip_machine(items: &mut [Item]) -> Result<(), Error> {
    let mut visitor = BlockVisitor {};
    for item in items.iter_mut() {
        visitor.visit_item_mut(item);
    }
    Ok(())
}

struct BlockVisitor {}
impl VisitMut for BlockVisitor {
    fn visit_local_mut(&mut self, node: &mut syn::Local) {
        strip_attributes(&mut node.attrs);
        visit_mut::visit_local_mut(self, node);
    }
    fn visit_expr_call_mut(&mut self, node: &mut syn::ExprCall) {
        strip_attributes(&mut node.attrs);
        visit_mut::visit_expr_call_mut(self, node);
    }
}

fn strip_attributes(attrs: &mut Vec<Attribute>) {
    let mut i = 0;
    while i < attrs.len() {
        let attr = &attrs[i];
        if let Meta::NameValue(meta) = &attr.meta {
            if meta.path.leading_colon.is_some()
                && meta.path.segments.len() > 2
                && &meta.path.segments[0].ident.to_string() == "mck"
                && &meta.path.segments[1].ident.to_string() == "attr"
            {
                // remove attribute
                attrs.remove(i);
            } else {
                // leave as-is, increment i
                i += 1;
            }
        }
    }
}

fn out_dir() -> Option<PathBuf> {
    let mut args = std::env::args();

    let mut out_dir = None;
    while let Some(arg) = args.next() {
        if arg == "--out-dir" {
            out_dir = args.next();
        }
    }
    let out_dir = out_dir?;
    // find target directory
    let mut out_dir = PathBuf::from(out_dir);
    while !out_dir.ends_with("target") {
        if !out_dir.pop() {
            return None;
        }
    }

    Some(out_dir)
}

fn unparse(items: Vec<Item>) -> String {
    prettyplease::unparse(&syn::File {
        shebang: None,
        attrs: vec![],
        items,
    })
}
