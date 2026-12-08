#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlobalBuffer {
    /// The size of the project's coordinate space, in sprite position units.
    pub global_resolution: [f32; 2],
}
