use crate::{
    ListId, ScratchObject,
    builder::{c_if, set},
    effects::VarTypeChecked,
};

use super::*;

const L: ListId = ListId(0);

fn push(list: ListId, value: impl Into<crate::Input>) -> ScratchBlock {
    ScratchBlock::ListPush(list, value.into())
}

#[test]
fn global_type_of_single_write() {
    let mut builder = project(vec![custom_block(A, vec![set(X, 1.0)])]);

    let analysis = builder.analyze_custom_blocks();

    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Number);
}

#[test]
fn global_type_intersects_across_blocks() {
    let mut builder = project(vec![
        custom_block(A, vec![set(X, 1.0)]),
        custom_block(B, vec![set(X, true)]),
    ]);

    let analysis = builder.analyze_custom_blocks();

    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Object);
}

#[test]
fn global_type_keeps_overwritten_writes() {
    let mut builder = project(vec![custom_block(A, vec![set(X, 1.0), set(X, "hello")])]);

    let analysis = builder.analyze_custom_blocks();

    // `writes` only keeps the final String write, but the global type sees
    // both the Number and String writes.
    assert_eq!(
        analysis.custom_blocks[&A].effects.writes[&X].ty,
        VarTypeChecked::String
    );
    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Object);
}

#[test]
fn global_type_ignores_unwritten_branches() {
    let mut builder = project(vec![custom_block(A, vec![c_if(true, vec![set(X, 1.0)])])]);

    let analysis = builder.analyze_custom_blocks();

    // The conditional write downgrades `writes` to Object, since the branch
    // may not run. The global type only intersects actual writes.
    assert_eq!(
        analysis.custom_blocks[&A].effects.writes[&X].ty,
        VarTypeChecked::Object
    );
    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Number);
}

#[test]
fn global_type_intersects_initial_value() {
    let mut builder = project(vec![custom_block(A, vec![set(X, 1.0), set(Y, 2.0)])]);
    builder
        .original_values
        .insert(X, ScratchObject::Number(1.0));
    builder
        .original_values
        .insert(Y, ScratchObject::String("hi".into()));

    let analysis = builder.analyze_custom_blocks();

    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Number);
    assert_eq!(analysis.var_types[&Y].ty, VarTypeChecked::Object);
}

#[test]
fn global_type_of_uninitialized_read_is_number() {
    let mut builder = project(vec![custom_block(A, vec![ScratchBlock::VarRead(X)])]);

    let analysis = builder.analyze_custom_blocks();

    // Without an SB3 value the runtime starts the variable at `Number(0.0)`.
    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Number);
}

#[test]
fn api_string_literal_is_not_number_specialized() {
    // Numeric-string normalization happens at SB3 load time, not compile time.
    let mut builder = project(vec![custom_block(A, vec![set(X, "5")])]);

    let analysis = builder.analyze_custom_blocks();

    // The String write conflicts with the runtime `Number(0.0)` default.
    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::Object);
}

#[test]
fn api_string_literal_with_string_initial_stays_string() {
    let mut builder = project(vec![custom_block(A, vec![set(X, "5")])]);
    builder
        .original_values
        .insert(X, ScratchObject::String("hi".into()));

    let analysis = builder.analyze_custom_blocks();

    assert_eq!(analysis.var_types[&X].ty, VarTypeChecked::String);
}

#[test]
fn global_list_type_intersects_writes_and_initial_items() {
    let mut builder = project(vec![
        custom_block(A, vec![push(L, 1.0)]),
        custom_block(B, vec![push(L, true)]),
    ]);
    builder
        .original_lists
        .insert(L, vec![ScratchObject::Number(2.0)]);

    let analysis = builder.analyze_custom_blocks();

    assert_eq!(analysis.list_types[&L].ty, VarTypeChecked::Object);
}

#[test]
fn global_list_type_agrees_on_number() {
    let mut builder = project(vec![custom_block(A, vec![push(L, 1.0)])]);
    builder
        .original_lists
        .insert(L, vec![ScratchObject::Number(2.0)]);

    let analysis = builder.analyze_custom_blocks();

    assert_eq!(analysis.list_types[&L].ty, VarTypeChecked::Number);
}
