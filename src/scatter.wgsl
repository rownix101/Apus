// Sparse, disjoint grid writes. Use scalar members to keep the record stride
// at 12 bytes (one destination index plus an 8-byte cell).
struct Patch {
    index: u32,
    a: u32,
    b: u32,
}
struct Batch {
    count: u32,
    patches: array<Patch>,
}
@group(0) @binding(0) var<storage, read> batch: Batch;
@group(0) @binding(1) var<storage, read_write> cells: array<vec2u>;

@compute @workgroup_size(64)
fn scatter(@builtin(global_invocation_id) id: vec3u) {
    if id.x < batch.count {
        let p = batch.patches[id.x];
        cells[p.index] = vec2u(p.a, p.b);
    }
}
