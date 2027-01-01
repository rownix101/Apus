// Four header records followed by one or two grids of packed cells.
@group(0) @binding(0) var<storage, read> cells: array<vec2u>;
@group(0) @binding(1) var<storage, read> atlas: array<u32>;
@group(0) @binding(2) var<storage, read> colors: array<u32>;
override cell_width: u32 = 10u;
override cell_height: u32 = 22u;
override naive_atlas: bool = false;

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) origin: vec2i,
    @location(1) @interpolate(flat) fill: u32,
    @location(2) centered: vec2f,
}

@vertex
fn vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) offset: u32) -> VertexOutput {
    let triangle = array<vec2f, 3>(vec2f(-1, -1), vec2f(3, -1), vec2f(-1, 3));
    var origin = vec2i(i32(offset & 65535u), i32(offset >> 16u));
    let v = triangle[i % 3u];
    if i >= 12u {
        let dimensions = (i - 12u) / 3u;
        let extent = vec2i(i32(dimensions & 4095u), i32(dimensions >> 12u));
        return VertexOutput(vec4f(v, 0, 1), extent, offset | 0x80000000u, v * vec2f(extent) * .5);
    } else if i >= 9u {
        origin = vec2i(i32(offset >> 17u), i32(offset & 131071u) - 65536);
    } else if i >= 6u {
        origin = vec2i(i32(offset) - 65536, 0);
    }
    let fill = select(0u, offset | 0x1000000u, i >= 3u && i < 6u);
    return VertexOutput(vec4f(v, 0, 1), origin, fill, vec2f(0.));
}

fn rgb(n: u32) -> vec3f {
    return vec3f((vec3u(n) >> vec3u(16, 8, 0)) & vec3u(255)) / 255.;
}

// Two true colours, three flag bits and the 13-bit atlas ID in 8 bytes.
fn shade(cell: vec2u, local: vec2u) -> vec3f {
    let slot = (cell.x >> 24u) | ((cell.y >> 16u) & 0x1f00u);
    let flags = cell.y >> 29u;
    let x = local.x + (flags & 1u) * cell_width;
    if slot < arrayLength(&colors) && colors[slot] != 0u {
        let width = select(cell_width * 2u, cell_width, (colors[slot] >> 31u) != 0u);
        let pixel = unpack4x8unorm(colors[(colors[slot] & 0x7fffffffu) + local.y * width + x]);
        if ((flags & 2u) != 0u && local.y == cell_height * 19u / 22u) ||
            ((flags & 4u) != 0u && local.y == cell_height / 2u) {
            return rgb(cell.x);
        }
        return pixel.rgb + rgb(cell.y) * (1. - pixel.a);
    }
    let stride = ((2u * cell_width + 3u) / 4u) * 4u;
    let pixel = (slot * cell_height + local.y) * stride + x;
    var a: f32;
    if naive_atlas {
        a = bitcast<f32>(atlas[pixel]);
    } else {
        let samples = (atlas[pixel / 4u] >> ((pixel % 4u) * 8u)) & 255u;
        a = f32(samples) * .0625;
    }
    if slot == 0u && (flags & 1u) != 0u {
        let margin = min(local, vec2u(cell_width, cell_height) - local - 1u);
        let inset = vec2u(max(1u, cell_width / 6u), cell_height / 5u);
        a = select(0., 1., all(margin >= inset) && any(margin == inset));
    }
    if (flags & 2u) != 0u && local.y == cell_height * 19u / 22u { a = 1.; }
    if (flags & 4u) != 0u && local.y == cell_height / 2u { a = 1.; }
    return mix(rgb(cell.y), rgb(cell.x), a);
}

@fragment
fn fragment(input: VertexOutput) -> @location(0) vec4f {
    let pos = input.position.xy - vec2f(input.origin);
    let header = cells[0];
    let motion = cells[2];
    let cursor = cells[3];
    let p = vec2u(pos.xy) + vec2u(0u, motion.x);
    let size = vec2u(cell_width, cell_height);
    let grid = p / size;
    let local = p % size;
    var color = rgb(cells[1].x);
    if input.fill != 0u {
        color = rgb(input.fill);
    } else if grid.x < header.x && u32(pos.y) < header.y * size.y {
        let ring = (motion.y & 0x80000000u) != 0u;
        let cached = (motion.y & 0x40000000u) != 0u;
        let rows = header.y + select(0u, 1u, ring && !cached);
        // A direct draw looks up the rotated physical row. The retained
        // texture is already in that order, so only invert it for the cursor.
        let head = motion.y & 65535u;
        let shifted = grid.y + select(head, 0u, cached);
        let row = select(shifted, shifted - rows, ring && shifted >= rows);
        let logical = select(grid.y, select(row - head, row + rows - head, row < head), cached);

        let index = 4u + row * header.x + grid.x;
        let page_base = cells[1].y >> 1u;
        let cell = cells[index + page_base];
        color = shade(cell, local);
        let fade = (motion.y >> 16u) & 16383u;
        if fade != 0u {
            let previous = cells[index + header.x * rows - page_base];
            color = mix(color, shade(previous, local), f32(fade) / 16383.);
        }

        // Pixel coverage keeps subpixel cursor movement smooth and text sharp.
        let d = vec2f(vec2u(p.x, logical * size.y + local.y)) - bitcast<vec2f>(cursor);
        let coverage = clamp(min(d + 1., vec2f(2., f32(cell_height)) - d), vec2f(0.), vec2f(1.));
        if cursor.x != 0xffffffffu {
            color = mix(color, rgb(cell.x), coverage.x * coverage.y);
        }
    }
    if (cells[1].y & 1u) != 0u {
        color = select(pow((color + .055) / 1.055, vec3f(2.4)), color / 12.92, color <= vec3f(.04045));
    }
    var alpha = select(1., .16, (input.fill & 0x2000000u) != 0u);
    if (input.fill & 0x80000000u) != 0u {
        // Restrict |x|³ + |y|³ = r³ to each corner. On straight edges
        // one component is zero, keeping the tangent and curvature continuous.
        let half_size = .5 * vec2f(input.origin);
        let r = min(f32((input.fill >> 24u) & 31u), min(half_size.x, half_size.y));
        let q = max(abs(input.centered) - (half_size - r), vec2f(0.));
        let squared = q * q;
        // Normalize by the gradient for a one-pixel antialiased contour.
        let distance = (dot(q, squared) - r*r*r) / max(3. * length(squared), 1e-6);
        alpha = clamp(.5 - distance, 0., 1.);
    } else if (input.fill & 0x4000000u) != 0u {
        let y = f32((u32(input.position.y) - (input.fill >> 27u)) & 3u);
        let center = 1.5 + 1.1 * sin(input.position.x * 0.785398);
        alpha = clamp(1.25 - abs(y - center), 0., 1.);
    }
    return vec4f(color, alpha);
}
