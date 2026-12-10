use crate::builder::c_if;
use crate::{
    ListId, ScratchObject,
    compiler::ScratchBlock,
    runtime::{ProjectBuilder, Runtime, Script, SpriteBuilder},
};
use rash_core::RunState;

const L: ListId = ListId(0);
/// Output buffer list used to observe value-returning list operations.
const R: ListId = ListId(1);

fn build(blocks: Vec<ScratchBlock>, initial: Vec<ScratchObject>) -> Runtime {
    let mut builder = ProjectBuilder::new();
    if !initial.is_empty() {
        builder.original_lists.insert(L, initial);
    }

    let mut sprite = SpriteBuilder::new();
    sprite.add_script(Script::new_green_flag(blocks));
    builder.add_sprite(sprite);

    let mut runtime = builder.build();
    let mut graphics = RunState::default();
    while !runtime.update(&mut graphics) {}
    runtime
}

fn values_of(runtime: &Runtime, l: ListId) -> Vec<ScratchObject> {
    let list = runtime.get_list(l);
    (&list).into_iter().cloned().collect()
}

fn values(runtime: &Runtime) -> Vec<ScratchObject> {
    values_of(runtime, L)
}

// ---------------------------------------------------------------------------
// Specialization tests
// ---------------------------------------------------------------------------

#[test]
fn number_list_is_specialized() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
        ],
        vec![],
    );

    assert_eq!(
        values(&runtime),
        vec![ScratchObject::Number(1.0), ScratchObject::Number(2.0)]
    );
}

#[test]
fn string_list_is_specialized() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, "a".into()),
            ScratchBlock::ListPush(L, "b".into()),
        ],
        vec![],
    );

    assert_eq!(
        values(&runtime),
        vec![
            ScratchObject::String("a".into()),
            ScratchObject::String("b".into())
        ]
    );
}

#[test]
fn initial_items_are_included_in_specialized_list() {
    let runtime = build(
        vec![ScratchBlock::ListPush(L, 2.0.into())],
        vec![ScratchObject::Number(1.0)],
    );

    assert_eq!(
        values(&runtime),
        vec![ScratchObject::Number(1.0), ScratchObject::Number(2.0)]
    );
}

#[test]
fn mixed_list_stays_object() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, "a".into()),
        ],
        vec![],
    );

    assert_eq!(
        values(&runtime),
        vec![
            ScratchObject::Number(1.0),
            ScratchObject::String("a".into())
        ]
    );
}

#[test]
fn specialized_list_becomes_object() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, "a".into()),
        ],
        vec![1.0.into(), 2.0.into()],
    );

    assert_eq!(
        values(&runtime),
        vec![
            ScratchObject::Number(1.0),
            ScratchObject::Number(2.0),
            ScratchObject::Number(1.0),
            ScratchObject::String("a".into())
        ]
    );
}

// ---------------------------------------------------------------------------
// ListClear
// ---------------------------------------------------------------------------

#[test]
fn clear_removes_all_items() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
            ScratchBlock::ListPush(L, 3.0.into()),
            ScratchBlock::ListClear(L),
        ],
        vec![],
    );
    assert_eq!(values(&runtime), vec![]);
}

#[test]
fn clear_on_empty_list_is_noop() {
    let runtime = build(vec![ScratchBlock::ListClear(L)], vec![]);
    assert_eq!(values(&runtime), vec![]);
}

#[test]
fn clear_with_initial_items() {
    let runtime = build(
        vec![ScratchBlock::ListClear(L)],
        vec![1.0.into(), 2.0.into(), 3.0.into()],
    );
    assert_eq!(values(&runtime), vec![]);
}

#[test]
fn clear_keeps_list_usable() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
            ScratchBlock::ListClear(L),
            ScratchBlock::ListPush(L, 3.0.into()),
        ],
        vec![],
    );
    assert_eq!(values(&runtime), vec![ScratchObject::Number(3.0)]);
}

#[test]
fn clear_string_list() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, "a".into()),
            ScratchBlock::ListPush(L, "b".into()),
            ScratchBlock::ListClear(L),
        ],
        vec![],
    );
    assert_eq!(values(&runtime), vec![]);
}

#[test]
fn clear_bool_list() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, true.into()),
            ScratchBlock::ListPush(L, false.into()),
            ScratchBlock::ListClear(L),
        ],
        vec![],
    );
    assert_eq!(values(&runtime), vec![]);
}

#[test]
fn clear_object_list() {
    // Mixed pushes force the list to become an object list.
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, "a".into()),
            ScratchBlock::ListClear(L),
        ],
        vec![],
    );
    assert_eq!(values(&runtime), vec![]);
}

// ---------------------------------------------------------------------------
// ListLength
// ---------------------------------------------------------------------------

#[test]
fn length_of_empty_list_is_zero() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(R, 0.0.into()), // seed R as a number list
            ScratchBlock::ListPush(R, ScratchBlock::ListLength(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(0.0)]
    );
}

#[test]
fn length_after_pushes() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
            ScratchBlock::ListPush(L, 3.0.into()),
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListLength(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(3.0)]
    );
}

#[test]
fn length_includes_initial_items() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListLength(L).into()),
        ],
        vec![1.0.into(), 2.0.into(), 3.0.into(), 4.0.into(), 5.0.into()],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(5.0)]
    );
}

#[test]
fn length_after_clear_is_zero() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListClear(L),
            ScratchBlock::ListPush(R, ScratchBlock::ListLength(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(0.0)]
    );
}

#[test]
fn length_of_string_list() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, "a".into()),
            ScratchBlock::ListPush(L, "b".into()),
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListLength(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(2.0)]
    );
}

#[test]
fn length_of_object_list() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, "a".into()),
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListLength(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(2.0)]
    );
}

// ---------------------------------------------------------------------------
// ListIndexOf
// ---------------------------------------------------------------------------

#[test]
fn index_of_finds_each_position() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 10.0.into()),
            ScratchBlock::ListPush(L, 20.0.into()),
            ScratchBlock::ListPush(L, 30.0.into()),
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListIndexOf(L, 10.0.into()).into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListIndexOf(L, 20.0.into()).into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListIndexOf(L, 30.0.into()).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![
            ScratchObject::Number(0.0),
            ScratchObject::Number(1.0),
            ScratchObject::Number(2.0),
            ScratchObject::Number(3.0),
        ]
    );
}

#[test]
fn index_of_missing_returns_zero() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListIndexOf(L, 99.0.into()).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(0.0)]
    );
}

#[test]
fn index_of_empty_list_returns_zero() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListIndexOf(L, 1.0.into()).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(0.0)]
    );
}

#[test]
fn index_of_returns_first_occurrence() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 5.0.into()),
            ScratchBlock::ListPush(L, 5.0.into()),
            ScratchBlock::ListPush(L, 5.0.into()),
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListIndexOf(L, 5.0.into()).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(1.0)]
    );
}

#[test]
fn index_of_includes_initial_items() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListIndexOf(L, 3.0.into()).into()),
        ],
        vec![1.0.into(), 2.0.into(), 3.0.into()],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(3.0)]
    );
}

#[test]
fn index_of_string() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, "a".into()),
            ScratchBlock::ListPush(L, "b".into()),
            ScratchBlock::ListPush(L, "c".into()),
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListIndexOf(L, "b".into()).into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListIndexOf(L, "z".into()).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![
            ScratchObject::Number(0.0),
            ScratchObject::Number(2.0),
            ScratchObject::Number(0.0),
        ]
    );
}

#[test]
fn index_of_bool() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, true.into()),
            ScratchBlock::ListPush(L, false.into()),
            ScratchBlock::ListPush(L, true.into()),
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListIndexOf(L, false.into()).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(2.0)]
    );
}

// ---------------------------------------------------------------------------
// ListContains (observed via c_if side effects)
// ---------------------------------------------------------------------------

#[test]
fn contains_true_runs_branch() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
            c_if(
                ScratchBlock::ListContains(L, 2.0.into()),
                vec![ScratchBlock::ListPush(L, 99.0.into())],
            ),
        ],
        vec![],
    );
    assert_eq!(
        values(&runtime),
        vec![
            ScratchObject::Number(1.0),
            ScratchObject::Number(2.0),
            ScratchObject::Number(99.0),
        ]
    );
}

#[test]
fn contains_false_skips_branch() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
            c_if(
                ScratchBlock::ListContains(L, 5.0.into()),
                vec![ScratchBlock::ListPush(L, 99.0.into())],
            ),
        ],
        vec![],
    );
    assert_eq!(
        values(&runtime),
        vec![ScratchObject::Number(1.0), ScratchObject::Number(2.0)]
    );
}

#[test]
fn contains_on_empty_list_is_false() {
    let runtime = build(
        vec![c_if(
            ScratchBlock::ListContains(L, 1.0.into()),
            vec![ScratchBlock::ListPush(L, 99.0.into())],
        )],
        vec![],
    );
    assert_eq!(values(&runtime), vec![]);
}

#[test]
fn contains_string() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, "a".into()),
            ScratchBlock::ListPush(L, "b".into()),
            c_if(
                ScratchBlock::ListContains(L, "b".into()),
                vec![ScratchBlock::ListPush(L, "hit".into())],
            ),
        ],
        vec![],
    );
    assert_eq!(
        values(&runtime),
        vec![
            ScratchObject::String("a".into()),
            ScratchObject::String("b".into()),
            ScratchObject::String("hit".into()),
        ]
    );
}

#[test]
fn contains_bool() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, true.into()),
            c_if(
                ScratchBlock::ListContains(L, true.into()),
                vec![ScratchBlock::ListPush(L, false.into())],
            ),
        ],
        vec![],
    );
    assert_eq!(
        values(&runtime),
        vec![ScratchObject::Bool(true), ScratchObject::Bool(false)]
    );
}

// ---------------------------------------------------------------------------
// ListAsValue
//
// `as_value` joins items with spaces iff (a) any item has length != 1, or
// (b) the list is a bool list (always joined).
// ---------------------------------------------------------------------------

#[test]
fn as_value_empty_list() {
    let runtime = build(
        vec![
            // Push+clear so L is inferred as a number list; then as_value of
            // an empty list must yield "".
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListClear(L),
            ScratchBlock::ListPush(R, "".into()), // seed R as a string list
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(values_of(&runtime, R)[1], ScratchObject::String("".into()));
}

#[test]
fn as_value_single_number() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 42.0.into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("42".into())
    );
}

#[test]
fn as_value_single_char_numbers_join_without_spaces() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
            ScratchBlock::ListPush(L, 3.0.into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("123".into())
    );
}

#[test]
fn as_value_multi_char_numbers_join_with_spaces() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 10.0.into()),
            ScratchBlock::ListPush(L, 20.0.into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("10 20".into())
    );
}

#[test]
fn as_value_negative_numbers_join_with_spaces() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, (-1.0).into()),
            ScratchBlock::ListPush(L, (-2.0).into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("-1 -2".into())
    );
}

#[test]
fn as_value_single_char_strings_join_without_spaces() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, "a".into()),
            ScratchBlock::ListPush(L, "b".into()),
            ScratchBlock::ListPush(L, "c".into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("abc".into())
    );
}

#[test]
fn as_value_multi_char_strings_join_with_spaces() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, "ab".into()),
            ScratchBlock::ListPush(L, "cd".into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("ab cd".into())
    );
}

#[test]
fn as_value_mixed_char_lengths_join_with_spaces() {
    // One item has length > 1, so all items are space-separated.
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
            ScratchBlock::ListPush(L, 30.0.into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("1 2 30".into())
    );
}

#[test]
fn as_value_empty_strings_join_with_spaces() {
    // Empty strings have length 0 ( != 1 ), so space-joining kicks in.
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, "".into()),
            ScratchBlock::ListPush(L, "".into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(values_of(&runtime, R)[1], ScratchObject::String(" ".into()));
}

#[test]
fn as_value_single_empty_string_is_empty() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, "".into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(values_of(&runtime, R)[1], ScratchObject::String("".into()));
}

#[test]
fn as_value_bools_always_join_with_spaces() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, true.into()),
            ScratchBlock::ListPush(L, false.into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("true false".into())
    );
}

#[test]
fn as_value_single_bool() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, true.into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("true".into())
    );
}

#[test]
fn as_value_with_initial_items_only() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![1.0.into(), 2.0.into()],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("12".into())
    );
}

#[test]
fn as_value_mixed_object_list() {
    // Mixed pushes make L an object list; 1.0 stringifies to "1" (len 1),
    // "ab" has length 2, so everything is space-separated.
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, "ab".into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values_of(&runtime, R)[1],
        ScratchObject::String("1 ab".into())
    );
}

// ---------------------------------------------------------------------------
// Combined / integration-style tests
// ---------------------------------------------------------------------------

#[test]
fn push_clear_push_keeps_specialized_type() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, "first".into()),
            ScratchBlock::ListClear(L),
            ScratchBlock::ListPush(L, "second".into()),
            ScratchBlock::ListPush(R, 0.0.into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListLength(L).into()),
        ],
        vec![],
    );
    assert_eq!(
        values(&runtime),
        vec![ScratchObject::String("second".into())]
    );
    assert_eq!(
        values_of(&runtime, R),
        vec![ScratchObject::Number(0.0), ScratchObject::Number(1.0)]
    );
}

#[test]
fn as_value_after_mutation() {
    let runtime = build(
        vec![
            ScratchBlock::ListPush(L, 1.0.into()),
            ScratchBlock::ListPush(L, 2.0.into()),
            ScratchBlock::ListPush(L, 3.0.into()),
            ScratchBlock::ListClear(L),
            ScratchBlock::ListPush(L, 9.0.into()),
            ScratchBlock::ListPush(R, "".into()),
            ScratchBlock::ListPush(R, ScratchBlock::ListAsValue(L).into()),
        ],
        vec![],
    );
    assert_eq!(values_of(&runtime, R)[1], ScratchObject::String("9".into()));
}
