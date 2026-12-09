//! Some core, shared types and utilities used across Rash.
//!
//! Split into separate crate to reduce compile times.

mod costumes;
pub use costumes::{CostumeStore, RawCostumeData};
mod rotation;
pub use rotation::{RotationStyle, wrap_direction};
mod profiler;
pub use profiler::Profiler;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct SpriteId(pub i64);

/// The raw VM ID of a costume.
///
/// Not necessarily in any meaningful Scratch-related order,
/// purely used for internal storage and access.
/// If you want to access by-index or by-name, see [`CostumeStore`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(transparent)]
pub struct CostumeId(pub i32);

/// The global state of the VM at runtime.
#[derive(Debug, Clone, Default)]
#[repr(C)]
pub struct RunState {
    #[deprecated = "Use the mouse methods instead"]
    pub mouse: MouseState, // ABI
    pub sprites: Vec<SpriteData>,
    pub profiler: Profiler,
}

impl RunState {
    #[must_use]
    pub fn with_sprites(sprites: Vec<SpriteData>) -> Self {
        Self {
            sprites,
            #[allow(deprecated)]
            mouse: MouseState::default(),
            profiler: Profiler::new(),
        }
    }

    pub fn generate_shader_buffer(&self) -> Vec<ShaderState> {
        self.sprites.iter().map(|n| n.graphics).collect()
    }

    // TODO: Implement Pen trails
    pub fn go_to(&mut self, id: SpriteId, x: f32, y: f32) {
        let state = &mut self.sprites[id.0 as usize];
        state.graphics.x = x;
        state.graphics.y = y;
    }

    // TODO: Implement Pen trails
    pub fn set_x(&mut self, id: SpriteId, x: f32) {
        let state = &mut self.sprites[id.0 as usize];
        state.graphics.x = x;
    }

    // TODO: Implement Pen trails
    pub fn set_y(&mut self, id: SpriteId, y: f32) {
        let state = &mut self.sprites[id.0 as usize];
        state.graphics.y = y;
    }

    // TODO: Implement Pen trails
    pub fn change_x(&mut self, id: SpriteId, x: f32) {
        let state = &mut self.sprites[id.0 as usize];
        state.graphics.x += x;
    }

    // TODO: Implement Pen trails
    pub fn change_y(&mut self, id: SpriteId, y: f32) {
        let state = &mut self.sprites[id.0 as usize];
        state.graphics.y += y;
    }

    pub fn set_direction(&mut self, id: SpriteId, direction: f32) {
        if !direction.is_finite() {
            return;
        }
        let state = &mut self.sprites[id.0 as usize];
        state.graphics.direction = wrap_direction(direction);
    }

    // TODO: Implement Pen trails
    pub fn move_steps(&mut self, id: SpriteId, steps: f32) {
        let state = &mut self.sprites[id.0 as usize].graphics;
        let radians = state.direction.to_radians();
        state.x += steps * radians.sin();
        state.y += steps * radians.cos();
    }

    // TODO: "When clicked" events
    #[allow(deprecated)]
    pub fn on_left_click(&mut self, pressed: bool) {
        self.mouse.clicked = pressed;
    }

    #[inline]
    #[allow(deprecated)]
    pub fn mouse_down(&self) -> bool {
        self.mouse.clicked
    }

    #[allow(deprecated)]
    pub fn set_mouse_position(&mut self, x: f32, y: f32) {
        self.mouse.x = x;
        self.mouse.y = y;
    }

    #[inline]
    #[allow(deprecated)]
    pub fn get_mouse_position(&self) -> (f32, f32) {
        (self.mouse.x, self.mouse.y)
    }
}

#[derive(Debug, Clone, Default)]
#[repr(C)]
pub struct MouseState {
    pub x: f32,        // ABI
    pub y: f32,        // ABI
    pub clicked: bool, // ABI
}

const _E: () = {
    assert!(std::mem::size_of::<ShaderState>() == 16 * 4);
};

// WARNING: If you change this, update the shader-side definition too in
// `crates/rash_render/src/shader.wgsl` as well as any field accesses in
// `crates/rash_vm/src/compiler/mod.rs`
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShaderState {
    pub x: f32,
    pub y: f32,
    pub texture_width: f32,
    pub texture_height: f32,

    pub size: f32,
    pub current_costume: CostumeId,
    pub center_x: f32,
    pub center_y: f32,

    pub shown: i32,
    /// The sprite's direction in degrees, wrapped to `[-180, 180]`.
    ///
    /// Only write the result of [`wrap_direction`] to this field, otherwise the shader will misbehave.
    pub direction: f32,
    /// The sprite's [`RotationStyle`], stored as its `i32` discriminant.
    pub rotation_style: i32,
    /// Ignored, just do `[0; _]`
    pub padding: [i32; 5],
}

impl Default for ShaderState {
    fn default() -> Self {
        Self {
            x: 36.0,
            y: 28.0,
            size: 100.0,
            current_costume: CostumeId(0),
            texture_width: 100.0,
            texture_height: 100.0,
            center_x: 0.0,
            center_y: 0.0,
            shown: 1,
            direction: 90.0,
            rotation_style: RotationStyle::AllAround as i32,
            padding: [0; _],
        }
    }
}

/// The global state of each sprite at runtime.
#[derive(Clone, Debug, Default)]
#[repr(C)]
pub struct SpriteData {
    pub graphics: ShaderState, // ABI
}

/// Info of a sprite loaded from disk.
///
/// The difference between this and [`ShaderState`]/[`RunState`]
/// is that some info in that is computed at runtime
/// while this is loaded straight from disk.
#[derive(Debug, Clone, Copy)]
pub struct SpriteLoadData {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub costume: CostumeId,
    pub shown: bool,
    pub direction: f64,
    pub rotation_style: RotationStyle,
}
