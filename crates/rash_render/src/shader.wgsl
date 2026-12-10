// WARNING: If you change this,
// update the shader-side definition too in
// `crates/rash_core/src/lib.rs`
struct Sprite {
    pos: vec2<f32>,
    texture_size: vec2<f32>,
    size: f32,
    costume_id: u32,
    center_pos: vec2<f32>,

    shown: u32,
    direction: f32,
    rotation_style: u32,
    // Padding
    p1: u32,
    p2: u32,
    p3: u32,
    p4: u32,
    p5: u32,
}

struct Global {
    global_resolution: vec2<f32>,
}

const DEG_TO_RAD: f32 = 3.141592653589793 / 180.0;

@group(0) @binding(0) var<storage, read> sprite_state: array<Sprite>;
@group(0) @binding(1) var<uniform> global_state: Global;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// ============================================================
// VERTEX SHADER
// ============================================================

@vertex
fn vs_main(
    @builtin(vertex_index) in_vertex_index: u32,
) -> VertexOutput {
    var out: VertexOutput;

    var local_positions: array<vec2<f32>, 4> = array<vec2<f32>, 4>(
        vec2<f32>(-1.0, -1.0), // Bottom-left
        vec2<f32>( 1.0, -1.0), // Bottom-right
        vec2<f32>(-1.0,  1.0), // Top-left
        vec2<f32>( 1.0,  1.0)  // Top-right
    );

    let quad_position = local_positions[in_vertex_index % 4];
    out.uv = (quad_position + 1.0) / 2.0;
    out.uv.y = 1.0 - out.uv.y;

    let global_resolution = global_state.global_resolution;

    let sprite: Sprite = sprite_state[in_vertex_index / 4];
    let half_texture = sprite.texture_size * 0.5;
    let center_offset = vec2<f32>(
        -(sprite.center_pos.x - half_texture.x),
        sprite.center_pos.y - half_texture.y
    );
    let local_position: vec2<f32> = (quad_position * half_texture) + center_offset;

    var angle = 0.0;
    var flip = 1.0;
    if (sprite.rotation_style == 0u) {
        // All around: rotate clockwise by (direction - 90) degrees.
        angle = (sprite.direction - 90.0) * DEG_TO_RAD;
    } else if (sprite.rotation_style == 1u && sprite.direction < 0.0) {
        // Left-right: never rotate, but mirror when facing left.
        flip = -1.0;
    }

    let cos_a = cos(angle);
    let sin_a = sin(angle);
    let rotated_position = vec2<f32>(
        local_position.x * cos_a + local_position.y * sin_a,
        -local_position.x * sin_a + local_position.y * cos_a
    );
    let flipped_position = vec2<f32>(rotated_position.x * flip, rotated_position.y);

    let world_position: vec2<f32> = (
        (flipped_position * (sprite.size / 100.0))
        + (sprite.pos * 2.0)
    ) / global_resolution;

    out.clip_position = vec4<f32>(world_position, 0.0, 1.0);
    return out;
}

// ============================================================
// FRAGMENT SHADER
// ============================================================

@group(1) @binding(0)
var t_diffuse: texture_2d<f32>;
@group(1) @binding(1)
var s_diffuse: sampler;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(t_diffuse, s_diffuse, in.uv);
    return color; // replace_with(gamma)
}

fn id_to_color(id: u32) -> vec3<f32> {
    let step_size = 0.25;
    let steps_len = u32(1.0 / step_size) + 1;
    let normalized_id = id % 65u;

    let blue = step_size * f32(normalized_id % steps_len);
    let green = step_size * f32((normalized_id / steps_len) % steps_len);
    let red = step_size * f32((normalized_id / (steps_len * steps_len)) % steps_len);
    return vec3<f32>(red, green, blue);
}
