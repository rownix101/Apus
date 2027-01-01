@group(0) @binding(0) var pixels: texture_2d<f32>;

@group(0) @binding(1) var linear_sampler: sampler;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32, @location(0) dst: vec4f, @location(1) src: vec4f) -> Vertex {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    return Vertex(vec4f(dst.xy + corner * dst.zw, 0., 1.), src.xy + corner * src.zw);
}

@fragment
fn fragment(v: Vertex) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(pixels));
    let color = textureSample(pixels, linear_sampler, v.uv / size);
    // Kitty filters against transparent black outside the image. Emulate
    // clamp-to-border without requiring an optional device feature.
    let edge = clamp(min(v.uv, size - v.uv) + .5, vec2f(0.), vec2f(1.));
    return color * (edge.x * edge.y);
}
