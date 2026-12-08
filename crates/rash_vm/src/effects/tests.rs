use std::collections::HashMap;

use crate::{
    ListId, Ptr, ScratchBlock,
    builder::{c_if, c_if_else, c_repeat, change, fadd, fmul, set},
    effects::{CheckEffects, Effects, SkipFlags, VarTypeChecked, VariableWrite, analyze},
    runtime::CustomBlockId,
};

#[must_use]
fn eff<T: CheckEffects>(input: &T) -> Effects {
    analyze(
        input,
        &|_| Effects::unknown(),
        &|_| VariableWrite::default(),
        &mut |_, _| {},
        &|_| VariableWrite::default(),
        &|_| VariableWrite::default(),
    )
}

const X: Ptr = Ptr(0);
const Y: Ptr = Ptr(1);
const Z: Ptr = Ptr(2);

fn ty_map(e: &Effects) -> HashMap<Ptr, VarTypeChecked> {
    e.writes.iter().map(|(p, w)| (*p, w.ty)).collect()
}

fn assert_writes(e: &Effects, expected: &[(Ptr, VarTypeChecked)]) {
    assert_eq!(e.writes.len(), expected.len());

    let map = ty_map(e);

    for (ptr, ty) in expected {
        assert_eq!(map.get(ptr).copied(), Some(*ty));
    }
}

#[test]
fn empty_blocks() {
    let blocks: Vec<ScratchBlock> = vec![];
    let e = eff(&blocks);

    assert!(!e.is_unknown);
    assert!(!e.yields);
    assert_eq!(e.writes.len(), 0);
    assert_eq!(e.reads.len(), 0);
}

#[test]
fn overwrite_same_var() {
    let blocks = vec![set(X, 1.0), set(X, 2.0), set(X, 3.0)];

    let e = eff(&blocks);

    assert!(!e.is_unknown);
    assert_eq!(e.writes.len(), 1);
    assert_eq!(e.writes[&X].ty, VarTypeChecked::Number);
}

#[test]
fn multi_write_types() {
    let blocks = vec![set(X, 1.0), set(Y, true), set(Z, "Hello")];

    let e = eff(&blocks);

    assert_writes(
        &e,
        &[
            (X, VarTypeChecked::Number),
            (Y, VarTypeChecked::Bool),
            (Z, VarTypeChecked::String),
        ],
    );
}

#[test]
fn type_overwrite_same_var() {
    let blocks = vec![
        set(X, 1.0),
        set(X, true),    // conflict
        set(X, "hello"), // conflict again
    ];

    let e = eff(&blocks);

    assert_eq!(e.writes.len(), 1);
    assert_eq!(e.writes[&X].ty, VarTypeChecked::String);
}

#[test]
fn branching_join_intersection_behavior() {
    #[rustfmt::skip]
    let blocks = vec![
        set(X, 1.0),
        c_if(true, vec![
            set(X, true),
            set(Y, "hello")
        ])
    ];

    let e = eff(&blocks);

    assert_eq!(e.writes.len(), 2);

    // X exists in both branches -> type collapses
    assert_eq!(e.writes[&X].ty, VarTypeChecked::Object);

    // Y only written in branch -> defaulted merge behavior
    assert_eq!(e.writes[&Y].ty, VarTypeChecked::Object);
}

#[test]
fn if_else_merge_intersection() {
    #[rustfmt::skip]
    let blocks = vec![
        set(X, 1.0),
        c_if(true, vec![
            set(Y, true)
        ]),
    ];

    let e = eff(&blocks);

    assert_eq!(e.writes.len(), 2);
    assert_eq!(e.writes[&X].ty, VarTypeChecked::Number);
    assert_eq!(e.writes[&Y].ty, VarTypeChecked::Object);
}

#[test]
fn arithmetic_propagates_reads() {
    let blocks = vec![set(X, 1.0), fadd(X, 2.0), fmul(X, Y)];

    let e = eff(&blocks);

    assert!(e.reads.contains(&X));
    assert!(e.reads.contains(&Y));
}

#[test]
fn control_if_merges_reads_and_writes() {
    let blocks = vec![c_if(true, vec![set(X, 1.0), fadd(X, Y)])];

    let e = eff(&blocks);

    assert!(e.reads.contains(&X));
    assert!(e.reads.contains(&Y));
    assert_eq!(e.writes.len(), 1);
    assert_eq!(e.writes[&X].ty, VarTypeChecked::Object);
}

#[test]
fn control_if_else_union_vs_intersection() {
    let blocks = vec![
        c_if_else(true, vec![set(X, 1.0)], vec![set(X, true)]),
        c_if_else(true, vec![set(Y, 1.0)], vec![set(Y, 2.0)]),
    ];

    let e = eff(&blocks);

    assert_eq!(e.writes.len(), 2);
    assert_eq!(e.writes[&X].ty, VarTypeChecked::Object);
    assert_eq!(e.writes[&Y].ty, VarTypeChecked::Number);
}

#[test]
fn repeat_loop_marks_may_not_happen_logic() {
    let blocks = vec![c_repeat(10.0, vec![set(X, 1.0)])];

    let e = eff(&blocks);

    assert!(!e.is_unknown);
    assert_eq!(e.writes[&X].ty, VarTypeChecked::Object);
}

#[test] // real bug btw
fn repeat_loop_nested() {
    let blocks = vec![c_repeat(10.0, vec![c_repeat(10.0, vec![change(X, 1.0)])])];

    let e = blocks.effects(
        &mut |_| Effects::unknown(),
        // Let's say X was previously a number
        &|_| VariableWrite::new(VarTypeChecked::Number, SkipFlags::empty()),
        &|_| VariableWrite::default(),
        &mut |_| {},
        &mut |_, _| {},
        &|_| VariableWrite::default(),
        &|_| VariableWrite::default(),
    );

    assert!(!e.is_unknown);
    assert_eq!(e.writes.len(), 1);
    assert_eq!(e.writes[&X].ty, VarTypeChecked::Number);
}

#[test]
fn forever_loop_basic() {
    let blocks = vec![ScratchBlock::ControlForever(vec![set(X, 1.0)])];

    let e = eff(&blocks);

    assert_eq!(e.writes[&X].ty, VarTypeChecked::Number);
}

#[test]
fn function_call_merges_effects() {
    let blocks = vec![ScratchBlock::FunctionCallNoScreenRefresh(
        CustomBlockId(0),
        vec![X.into(), Y.into()],
    )];

    let e = eff(&blocks);

    assert!(e.is_unknown); // Test suite doesn't contain inter-function analysis
    assert!(e.reads.contains(&X));
    assert!(e.reads.contains(&Y));
}

#[test]
fn screen_refresh_sets_unknown_and_yield() {
    let blocks = vec![ScratchBlock::ScreenRefresh];

    let e = eff(&blocks);

    assert!(e.is_unknown);
    assert!(e.yields);
}

#[test]
fn stop_this_script_disagreeing_return_types_become_object() {
    #[rustfmt::skip]
    let blocks = vec![
        c_if(true, vec![
            set(X, 1.0),
            ScratchBlock::ControlStopThisScript,
        ]),

        set(X, "final"),
    ];

    let e = eff(&blocks);

    // Early return says X is Float, final return says X is String.
    // Since both are possible outcomes, the resulting type must widen.
    assert_eq!(e.writes.len(), 1);
    assert_eq!(e.writes[&X].ty, VarTypeChecked::Object);
}

#[test]
fn stop_this_script_agreeing_return_types_keep_correct_type() {
    #[rustfmt::skip]
    let blocks = vec![
        c_if(true, vec![
            set(X, "same"),
            ScratchBlock::ControlStopThisScript,
        ]),

        set(X, "same"),
    ];

    let e = eff(&blocks);

    // Both possible exits agree.
    assert_eq!(e.writes.len(), 1);
    assert_eq!(e.writes[&X].ty, VarTypeChecked::String);
}

#[test]
fn stop_this_script_multiple_returns_stress() {
    #[rustfmt::skip]
    let blocks = vec![
        set(X, 123.0),
        set(Y, "initial"),

        c_if(true, vec![
            set(X, 1.0),

            c_if(true, vec![
                set(Y, "branch"),
                ScratchBlock::ControlStopThisScript,
            ]),

            set(Z, true),

            c_if(true, vec![
                set(X, false), // conflicts with every other X write
                ScratchBlock::ControlStopThisScript,
            ]),
        ]),

        c_if(true, vec![
            set(Y, "final"),

            c_if(true, vec![
                set(Z, "final conflict"),
                ScratchBlock::ControlStopThisScript,
            ]),
        ]),

        set(X, "final"),
        set(Y, "final"),
        set(Z, 999.0),
    ];

    let e = eff(&blocks);

    assert_eq!(e.writes.len(), 3);

    // X:
    // - initial Float
    // - nested early return Float
    // - nested early return Bool
    // - final String
    assert_eq!(e.writes[&X].ty, VarTypeChecked::Object);

    // Y:
    // - initial String
    // - early return String
    // - final String
    assert_eq!(e.writes[&Y].ty, VarTypeChecked::String);

    // Z:
    // - early path Bool
    // - another early path String
    // - final Float
    assert_eq!(e.writes[&Z].ty, VarTypeChecked::Object);
}

const L: ListId = ListId(0);
const L2: ListId = ListId(1);

#[test]
fn list_push_tracks_type() {
    let blocks = vec![
        ScratchBlock::ListPush(L, 1.0.into()),
        ScratchBlock::ListPush(L, 2.0.into()),
    ];

    let e = eff(&blocks);

    assert!(!e.is_unknown);
    assert_eq!(e.list_writes.len(), 1);
    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Number);
    assert!(e.list_reads.is_empty());
    assert!(e.list_untyped_writes.is_empty());
}

#[test]
fn list_push_multiple_lists() {
    let blocks = vec![
        ScratchBlock::ListPush(L, 1.0.into()),
        ScratchBlock::ListPush(L2, true.into()),
    ];

    let e = eff(&blocks);

    assert_eq!(e.list_writes.len(), 2);
    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Number);
    assert_eq!(e.list_writes[&L2].ty, VarTypeChecked::Bool);
}

#[test]
fn list_push_conflicting_types_collapse() {
    let blocks = vec![
        ScratchBlock::ListPush(L, 1.0.into()),
        ScratchBlock::ListPush(L, "hello".into()),
    ];

    let e = eff(&blocks);

    assert_eq!(e.list_writes.len(), 1);
    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Object);
}

#[test]
fn list_clear_is_untyped_write() {
    let blocks = vec![ScratchBlock::ListClear(L)];

    let e = eff(&blocks);

    assert!(e.list_untyped_writes.contains(&L));
    assert!(e.list_writes.is_empty());
    assert!(e.list_reads.is_empty());
}

#[test]
fn list_reads_tracked() {
    let blocks = vec![ScratchBlock::ListAsValue(L), ScratchBlock::ListLength(L)];

    let e = eff(&blocks);

    assert!(e.list_reads.contains(&L));
    assert!(e.list_writes.is_empty());
    assert!(e.list_untyped_writes.is_empty());
}

#[test]
fn list_contains_reads_list_and_input() {
    let blocks = vec![ScratchBlock::ListContains(L, X.into())];

    let e = eff(&blocks);

    assert!(e.list_reads.contains(&L));
    assert!(e.reads.contains(&X));
    assert!(e.list_writes.is_empty());
}

#[test]
fn list_index_of_reads_list_and_input() {
    let blocks = vec![ScratchBlock::ListIndexOf(L, X.into())];

    let e = eff(&blocks);

    assert!(e.list_reads.contains(&L));
    assert!(e.reads.contains(&X));
}

#[test]
fn list_all_effect_fields_tracked() {
    let blocks = vec![
        ScratchBlock::ListClear(L),
        ScratchBlock::ListPush(L, 1.0.into()),
        ScratchBlock::ListAsValue(L),
    ];

    let e = eff(&blocks);

    assert!(e.list_untyped_writes.contains(&L));
    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Number);
    assert!(e.list_reads.contains(&L));
}

#[test]
fn list_clear_and_push_together() {
    let blocks = vec![
        ScratchBlock::ListClear(L),
        ScratchBlock::ListPush(L, "hello".into()),
    ];

    let e = eff(&blocks);

    assert!(e.list_untyped_writes.contains(&L));
    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::String);
    assert!(e.list_reads.is_empty());
}

#[test]
fn list_push_inside_if() {
    let blocks = vec![c_if(true, vec![ScratchBlock::ListPush(L, 1.0.into())])];

    let e = eff(&blocks);

    assert_eq!(e.list_writes.len(), 1);
    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Number);
}

#[test]
fn list_push_inside_repeat() {
    let blocks = vec![c_repeat(10.0, vec![ScratchBlock::ListPush(L, 1.0.into())])];

    let e = eff(&blocks);

    assert_eq!(e.list_writes.len(), 1);
    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Number);
}

#[test]
fn list_push_inside_if_else_same_type() {
    let blocks = vec![c_if_else(
        true,
        vec![ScratchBlock::ListPush(L, 1.0.into())],
        vec![ScratchBlock::ListPush(L, 2.0.into())],
    )];

    let e = eff(&blocks);

    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Number);
}

#[test]
fn list_push_inside_if_else_conflicting_types() {
    let blocks = vec![c_if_else(
        true,
        vec![ScratchBlock::ListPush(L, 1.0.into())],
        vec![ScratchBlock::ListPush(L, "hello".into())],
    )];

    let e = eff(&blocks);

    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Object);
}

#[test]
fn list_push_inside_if_else_one_branch_only() {
    let blocks = vec![c_if_else(
        true,
        vec![ScratchBlock::ListPush(L, 1.0.into())],
        vec![],
    )];

    let e = eff(&blocks);

    // The push is conditional, but the type of what was (potentially) written
    // is still tracked — this field describes writes, not resulting contents.
    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Number);
}

#[test]
fn list_conditional_then_unconditional_push() {
    let blocks = vec![
        c_if(true, vec![ScratchBlock::ListPush(L, 1.0.into())]),
        ScratchBlock::ListPush(L, "hello".into()),
    ];

    let e = eff(&blocks);

    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Object);
}

#[test]
fn combined_var_and_list_effects() {
    let blocks = vec![
        set(X, 1.0),
        ScratchBlock::ListPush(L, 1.0.into()),
        ScratchBlock::ListAsValue(L),
    ];

    let e = eff(&blocks);

    assert_eq!(e.writes[&X].ty, VarTypeChecked::Number);
    assert_eq!(e.list_writes[&L].ty, VarTypeChecked::Number);
    assert!(e.list_reads.contains(&L));
}
