// Bean material: StandardMaterial lighting, but the base colour, roughness and
// reflectance come from a palette indexed by the instance's `MeshTag`, so every
// bean shares one material and the beans batch into few draws.
#import bevy_pbr::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_functions,
    forward_io::{VertexOutput, FragmentOutput},
}

struct BeanPalette {
    // Two entries per tag: (linear rgb, roughness), then (reflectance, 0, 0, 0).
    data: array<vec4<f32>, 320>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> palette: BeanPalette;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let tag = min(mesh_functions::get_tag(in.instance_index), 159u);
    let a = palette.data[tag * 2u];
    let b = palette.data[tag * 2u + 1u];
    pbr_input.material.base_color = vec4<f32>(a.xyz, 1.0);
    pbr_input.material.perceptual_roughness = a.w;
    pbr_input.material.reflectance = vec3<f32>(b.x);
    pbr_input.material.base_color = alpha_discard(pbr_input.material, pbr_input.material.base_color);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
