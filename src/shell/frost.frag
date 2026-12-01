#version 100
//_DEFINES_

#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif

precision highp float;
uniform float alpha;
uniform vec2 panel_origin;
uniform vec2 output_size;
uniform vec2 panel_size;
uniform vec2 blur_texel;
uniform float corner_radius;
uniform vec3 surface_color;
uniform float daylight;
uniform float full_quality;
varying vec2 v_coords;

vec4 sample_blur(vec2 uv) {
    return texture2D(tex, clamp(uv, 0.5 * blur_texel, vec2(1.0) - 0.5 * blur_texel));
}

void main() {
    vec2 point = (v_coords - panel_origin) * output_size;
    float radius = min(corner_radius, 0.5 * min(panel_size.x, panel_size.y));
    vec2 corner = abs(point - panel_size * 0.5) - panel_size * 0.5 + radius;
    float edge = length(max(corner, 0.0)) + min(max(corner.x, corner.y), 0.0) - radius;
    float coverage = 1.0 - smoothstep(-0.7, 0.5, edge);
    float rim = coverage - (1.0 - smoothstep(-0.7, 0.5, edge + 1.0));
    vec3 blurred = sample_blur(v_coords).rgb;
    float luminance = dot(blurred, vec3(0.2126, 0.7152, 0.0722));
    vec3 material = mix(blurred, vec3(luminance), 0.75);
    float transmission = mix(0.36 / (1.0 + 6.0 * luminance * luminance), 0.22, daylight);
    // Full exposes more of the backdrop; Balanced uses a quieter material
    // in addition to its lower-resolution blur buffer.
    transmission *= mix(0.70, 1.0, full_quality);
    vec3 color = mix(surface_color, material, transmission);
    vec3 edge_color = mix(vec3(1.0), vec3(0.28), daylight);
    float edge_strength = mix(0.10, 0.14, full_quality);
    color = mix(color, edge_color, rim * edge_strength);
    float opacity = alpha * coverage;
    gl_FragColor = vec4(color * opacity, opacity);
}
