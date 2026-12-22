struct Camera {
    view_projection: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var base_color: texture_2d<f32>;
@group(1) @binding(1) var base_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) color: vec4<f32>,
           @location(2) uv: vec2<f32>) -> VertexOutput {
    return VertexOutput(camera.view_projection * vec4<f32>(position, 1.0), color, uv);
}

@vertex
fn vs_overlay(@location(0) position: vec3<f32>, @location(1) color: vec4<f32>,
              @location(2) uv: vec2<f32>) -> VertexOutput {
    return VertexOutput(vec4<f32>(position, 1.0), color, uv);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let base = textureSample(base_color, base_sampler, input.uv);
    if base.a < 0.5 {
        discard;
    }
    return vec4<f32>(base.rgb * input.color.rgb, base.a * input.color.a);
}
