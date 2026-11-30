use std::{fmt::Debug, hash::Hash};

use machine_check_common::iir::ty::ITypeId;
use syn::{Block, Expr, Local, Path, Stmt, Type};

use crate::wir::{
    IntoTypedSyn, WExpr, WExprHighCall, WExprLowCall, WIdent, WIndexedExpr, WIndexedIdent,
    WItemFnBody, WItemImplTrait, WMacroableStmt, WOptItemFnBody, WOptSynBlock, WSsaLocal, WStmt,
    WTacLocal, WTypeId,
};

pub trait YStage: Clone + PartialEq + Eq + Debug {
    type TypeId: Clone + Copy + Debug + Hash;
    type Local: IntoTypedSyn<Self::TypeId, Local> + Clone + Debug + Hash;
    type ItemImplTrait: IntoTypedSyn<Self::TypeId, Path> + Clone + Debug + Hash;

    type FnBody: IntoTypedSyn<Self::TypeId, Block> + Clone + Debug + Hash;
    type Stmt: IntoTypedSyn<Self::TypeId, Stmt> + Clone + Debug + Hash + PartialEq + Eq;
    type AssignLeft: IntoTypedSyn<Self::TypeId, Expr> + Clone + Debug + Hash + PartialEq + Eq;
    type AssignRight: IntoTypedSyn<Self::TypeId, Expr> + Clone + Debug + Hash + PartialEq + Eq;
    type IfPolarity: YIfPolarity<Self::TypeId> + PartialEq + Eq;
}

pub trait YIfPolarity<T>: IntoTypedSyn<T, Path> + Clone + Debug + Hash {}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct YBuild;

impl YStage for YBuild {
    type TypeId = WTypeId;
    type Local = WTacLocal<WTypeId>;
    type ItemImplTrait = WItemImplTrait;

    type FnBody = WOptSynBlock;
    type Stmt = WMacroableStmt<YTac>;
    type AssignLeft = WIndexedIdent;
    type AssignRight = WIndexedExpr<WTypeId, WExprHighCall<WTypeId>>;
    type IfPolarity = WNoIfPolarity;
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct YTac;

impl YStage for YTac {
    type TypeId = WTypeId;
    type Local = WTacLocal<WTypeId>;
    type ItemImplTrait = WItemImplTrait;

    type FnBody = WOptItemFnBody<YTac>;
    type Stmt = WMacroableStmt<YTac>;
    type AssignLeft = WIndexedIdent;
    type AssignRight = WIndexedExpr<WTypeId, WExprHighCall<WTypeId>>;
    type IfPolarity = WNoIfPolarity;
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct YLowered;

impl YStage for YLowered {
    type TypeId = WTypeId;
    type Local = WTacLocal<WTypeId>;
    type ItemImplTrait = WItemImplTrait;

    type FnBody = WItemFnBody<YLowered>;
    type Stmt = WStmt<YLowered>;
    type AssignLeft = WIdent;
    type AssignRight = WExpr<WTypeId, WExprLowCall<WTypeId>>;
    type IfPolarity = WNoIfPolarity;
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct YSsa;

impl YStage for YSsa {
    type TypeId = WTypeId;
    type Local = WSsaLocal<WTypeId>;
    type ItemImplTrait = WItemImplTrait;

    type FnBody = WItemFnBody<YSsa>;
    type Stmt = WStmt<YSsa>;
    type AssignLeft = WIdent;
    type AssignRight = WExpr<WTypeId, WExprLowCall<WTypeId>>;
    type IfPolarity = WNoIfPolarity;
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct YIr;

impl YStage for YIr {
    type TypeId = ITypeId;
    type Local = WSsaLocal<ITypeId>;
    type ItemImplTrait = WItemImplTrait;

    type FnBody = WItemFnBody<YIr>;
    type Stmt = WStmt<YIr>;
    type AssignLeft = WIdent;
    type AssignRight = WExpr<ITypeId, WExprLowCall<ITypeId>>;
    type IfPolarity = WNoIfPolarity;
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct WNoIfPolarity;

impl<T> IntoTypedSyn<T, Path> for WNoIfPolarity {
    fn into_typed_syn(self, _type_fn: &impl Fn(T) -> Type) -> Path {
        syn_path::path!(::mck::forward::Test::into_bool)
    }
}

impl<T> YIfPolarity<T> for WNoIfPolarity {}
