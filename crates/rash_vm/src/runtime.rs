use std::{collections::HashMap, fmt::Debug, sync::Arc};

use cranelift::codegen::CompiledCode;
use ecow::EcoString;
use memmap2::Mmap;

use crate::{
    ListId, Ptr,
    compile_fn::{compile, prepare_buffer},
    compiler::{FuncMap, ScratchBlock, WillRefresh},
    config::print_blocks,
    data_types::ScratchObject,
    effects::{Effects, VarTypeChecked, VariableWrite},
    gapvec::GapVec,
    jit_func::JitFunction,
    lists::{ScratchList, ScratchListDummy},
};
use rash_core::{CostumeStore, RunState, SpriteId, SpriteLoadData};

#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct JumpId(i64);

impl JumpId {
    const DONE: Self = Self(-1);

    pub fn is_done(self) -> bool {
        self == Self::DONE
    }
}

impl Debug for JumpId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_done() {
            write!(f, "JumpId(finished)")
        } else {
            f.debug_tuple("JumpId").field(&self.0).finish()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct CustomBlockId(pub usize);

#[derive(Clone)]
pub enum MaybeCompiled {
    ToCompile(Script),
    Compiled(ScratchThread),
}

#[derive(Clone)]
pub struct CustomBlock {
    pub script: MaybeCompiled,
    pub is_screen_refresh: bool,
    pub num_args: usize,
}

#[derive(Clone)]
pub struct Script {
    pub blocks: Vec<ScratchBlock>,
    pub kind: ScriptKind,
}

impl Script {
    #[must_use]
    pub fn new_green_flag(blocks: Vec<ScratchBlock>) -> Script {
        Self {
            blocks,
            kind: ScriptKind::GreenFlag,
        }
    }

    #[must_use]
    pub fn new_custom_block(
        blocks: Vec<ScratchBlock>,
        num_args: usize,
        id: CustomBlockId,
        is_screen_refresh: bool,
    ) -> Script {
        Self {
            blocks,
            kind: ScriptKind::CustomBlock {
                id,
                num_args,
                is_screen_refresh,
            },
        }
    }

    fn insert_refreshes(&mut self) {
        if !self.kind.is_screen_refresh() {
            return;
        }

        for block in &mut self.blocks {
            block.walk_mut(
                &mut |b| match b {
                    ScratchBlock::ControlRepeat(_, blocks)
                    | ScratchBlock::ControlRepeatUntil(_, blocks)
                    | ScratchBlock::ControlForever(blocks) => {
                        let mut trigger = false;
                        for block in blocks.iter_mut() {
                            if let WillRefresh::DefinitelyDirect | WillRefresh::Indirect =
                                block.could_trigger_refresh()
                            {
                                trigger = true;
                                break;
                            }
                        }
                        if trigger && !matches!(blocks.last(), Some(ScratchBlock::ScreenRefresh)) {
                            blocks.push(ScratchBlock::ScreenRefresh);
                        }
                    }
                    _ => {}
                },
                false,
            );
        }
    }
}

#[derive(Clone, Copy)]
pub enum ScriptKind {
    GreenFlag,
    CustomBlock {
        id: CustomBlockId,
        num_args: usize,
        is_screen_refresh: bool,
    },
}

impl ScriptKind {
    #[must_use]
    pub fn is_screen_refresh(&self) -> bool {
        match self {
            ScriptKind::GreenFlag => true,
            ScriptKind::CustomBlock {
                is_screen_refresh, ..
            } => *is_screen_refresh,
        }
    }
}

#[derive(Clone, Default)]
pub struct SpriteBuilder {
    scripts: Scripts,
    static_strings: Vec<EcoString>,
}

impl SpriteBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_script(&mut self, mut script: Script) {
        script.insert_refreshes();

        let num_args = match script.kind {
            ScriptKind::GreenFlag => 0,
            ScriptKind::CustomBlock { num_args, .. } => num_args,
        };
        match script.kind {
            ScriptKind::GreenFlag => {
                self.scripts.green_flags.push(script);
            }
            ScriptKind::CustomBlock {
                id,
                is_screen_refresh,
                ..
            } => {
                self.scripts.custom_blocks.insert(
                    id.0,
                    CustomBlock {
                        // Delaying this till later for intelligent analysis
                        script: MaybeCompiled::ToCompile(script),
                        is_screen_refresh,
                        num_args,
                    },
                );
            }
        }
    }
}

#[derive(Default)]
pub struct ProjectBuilder {
    pub(crate) runtime: Runtime,
    pub original_values: HashMap<Ptr, ScratchObject>,
    pub original_lists: HashMap<ListId, Vec<ScratchObject>>,
}

impl Clone for ProjectBuilder {
    fn clone(&self) -> Self {
        Self {
            // Cloning here is fine because the unsafe
            // structures in runtime (like ScratchThread)
            // haven't been initialized yet
            runtime: self.runtime.clone_private(),
            original_values: self.original_values.clone(),
            original_lists: self.original_lists.clone(),
        }
    }
}

impl ProjectBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn next_sprite_id(&self) -> SpriteId {
        SpriteId(self.runtime.sprite_order.len() as i64)
    }

    pub fn add_sprite(&mut self, sprite: SpriteBuilder) {
        let id = self.next_sprite_id();
        self.runtime.sprite_order.push(id);
        self.runtime.static_strings.extend(sprite.static_strings);

        let this = &mut self.runtime.scripts;
        this.green_flags.extend(
            sprite
                .scripts
                .green_flags
                .into_iter()
                .map(|s| (id, MaybeCompiled::ToCompile(s))),
        );
        sprite
            .scripts
            .custom_blocks
            .inline_map(|s| (id, s))
            .push_to_regular_vec(&mut this.custom_blocks);
    }

    pub fn set_sprite_order(&mut self, order: Vec<SpriteId>) {
        self.runtime.sprite_order = order;
    }

    pub fn set_costumes(&mut self, costumes: CostumeStore) {
        self.runtime.costumes = costumes;
    }

    // This is where all your magic happens :D
    #[must_use]
    pub fn build(mut self) -> Runtime {
        let analysis = self.analyze();

        self.runtime.memory = (0..analysis.var_buf_len)
            .into_iter()
            .map(|n| {
                self.original_values
                    .get(&Ptr(n))
                    .cloned()
                    .unwrap_or(ScratchObject::Number(0.0))
            })
            .collect();

        let (l1, l2) = (0..analysis.list_buf_len)
            .into_iter()
            .map(|n| {
                let id = ListId(n);
                let mut ty = analysis.list_types.get(&id).copied().unwrap_or_default();
                // TODO: find a way to get back the optimization without sacrificing correctness
                //
                // Auto string -> number normalization in list is turning empty values into "0" not ""
                //
                // This is a bug that I don't know how to fix performantly, so let's disable
                // the optimization for now.
                ty.ty = VarTypeChecked::Object;
                let items = self.original_lists.remove(&id).unwrap_or_default();
                let ld = match ty.ty {
                    VarTypeChecked::Number => ScratchListDummy::from_objects::<f64>(&items),
                    VarTypeChecked::Bool => ScratchListDummy::from_objects::<bool>(&items),
                    VarTypeChecked::String => ScratchListDummy::from_objects::<EcoString>(&items),
                    VarTypeChecked::Object => {
                        ScratchListDummy::from_objects::<ScratchObject>(&items)
                    }
                };
                (ty, ld)
            })
            .unzip::<_, _, Vec<_>, Vec<_>>();

        self.runtime.lists = l2.into_boxed_slice();
        self.runtime.lists_ty = l1.into_boxed_slice();

        // Global types are safe to assume: they're invariants over a
        // variable's initial value and every write to it.
        let global_var_type = |ptr: Ptr| analysis.var_types.get(&ptr).copied().unwrap_or_default();

        for (sprite_id, script) in &mut self.runtime.scripts.custom_blocks {
            let MaybeCompiled::ToCompile(scr) = &script.script else {
                continue;
            };
            let ScriptKind::CustomBlock { id, .. } = &scr.kind else {
                debug_assert!(
                    false,
                    "non-custom block script found in self.runtime.custom_blocks!"
                );
                continue;
            };
            let a = analysis.custom_blocks.get(id);

            if print_blocks() {
                println!();
                for block in &scr.blocks {
                    println!("{}", block.format(0));
                }
                println!();
            }

            // Compiling custom blocks at last moment
            // so that we get the most data for analysis
            let (thread, static_strings) = compile(
                &scr.blocks,
                &self.runtime.memory,
                &self.runtime.lists,
                &self.runtime.lists_ty,
                *sprite_id,
                script.num_args,
                scr.kind.is_screen_refresh(),
                &|id| {
                    analysis
                        .custom_blocks
                        .get(&id)
                        .map_or(Effects::unknown(), |n| n.effects.clone())
                },
                &|ptr| {
                    let global = global_var_type(ptr);
                    a.filter(|a| !a.call_site.at_site.is_unknown)
                        .and_then(|a| a.call_site.at_site.writes.get(&ptr).copied())
                        .map(|site| global.refine(site))
                        .unwrap_or(global)
                },
                a.map(|n| n.call_site.arguments.as_slice())
                    .unwrap_or_default(),
            );

            script.script = MaybeCompiled::Compiled(thread);
            self.runtime.static_strings.extend(static_strings);
        }

        for (sprite_id, script) in &mut self.runtime.scripts.green_flags {
            let MaybeCompiled::ToCompile(scr) = script else {
                continue;
            };
            let ScriptKind::GreenFlag = &scr.kind else {
                debug_assert!(
                    false,
                    "non-green flag script found in self.runtime.green_flags!"
                );
                continue;
            };

            if print_blocks() {
                println!();
                for block in &scr.blocks {
                    println!("{}", block.format(0));
                }
                println!();
            }

            let (thread, static_strings) = compile(
                &scr.blocks,
                &self.runtime.memory,
                &self.runtime.lists,
                &self.runtime.lists_ty,
                *sprite_id,
                0,
                true,
                &|id| {
                    analysis
                        .custom_blocks
                        .get(&id)
                        .map_or(Effects::unknown(), |n| n.effects.clone())
                },
                // The global type is an invariant, so it holds even across
                // concurrent threads.
                &global_var_type,
                &[],
            );

            *script = MaybeCompiled::Compiled(thread);
            self.runtime.static_strings.extend(static_strings);
        }

        self.runtime.init();
        self.runtime
    }

    pub fn set_init_state(&mut self, state_map: HashMap<SpriteId, SpriteLoadData>) {
        self.runtime.sprite_load_info = state_map;
    }
}

#[derive(Default)]
pub struct Runtime {
    pub sprite_order: Vec<SpriteId>,
    threads: Vec<ScratchThread>,
    pub(crate) scripts: SpawnableScripts,

    pub costumes: CostumeStore,

    pub sprite_load_info: HashMap<SpriteId, SpriteLoadData>,
    static_strings: Vec<EcoString>,
    memory: Box<[ScratchObject]>,
    lists: Box<[ScratchListDummy]>,
    lists_ty: Box<[VariableWrite]>,
}

impl Drop for Runtime {
    fn drop(&mut self) {
        // The list headers are type-erased; reconstruct each typed list so
        // its elements and buffer are released.
        for (list, &ty) in self.lists.iter().zip(self.lists_ty.iter()) {
            unsafe {
                match ty.ty {
                    VarTypeChecked::Number => list.dealloc::<f64>(),
                    VarTypeChecked::Bool => list.dealloc::<bool>(),
                    VarTypeChecked::String => list.dealloc::<EcoString>(),
                    VarTypeChecked::Object => list.dealloc::<ScratchObject>(),
                }
            }
        }
    }
}

impl Runtime {
    pub fn init(&mut self) {
        // We currently only support 64-bit platforms
        // (may change in the future if we add a Bytecode VM)
        assert_eq!(std::mem::size_of::<usize>(), 8);

        let mut green_flags = Vec::new();
        std::mem::swap(&mut self.scripts.green_flags, &mut green_flags);
        for flag in green_flags {
            let MaybeCompiled::Compiled(script) = flag.1 else {
                continue;
            };
            self.threads.push(script);
        }
    }

    pub fn update(&mut self, state: &mut RunState) -> bool {
        self.sort();

        let mut ended_threads = Vec::new();

        for (i, thread) in self.threads.iter_mut().enumerate() {
            // Safety: Many invariants are checked by the runtime
            let has_ended = unsafe { thread.tick(&self.scripts, state) };
            if has_ended {
                ended_threads.push(i);
            }
        }

        ended_threads.sort_by_key(|&i| std::cmp::Reverse(i));
        for thread in ended_threads {
            self.threads.remove(thread);
        }

        self.threads.is_empty()
    }

    fn sort(&mut self) {
        self.threads.sort_by_key(|thread| {
            self.sprite_order
                .iter()
                .rposition(|&id| id == thread.sprite_id)
        });
    }

    /// Private, unsafe cloning implementation.
    ///
    /// Our runtime holds on to pointers and other unsafe stuff,
    /// wouldn't want to clone *that* in public.
    ///
    /// Do not call after [`ProjectBuilder::build`] has been called.
    /// Before that, it's safe.
    fn clone_private(&self) -> Self {
        Self {
            sprite_order: self.sprite_order.clone(),
            threads: self.threads.clone(),
            scripts: self.scripts.clone(),
            costumes: self.costumes.clone(),
            sprite_load_info: self.sprite_load_info.clone(),
            static_strings: self.static_strings.clone(),
            memory: self.memory.clone(),
            lists: self
                .lists
                .iter()
                .map(|n| unsafe { n.clone_unsafe() })
                .collect(),
            lists_ty: self.lists_ty.clone(),
        }
    }

    pub fn num_lists(&self) -> usize {
        self.lists.len()
    }

    /// The variable memory slots, in `Ptr` order.
    pub fn get_memory(&self) -> &[ScratchObject] {
        &self.memory
    }

    pub fn get_list(&self, id: ListId) -> ScratchList<ScratchObject> {
        let list = &self.lists[id.0];
        unsafe {
            match self.lists_ty[id.0].ty {
                VarTypeChecked::Number => list.to_objects::<f64>(),
                VarTypeChecked::Bool => list.to_objects::<bool>(),
                VarTypeChecked::String => list.to_objects::<EcoString>(),
                VarTypeChecked::Object => list.to_objects::<ScratchObject>(),
            }
        }
    }
}

#[derive(Default, Clone)]
pub(crate) struct SpawnableScripts {
    pub green_flags: Vec<(SpriteId, MaybeCompiled)>,
    pub custom_blocks: Vec<(SpriteId, CustomBlock)>,
    // If you add more here, make sure to update analysis passes too
}

#[derive(Default, Clone)]
pub struct Scripts {
    pub green_flags: Vec<Script>,
    pub custom_blocks: GapVec<CustomBlock>,
}

#[derive(Clone)]
pub struct ScratchThread {
    sprite_id: SpriteId,
    is_screen_refresh: bool,
    arguments: Vec<ScratchObject>,

    stack_repeat: Vec<i64>,
    jumped_point: JumpId,
    child_thread: Option<Box<ScratchThread>>,

    buffer: Arc<Mmap>,
    // Used by `callbacks::custom_block::call_no_screen_refresh`
    pub(crate) func: JitFunction,
}

impl Debug for ScratchThread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScratchThread")
            .field("sprite_id", &self.sprite_id)
            .field("is_screen_refresh", &self.is_screen_refresh)
            .field("arguments", &self.arguments)
            .field("stack_repeat", &self.stack_repeat)
            .field("jumped_point", &self.jumped_point)
            .field("child_thread", &self.child_thread)
            .finish_non_exhaustive()
    }
}

impl ScratchThread {
    #[must_use]
    pub fn spawn(&self, is_screen_refresh: bool, arguments: Vec<ScratchObject>) -> Self {
        // Non-standard clone behaviour for use
        // when spawning new threads.
        Self {
            buffer: self.buffer.clone(),
            stack_repeat: Vec::new(),
            func: self.func,
            jumped_point: JumpId::default(),
            sprite_id: self.sprite_id,
            is_screen_refresh,
            child_thread: None,
            arguments,
        }
    }

    #[must_use]
    pub fn new(
        code: &CompiledCode,
        func_map: &FuncMap,
        sprite_id: SpriteId,
        is_screen_refresh: bool,
    ) -> Self {
        let buf = code.code_buffer();

        let mut buffer = memmap2::MmapOptions::new()
            .len(buf.len())
            .map_anon()
            .unwrap();

        buffer.copy_from_slice(buf);

        prepare_buffer(code, &buffer, func_map);

        let buffer = buffer.make_exec().unwrap();

        // Safety:
        // If the cranelift compiler is working properly (I hope!)
        // then this should be safe, as it is a valid function.
        let func: JitFunction = unsafe { std::mem::transmute(buffer.as_ptr()) };

        Self {
            buffer: buffer.into(),
            stack_repeat: Vec::new(),
            func,
            jumped_point: JumpId::default(),
            sprite_id,
            is_screen_refresh,
            child_thread: None,
            arguments: Vec::new(),
        }
    }

    /// Returns true if the thread has finished.
    ///
    /// # Safety
    /// This is highly unsafe because you're running
    /// arbitrary machine code made by a kinda buggy compiler.
    ///
    /// This should be safe **as long as**:
    /// - Number of custom-block arguments (when compiling)
    ///   matches number of arguments when running (failing to do so
    ///   may result in panics or undefined behaviour).
    /// - There hopefully aren't any compiler bugs
    ///   creating broken code
    pub(crate) unsafe fn tick(&mut self, scripts: &SpawnableScripts, state: &mut RunState) -> bool {
        let h = state.profiler.start("thread");
        if self.jumped_point.is_done() {
            return true;
        }

        // If the parent (current) thread paused while
        // running a child thread which also paused,
        // then tick the child thread instead until it ends,
        if let Some(thread) = &mut self.child_thread {
            let child_ended = unsafe { thread.tick(scripts, state) };
            if child_ended {
                self.child_thread = None;
            } else {
                return false;
            }
        }

        let state_raw = &raw mut *state;
        let sprite_state = state
            .sprites
            .get_mut(self.sprite_id.0 as usize)
            .map(|n| &raw mut *n)
            .unwrap_or_default();
        let result = unsafe {
            (self.func)(
                self.jumped_point,
                &raw mut self.stack_repeat,
                self.arguments.as_ptr(),
                scripts,
                state_raw,
                u8::from(self.is_screen_refresh),
                &raw mut self.child_thread,
                sprite_state,
            )
        };
        self.jumped_point = result;
        state.profiler.stop(h);

        result.is_done()
    }
}
