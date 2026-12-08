use rash_vm::{
    ScratchBlock,
    error::{RashError, Trace},
};

use crate::{CompileContext, Sb3Error, Sb3ErrorKind, error::ErrExt, get, json::Block};

pub fn c_if(b: &Block, ctx: &mut CompileContext<'_>) -> Result<ScratchBlock, Sb3Error> {
    const F: &str = "control::c_if";
    let condition = get::object(b, ctx, "CONDITION").trace(F)?;
    let compiled_blocks = get::substack(b, ctx, "SUBSTACK").trace(F)?;
    Ok(ScratchBlock::ControlIf(condition, compiled_blocks))
}

pub fn c_if_else(b: &Block, ctx: &mut CompileContext<'_>) -> Result<ScratchBlock, Sb3Error> {
    const F: &str = "control::c_if_else";

    let condition = get::object(b, ctx, "CONDITION").trace(F)?;
    let blocks_then = get::substack(b, ctx, "SUBSTACK").trace(F)?;
    let blocks_else = get::substack(b, ctx, "SUBSTACK2").trace(F)?;

    Ok(ScratchBlock::ControlIfElse(
        condition,
        blocks_then,
        blocks_else,
    ))
}

pub fn repeat(b: &Block, ctx: &mut CompileContext<'_>) -> Result<ScratchBlock, Sb3Error> {
    const F: &str = "control::repeat";
    let times = get::object(b, ctx, "TIMES").trace(F)?;
    let blocks = get::substack(b, ctx, "SUBSTACK").trace(F)?;

    Ok(ScratchBlock::ControlRepeat(times, blocks))
}

pub fn repeat_until(b: &Block, ctx: &mut CompileContext<'_>) -> Result<ScratchBlock, Sb3Error> {
    const F: &str = "control::repeat_until";
    let condition = get::object(b, ctx, "CONDITION").trace(F)?;
    let blocks = get::substack(b, ctx, "SUBSTACK").trace(F)?;

    Ok(ScratchBlock::ControlRepeatUntil(condition, blocks))
}

pub fn forever(b: &Block, ctx: &mut CompileContext<'_>) -> Result<ScratchBlock, Sb3Error> {
    let blocks = get::substack(b, ctx, "SUBSTACK").trace("control::forever")?;
    Ok(ScratchBlock::ControlForever(blocks))
}

pub fn stop(b: &Block) -> Result<ScratchBlock, RashError<Sb3ErrorKind>> {
    const F: &str = "control::stop";
    let stop_option = b
        .fields
        .stop_option
        .as_deref()
        .ok_or(RashError::field_not_found("b.fields.STOP_OPTION"))
        .trace(F)?;
    let option = stop_option
        .first()
        .ok_or(RashError::field_not_found("b.fields.STOP_OPTION[0]"))
        .trace(F)?;
    let s = option.as_str();

    if s == Some("this script") {
        Ok(ScratchBlock::ControlStopThisScript)
    } else if s == Some("all") {
        println!("TODO: Stop all");
        Ok(ScratchBlock::OpAdd(0.0.into(), 0.0.into()))
    } else if s == Some("other scripts in sprite") {
        println!("TODO: Stop other scripts in sprite");
        Ok(ScratchBlock::OpAdd(0.0.into(), 0.0.into()))
    } else {
        unreachable!();
    }
}
