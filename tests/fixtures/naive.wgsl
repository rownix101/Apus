@group(0) @binding(0) var<storage,read> jobs: array<vec4u>;
@group(0) @binding(1) var<storage,read> edges: array<vec4f>;
@group(0) @binding(2) var<storage,read_write> atlas: array<f32>;

// Nonzero winding rule, four subpixel rows and four columns.
@compute @workgroup_size(8,8)
fn raster(@builtin(global_invocation_id) p:vec3u){
    if p.x>=20u || p.y>=22u {return;}
    let job=jobs[p.z];
    let xs=f32(p.x)+vec4f(.125,.375,.625,.875);
    var coverage=0.;
    for(var row=0u;row<4u;row++){
        let y=f32(p.y)+(f32(row)+.5)*.25;
        var winding=vec4i(0);
        for(var i=job.y;i<job.z;i++){
            let e=edges[i];
            if (e.y>y)!=(e.w>y) {
                let x=e.x+(y-e.y)*(e.z-e.x)/(e.w-e.y);
                winding+=select(vec4i(0),vec4i(select(-1,1,e.w>e.y)),xs<vec4f(x));
            }
        }
        coverage+=dot(select(vec4f(0),vec4f(1),winding!=vec4i(0)),vec4f(.0625));
    }
    atlas[job.x*440u+p.y*20u+p.x]=coverage;
}
