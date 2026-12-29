@group(0) @binding(0) var<storage,read> jobs: array<vec4u>;
@group(0) @binding(1) var<storage,read> edges: array<vec4f>;
@group(0) @binding(2) var<storage,read_write> atlas: array<u32>;

// One workgroup per glyph scanline. Only edges crossing this pixel row
// can contribute to the winding number at any of its four sample heights.
const CAP: u32 = 128u;
var<workgroup> selected: array<vec4f, CAP>;
var<workgroup> count: atomic<u32>;
var<workgroup> coverage: array<u32, 80>;

@compute @workgroup_size(20,4)
fn raster(@builtin(num_workgroups) groups: vec3u,
          @builtin(workgroup_id) group: vec3u,
          @builtin(local_invocation_id) p: vec3u,
          @builtin(local_invocation_index) lane: u32) {
    let job = jobs[group.z];
    let top = f32(group.y);
    for (var i = job.y + lane; i < job.z; i += 80u) {
        let e = edges[i];
        if min(e.y,e.w) <= top + .875 && max(e.y,e.w) > top + .125 {
            let slot = atomicAdd(&count, 1u);
            if slot < CAP { selected[slot] = e; }
        }
    }
    workgroupBarrier();

    // Very complex outlines use the original unbounded edge list.
    let n = atomicLoad(&count);
    let xs = f32(group.x * 20u + p.x) + vec4f(.125,.375,.625,.875);
    let y = top + (f32(p.y) + .5) * .25;
    var winding = vec4i(0);
    for (var i = 0u; i < select(n,job.z-job.y,n>CAP); i++) {
        var e:vec4f;
        if n > CAP { e = edges[job.y+i]; } else { e = selected[i]; }
        if (e.y>y)!=(e.w>y) {
            let x=e.x+(y-e.y)*(e.z-e.x)/(e.w-e.y);
            winding+=select(vec4i(0),vec4i(select(-1,1,e.w>e.y)),xs<vec4f(x));
        }
    }
    coverage[lane] = dot(select(vec4u(0),vec4u(1),winding!=vec4i(0)),vec4u(1));
    workgroupBarrier();
    // Each pixel has 0..16 covered samples. Pack four exact counts per word.
    // Each workgroup covers up to 20 pixels of a double-width glyph.
    let stride = select(5u, job.w, job.w != 0u);
    let column = group.x * 5u + lane;
    if lane < 5u && column < stride {
        var packed = 0u;
        for (var i = 0u; i < 4u; i++) {
            let x = lane * 4u + i;
            let samples = coverage[x] + coverage[x+20u] + coverage[x+40u] + coverage[x+60u];
            packed |= samples << (i * 8u);
        }
        atlas[(job.x * groups.y + group.y) * stride + column] = packed;
    }
}
