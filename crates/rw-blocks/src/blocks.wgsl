struct View {
    size: vec2<f32>,
    pan: vec2<f32>,
    zoom: f32,
    srgb: u32,
    padding: vec2<f32>,
}

@group(0) @binding(0) var<uniform> view: View;

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
}

@vertex fn vs_main(@location(0) position: vec2<f32>, @location(1) color: vec4<f32>) -> VertexOutput {
    let xy = (position * view.zoom + view.pan) / view.size;
    return VertexOutput(vec4<f32>(2.0 * xy.x - 1.0, 1.0 - 2.0 * xy.y, 0.0, 1.0), color);
}

@fragment fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    if view.srgb == 0u {
        return input.color;
    }
    let rgb = input.color.rgb / max(input.color.a, 0.0001);
    let linear = select(pow((rgb + 0.055) / 1.055, vec3<f32>(2.4)), rgb / 12.92, rgb <= vec3<f32>(0.04045));
    return vec4<f32>(linear * input.color.a, input.color.a);
}
