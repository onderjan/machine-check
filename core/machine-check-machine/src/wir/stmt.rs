use indexmap::IndexSet;
use machine_check_common::iir::ty::ITypeId;
use proc_macro2::{Literal, Span};
use quote::ToTokens;
use std::fmt::Debug;
use syn::{
    punctuated::Punctuated,
    token::{Brace, Paren},
    Block, Expr, ExprAssign, ExprBlock, ExprCall, ExprIf, Macro, Stmt, StmtMacro, Token, Type,
};
use syn_path::path;

use crate::{
    util::create_expr_path,
    wir::{WTypeId, YIr, YSsa, YStage},
};

use super::{IntoTypedSyn, WIdent};

#[derive(Clone, Hash)]
pub struct WOptSynBlock(pub Option<Block>);

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct WBlock<Y: YStage> {
    pub stmts: Vec<Y::Stmt>,
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub enum WMacroableStmt<Y: YStage> {
    Assign(WStmtAssign<Y>),
    If(WStmtIf<Y>),
    PanicMacro(WStmtPanicMacro),
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub enum WStmt<Y: YStage> {
    Assign(WStmtAssign<Y>),
    If(WStmtIf<Y>),
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct WStmtAssign<Y: YStage> {
    pub left: Y::AssignLeft,
    pub right: Y::AssignRight,
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct WStmtIf<Y: YStage> {
    pub condition: WIfCondition<Y::IfPolarity>,
    pub then_block: WBlock<Y>,
    pub else_block: WBlock<Y>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WIfCondition<P> {
    pub polarity: P,
    pub ident: WIdent,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WStmtPanicMacro {
    pub kind: WPanicMacroKind,
    pub msg: String,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum WPanicMacroKind {
    Panic,
    Unimplemented,
    Todo,
}

impl<T> IntoTypedSyn<T, Block> for WOptSynBlock {
    fn into_typed_syn(self, _type_fn: &impl Fn(T) -> Type) -> Block {
        match self.0 {
            Some(block) => block,
            None => Block {
                brace_token: Default::default(),
                stmts: Vec::new(),
            },
        }
    }
}

impl WBlock<YIr> {
    /*pub fn process_idents(&self, func: &mut impl FnMut(&WIdent)) {
        for stmt in &self.stmts {
            stmt.process_idents(func);
        }
    }*/

    pub fn process_idents_mut(&mut self, func: &mut impl FnMut(&mut WIdent)) {
        for stmt in &mut self.stmts {
            stmt.process_idents_mut(func);
        }
    }

    pub fn collect_free_idents(
        &self,
        declared: &mut IndexSet<WIdent>,
        free: &mut IndexSet<WIdent>,
    ) {
        /*let mut scopes = Vec::new();
        self.free_idents_scoped(&mut scopes)*/

        for stmt in &self.stmts {
            match stmt {
                WStmt::Assign(stmt_assign) => {
                    // collect free idents
                    stmt_assign.right.process_idents(|ident| {
                        if !declared.contains(ident) {
                            free.insert(ident.clone());
                        }
                    });

                    // add left to declared
                    declared.insert(stmt_assign.left.clone());
                }
                WStmt::If(stmt_if) => {
                    if !declared.contains(&stmt_if.condition.ident) {
                        free.insert(stmt_if.condition.ident.clone());
                    }

                    stmt_if.then_block.collect_free_idents(declared, free);
                    stmt_if.else_block.collect_free_idents(declared, free);
                }
            }
        }
    }

    /*
    fn free_idents_scoped(&self, scopes: &mut Vec<IndexSet<WIdent>>) -> IndexSet<WIdent> {
        let mut result = IndexSet::new();
        scopes.push(IndexSet::new());
        for stmt in &self.stmts {
            result.extend(stmt.free_idents_scoped(scopes));
        }
        scopes.pop();
        result
    }*/
}

impl WStmt<YIr> {
    /*pub fn process_idents(&self, func: &mut impl FnMut(&WIdent)) {
        match self {
            WStmt::Assign(stmt_assign) => {
                func(&stmt_assign.left);
                stmt_assign.right.process_idents(func);
            }
            WStmt::If(stmt_if) => {
                func(&stmt_if.condition.ident);
                stmt_if.then_block.process_idents(func);
                stmt_if.else_block.process_idents(func);
            }
        }
    }*/

    pub fn process_idents_mut(&mut self, func: &mut impl FnMut(&mut WIdent)) {
        match self {
            WStmt::Assign(stmt_assign) => {
                func(&mut stmt_assign.left);
                stmt_assign.right.process_idents_mut(func);
            }
            WStmt::If(stmt_if) => {
                func(&mut stmt_if.condition.ident);
                stmt_if.then_block.process_idents_mut(func);
                stmt_if.else_block.process_idents_mut(func);
            }
        }
    }
}

/*impl WStmt<YIr> {
    fn free_idents_scoped(&self, scopes: &mut Vec<IndexSet<WIdent>>) -> IndexSet<WIdent> {
        let is_free = |ident: &WIdent| scopes.iter().all(|scope| !scope.contains(ident));

        match &self {
            WStmt::Assign(stmt_assign) => {
                // collect free idents
                let mut right_idents = IndexSet::new();
                stmt_assign.right.process_idents(|ident| {
                    right_idents.insert(ident.clone());
                });
                right_idents.retain(|ident| is_free(ident));

                scopes
                    .last_mut()
                    .expect("Last scope should be present")
                    .insert(stmt_assign.left.clone());

                right_idents
            }
            WStmt::If(stmt_if) => {
                let mut result = IndexSet::new();
                if is_free(&stmt_if.condition.ident) {
                    result.insert(stmt_if.condition.ident.clone());
                }

                result.extend(stmt_if.then_block.free_idents_scoped(scopes));
                result.extend(stmt_if.else_block.free_idents_scoped(scopes));

                result
            }
        }
    }
}*/

impl WBlock<YSsa> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WBlock<YIr> {
        WBlock {
            stmts: self
                .stmts
                .into_iter()
                .map(|stmt| stmt.remap(remap_fn))
                .collect(),
        }
    }
}

impl<Y: YStage> IntoTypedSyn<Y::TypeId, Block> for WBlock<Y> {
    fn into_typed_syn(self, type_fn: &impl Fn(Y::TypeId) -> Type) -> Block {
        let mut stmts = Vec::new();
        for stmt in self.stmts {
            stmts.push(stmt.into_typed_syn(type_fn));
        }

        Block {
            brace_token: Brace::default(),
            stmts,
        }
    }
}

impl WStmt<YSsa> {
    pub fn remap(self, remap_fn: &mut impl FnMut(WTypeId) -> ITypeId) -> WStmt<YIr> {
        match self {
            WStmt::Assign(stmt) => {
                let right = stmt.right.remap(remap_fn);
                WStmt::Assign(WStmtAssign {
                    left: stmt.left,
                    right,
                })
            }
            WStmt::If(stmt) => {
                let then_block = stmt.then_block.remap(remap_fn);
                let else_block = stmt.else_block.remap(remap_fn);

                WStmt::If(WStmtIf {
                    condition: WIfCondition {
                        polarity: stmt.condition.polarity,
                        ident: stmt.condition.ident,
                    },
                    then_block,
                    else_block,
                })
            }
        }
    }
}

impl<Y: YStage> IntoTypedSyn<Y::TypeId, Stmt> for WStmt<Y> {
    fn into_typed_syn(self, type_fn: &impl Fn(Y::TypeId) -> Type) -> Stmt {
        let span = Span::call_site();
        match self {
            WStmt::Assign(stmt) => {
                let right = stmt.right.into_typed_syn(type_fn);

                Stmt::Expr(
                    Expr::Assign(ExprAssign {
                        attrs: Vec::new(),
                        left: Box::new(stmt.left.into_typed_syn(type_fn)),
                        eq_token: Token![=](span),
                        right: Box::new(right),
                    }),
                    Some(Token![;](span)),
                )
            }
            WStmt::If(stmt) => {
                let condition = {
                    let func_operator = stmt.condition.polarity.into_typed_syn(type_fn);
                    Expr::Call(ExprCall {
                        attrs: vec![],
                        func: Box::new(create_expr_path(func_operator)),
                        paren_token: Default::default(),
                        args: Punctuated::from_iter([stmt.condition.ident.into_typed_syn(type_fn)]),
                    })
                };

                let then_branch = stmt.then_block.into_typed_syn(type_fn);
                let else_branch = (
                    Token![else](span),
                    Box::new(Expr::Block(ExprBlock {
                        attrs: Vec::new(),
                        label: None,
                        block: stmt.else_block.into_typed_syn(type_fn),
                    })),
                );

                Stmt::Expr(
                    Expr::If(ExprIf {
                        attrs: Vec::new(),
                        if_token: Token![if](span),
                        cond: Box::new(condition),
                        then_branch,
                        else_branch: Some(else_branch),
                    }),
                    Some(Token![;](span)),
                )
            }
        }
    }
}

impl<Y: YStage> IntoTypedSyn<Y::TypeId, Stmt> for WMacroableStmt<Y> {
    fn into_typed_syn(self, type_fn: &impl Fn(Y::TypeId) -> Type) -> Stmt {
        let panic_macro = match self {
            WMacroableStmt::Assign(stmt) => return WStmt::Assign(stmt).into_typed_syn(type_fn),
            WMacroableStmt::If(stmt) => return WStmt::If(stmt).into_typed_syn(type_fn),
            WMacroableStmt::PanicMacro(panic_macro) => panic_macro,
        };
        let span = Span::call_site();

        let path = match panic_macro.kind {
            WPanicMacroKind::Panic => path!(::std::panic),
            WPanicMacroKind::Unimplemented => path!(::std::unimplemented),
            WPanicMacroKind::Todo => path!(::std::todo),
        };

        let mac = Macro {
            path,
            bang_token: Token![!](span),
            delimiter: syn::MacroDelimiter::Paren(Paren::default()),
            tokens: Literal::string(&panic_macro.msg).into_token_stream(),
        };

        Stmt::Macro(StmtMacro {
            attrs: vec![],
            mac,
            semi_token: Some(Token![;](span)),
        })
    }
}

impl<Y: YStage> Debug for WStmt<Y> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WStmt::Assign(assign) => assign.fmt(f),
            WStmt::If(if_stmt) => if_stmt.fmt(f),
        }
    }
}

impl<Y: YStage> Debug for WMacroableStmt<Y> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WMacroableStmt::Assign(assign) => assign.fmt(f),
            WMacroableStmt::If(if_stmt) => if_stmt.fmt(f),
            WMacroableStmt::PanicMacro(panic_macro) => panic_macro.fmt(f),
        }
    }
}

impl<Y: YStage> Debug for WStmtAssign<Y> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} = {:?}", self.left, self.right)
    }
}

impl<Y: YStage> Debug for WStmtIf<Y> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "if {:?} ", self.condition)?;
        Debug::fmt(&self.then_block, f)?;
        write!(f, " else ")?;
        Debug::fmt(&self.else_block, f)
    }
}

impl<Y: YStage> Debug for WBlock<Y> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut franz = f.debug_set();

        for stmt in &self.stmts {
            franz.entry(stmt);
        }

        franz.finish()
    }
}

impl Debug for WOptSynBlock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(block) => Debug::fmt(&block, f),
            None => write!(f, ";"),
        }
    }
}
