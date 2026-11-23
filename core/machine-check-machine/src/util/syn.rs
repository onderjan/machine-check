use proc_macro2::Span;
use syn::{
    punctuated::Punctuated, token::Comma, AngleBracketedGenericArguments, BinOp, Block, Expr,
    ExprAssign, ExprBinary, ExprCall, ExprField, ExprPath, ExprReference, FieldValue, FnArg,
    GenericArgument, Ident, ImplItem, ImplItemFn, ImplItemType, Item, ItemImpl, ItemMod, Local,
    LocalInit, Member, Pat, PatIdent, PatType, PatWild, Path, PathArguments, PathSegment, Receiver,
    ReturnType, Signature, Stmt, Token, Type, TypePath, TypeReference, Visibility,
};
use syn_path::path;

// --- PATHS ---

pub fn create_ident(name: &str) -> Ident {
    // TODO: fix spans
    Ident::new(name, Span::call_site())
}

pub fn create_path_from_ident(ident: Ident) -> Path {
    Path::from(ident)
}

pub fn create_path_segment(ident: Ident) -> PathSegment {
    PathSegment {
        ident,
        arguments: syn::PathArguments::None,
    }
}

pub fn create_path_with_last_generic_type(path: Path, ty: Type) -> Path {
    // add generic with the abstract type
    let mut path = path;
    path.segments
        .last_mut()
        .expect("Path should have last segment for adding generic")
        .arguments = syn::PathArguments::AngleBracketed(AngleBracketedGenericArguments {
        colon2_token: Default::default(),
        lt_token: Default::default(),
        args: Punctuated::from_iter(vec![GenericArgument::Type(ty)]),
        gt_token: Default::default(),
    });
    path
}

pub fn extract_path_ident(path: &Path) -> Option<&Ident> {
    if path.leading_colon.is_none()
        && path.segments.len() == 1
        && path.segments[0].arguments.is_none()
    {
        Some(&path.segments[0].ident)
    } else {
        None
    }
}

pub fn path_matches_global_names(path: &Path, names: &[&'static str]) -> bool {
    if path.leading_colon.is_none() || path.segments.len() != names.len() {
        return false;
    }
    for (segment, name) in path.segments.iter().zip(names) {
        if segment.ident != name {
            return false;
        }
    }
    true
}

pub fn path_starts_with_global_names(path: &Path, names: &[&'static str]) -> bool {
    if path.leading_colon.is_none() || path.segments.len() < names.len() {
        return false;
    }
    for (segment, name) in path.segments.iter().zip(names) {
        if segment.ident != name {
            return false;
        }
    }
    true
}

pub fn create_angle_bracketed_path_arguments(
    turbofish: bool,
    args: Vec<GenericArgument>,
    span: Span,
) -> PathArguments {
    let colon2_token = if turbofish {
        Some(Token![::](span))
    } else {
        None
    };
    PathArguments::AngleBracketed(AngleBracketedGenericArguments {
        colon2_token,
        lt_token: Token![<](span),
        args: Punctuated::<_, Comma>::from_iter(args),
        gt_token: Token![>](span),
    })
}

// --- PATTERNS ---

pub fn create_pat_ident(ident: Ident) -> PatIdent {
    PatIdent {
        attrs: vec![],
        by_ref: None,
        mutability: None,
        ident,
        subpat: None,
    }
}

pub fn create_pat_wild() -> Pat {
    Pat::Wild(PatWild {
        attrs: vec![],
        underscore_token: Default::default(),
    })
}

// --- EXPRESSIONS ---

pub fn create_expr_field_named(base: Expr, ident: Ident) -> Expr {
    Expr::Field(ExprField {
        attrs: vec![],
        base: Box::new(base),
        dot_token: Default::default(),
        member: Member::Named(ident),
    })
}

pub fn create_field_value_ident(field_ident: Ident, init_expr: Expr) -> FieldValue {
    FieldValue {
        attrs: vec![],
        member: Member::Named(field_ident),
        colon_token: Some(Default::default()),
        expr: init_expr,
    }
}

pub fn create_expr_logical_and(left: Expr, right: Expr) -> Expr {
    Expr::Binary(ExprBinary {
        attrs: vec![],
        left: Box::new(left),
        op: BinOp::And(Default::default()),
        right: Box::new(right),
    })
}

pub fn create_expr_call(func: Expr, args: Vec<(ArgType, Expr)>) -> Expr {
    let args_iter = args.into_iter().map(|(arg_ty, expr)| match arg_ty {
        ArgType::Normal => expr,
        ArgType::Reference => create_expr_reference(false, expr),
        ArgType::MutableReference => create_expr_reference(true, expr),
    });

    Expr::Call(ExprCall {
        attrs: vec![],
        func: Box::new(func),
        paren_token: Default::default(),
        args: Punctuated::from_iter(args_iter),
    })
}

pub fn create_expr_path(path: Path) -> Expr {
    Expr::Path(ExprPath {
        attrs: vec![],
        qself: None,
        path,
    })
}

pub fn create_expr_ident(ident: Ident) -> Expr {
    create_expr_path(create_path_from_ident(ident))
}

pub fn create_self() -> Expr {
    create_expr_path(path!(self))
}

pub fn create_expr_reference(mutable: bool, expr: Expr) -> Expr {
    let mutability = if mutable {
        Some(Default::default())
    } else {
        None
    };
    Expr::Reference(ExprReference {
        attrs: vec![],
        and_token: Default::default(),
        mutability,
        expr: Box::new(expr),
    })
}

fn create_assign_expr(left_ident: Ident, right_expr: Expr) -> Expr {
    let left_expr = create_expr_path(create_path_from_ident(left_ident));
    Expr::Assign(ExprAssign {
        attrs: vec![],
        left: Box::new(left_expr),
        eq_token: Default::default(),
        right: Box::new(right_expr),
    })
}

// --- STATEMENTS ---

fn create_let_mut_choice(
    mutable: bool,
    left_ident: Ident,
    right_expr: Option<Expr>,
    ty: Option<Type>,
) -> Local {
    let mutability = if mutable {
        Some(Default::default())
    } else {
        None
    };
    let mut left_pat = Pat::Ident(PatIdent {
        attrs: vec![],
        by_ref: None,
        mutability,
        ident: left_ident,
        subpat: None,
    });
    if let Some(ty) = ty {
        left_pat = Pat::Type(PatType {
            attrs: vec![],
            pat: Box::new(left_pat),
            colon_token: Default::default(),
            ty: Box::new(ty),
        });
    }
    let init = right_expr.map(|right_expr| LocalInit {
        eq_token: Default::default(),
        expr: Box::new(right_expr),
        diverge: None,
    });

    Local {
        attrs: vec![],
        let_token: Default::default(),
        pat: left_pat,
        init,
        semi_token: Default::default(),
    }
}

pub fn create_let(left_ident: Ident, right_expr: Expr, ty: Option<Type>) -> Stmt {
    Stmt::Local(create_let_mut_choice(
        false,
        left_ident,
        Some(right_expr),
        ty,
    ))
}

pub fn create_let_bare(ident: Ident, ty: Option<Type>) -> Stmt {
    Stmt::Local(create_let_mut_choice(false, ident, None, ty))
}

pub fn create_assign(left_ident: Ident, right_expr: Expr, semicolon: bool) -> Stmt {
    Stmt::Expr(
        create_assign_expr(left_ident, right_expr),
        if semicolon {
            Some(Default::default())
        } else {
            None
        },
    )
}

// --- ARGUMENTS ---

#[derive(Clone)]
pub enum ArgType {
    Normal,
    Reference,
    #[allow(dead_code)]
    MutableReference,
}

pub fn create_self_arg(arg_ty: ArgType) -> FnArg {
    let ty = create_type_path(path!(Self));
    let (reference, mutability, ty) = match arg_ty {
        ArgType::Normal => (None, None, ty),
        ArgType::Reference => (
            Some((Default::default(), None)),
            None,
            create_type_reference(false, ty),
        ),
        ArgType::MutableReference => (
            Some(Default::default()),
            Some(Default::default()),
            create_type_reference(true, ty),
        ),
    };
    FnArg::Receiver(Receiver {
        attrs: vec![],
        reference,
        mutability,
        self_token: Default::default(),
        colon_token: None,
        ty: Box::new(ty),
    })
}

pub fn create_arg(arg_ty: ArgType, ident: Ident, ty: Option<Type>) -> FnArg {
    let ty = match ty {
        Some(ty) => ty,
        None => create_type_path(path!(Self)),
    };

    let ty = create_converted_type(arg_ty, ty);
    FnArg::Typed(PatType {
        attrs: vec![],
        pat: Box::new(Pat::Ident(create_pat_ident(ident))),
        colon_token: Default::default(),
        ty: Box::new(ty),
    })
}

// --- IMPL ITEMS ---

pub fn create_impl_item_fn(
    ident: Ident,
    parameters: Vec<FnArg>,
    return_type: Option<Type>,
    stmts: Vec<Stmt>,
) -> ImplItemFn {
    let return_type = match return_type {
        Some(return_type) => ReturnType::Type(Default::default(), Box::new(return_type)),
        None => ReturnType::Default,
    };

    ImplItemFn {
        attrs: vec![],
        vis: syn::Visibility::Inherited,
        defaultness: None,
        sig: Signature {
            constness: None,
            asyncness: None,
            unsafety: None,
            abi: None,
            fn_token: Default::default(),
            ident,
            generics: Default::default(),
            paren_token: Default::default(),
            inputs: Punctuated::from_iter(parameters),
            variadic: None,
            output: return_type,
        },
        block: Block {
            brace_token: Default::default(),
            stmts,
        },
    }
}

pub fn create_impl_item_type(ident: Ident, ty: Type) -> ImplItemType {
    ImplItemType {
        attrs: vec![],
        vis: Visibility::Inherited,
        defaultness: None,
        type_token: Default::default(),
        ident,
        generics: Default::default(),
        eq_token: Default::default(),
        ty,
        semi_token: Default::default(),
    }
}

// --- ITEMS ---

pub fn create_item_mod(vis: Visibility, ident: Ident, items: Vec<Item>) -> ItemMod {
    ItemMod {
        attrs: vec![],
        vis,
        unsafety: None,
        mod_token: Default::default(),
        ident,
        content: Some((Default::default(), items)),
        semi: None,
    }
}

pub fn create_item_impl(
    trait_path: Option<Path>,
    struct_path: Path,
    items: Vec<ImplItem>,
) -> ItemImpl {
    let trait_ = trait_path.map(|trait_path| (None, trait_path, Default::default()));
    ItemImpl {
        attrs: vec![],
        defaultness: None,
        unsafety: None,
        impl_token: Default::default(),
        generics: Default::default(),
        trait_,
        self_ty: Box::new(create_type_path(struct_path)),
        brace_token: Default::default(),
        items,
    }
}

// --- TYPES ---

pub fn create_type_path(path: Path) -> Type {
    Type::Path(TypePath { qself: None, path })
}

pub fn create_type_reference(mutable: bool, ty: Type) -> Type {
    let mutability = if mutable {
        Some(Default::default())
    } else {
        None
    };
    Type::Reference(TypeReference {
        and_token: Default::default(),
        lifetime: Default::default(),
        mutability,
        elem: Box::new(ty),
    })
}

pub fn create_converted_type(arg_ty: ArgType, ty: Type) -> Type {
    match arg_ty {
        ArgType::Normal => ty,
        ArgType::Reference => create_type_reference(false, ty),
        ArgType::MutableReference => create_type_reference(true, ty),
    }
}

pub fn extract_type_path(ty: &Type) -> Option<Path> {
    if let Type::Path(path) = ty {
        Some(path.path.clone())
    } else {
        None
    }
}
