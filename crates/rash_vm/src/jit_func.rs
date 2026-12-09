#![doc = include_str!("../../../docs/JIT_SIGNATURE.md")]

use cranelift::codegen::{
    ir::{
        AbiParam, Signature, Value,
        types::{I8, I64},
    },
    isa::CallConv,
};
use rash_core::{RunState, SpriteData};

use crate::{
    ScratchObject,
    runtime::{JumpId, ScratchThread, SpawnableScripts},
};

// NOTE: if you ever add local variables
// (and subsequently add a pointer to the buffer here),
// remember to update `rash_loader_sb3::ProjectLoader::load_original_var_values`

pub type JitFunction = unsafe extern "C" fn(
    JumpId,
    *mut Vec<i64>, // Stack repeat
    *const ScratchObject,
    *const SpawnableScripts,
    *mut RunState,
    u8, // Is screen refresh (1/0)
    *mut Option<Box<ScratchThread>>,
    *mut SpriteData,
) -> JumpId;

/// See [`crate::jit_func`] docs for more info.
pub struct JitArgs {
    pub jump_id: Value,
    pub loop_stack_ptr: Value,
    pub args_ptr: Value,
    pub script_ptr: Value,
    pub runstate_ptr: Value,
    pub is_called_by_pausable: Value,
    pub child_thread_ptr: Value,
    pub sprite_data: Value,
}

impl JitArgs {
    pub fn new(args: &[Value]) -> Self {
        Self {
            jump_id: args[0],
            loop_stack_ptr: args[1],
            args_ptr: args[2],
            script_ptr: args[3],
            runstate_ptr: args[4],
            is_called_by_pausable: args[5],
            child_thread_ptr: args[6],
            sprite_data: args[7],
        }
    }

    pub fn get_signature(call_conv: CallConv) -> Signature {
        let mut sig = Signature::new(call_conv);
        let i64 = AbiParam::new(I64);
        sig.params.extend([
            i64,               // Jump ID
            i64,               // Repeat Stack
            i64,               // Args pointer
            i64,               // SpawnableScripts
            i64,               // RunState
            AbiParam::new(I8), // Is Screen Refresh?
            i64,               // Child Thread (*mut Option<Box<ScratchThread>>)
            i64,               // SpriteData
        ]);
        sig.returns.push(AbiParam::new(I64));
        sig
    }
}
