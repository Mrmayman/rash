use crate::{
    ListId, ScratchObject,
    compiler::ScratchBlock,
    runtime::{ProjectBuilder, Runtime, Script, SpriteBuilder},
};
use rash_core::RunState;

const L: ListId = ListId(0);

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

fn values(runtime: &Runtime) -> Vec<ScratchObject> {
    let list = runtime.get_list(L);
    (&list).into_iter().cloned().collect()
}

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
