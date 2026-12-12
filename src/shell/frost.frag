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
uniform vec3 accent_color;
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
    const vec3 luminance_weights = vec3(0.2126, 0.7152, 0.0722);
    float luminance = dot(blurred, luminance_weights);
    vec3 material = mix(blurred, vec3(luminance), 0.55);
    material = mix(vec3(0.03), vec3(0.54), material) + daylight * 0.44;
    float transmission = 0.30;
    float crown = 1.0 - smoothstep(0.0, min(112.0, panel_size.y), point.y);
    float shoulder = crown * (1.0 - 0.68 * point.x / max(panel_size.x, 1.0));
    if (full_quality > 0.5) {
        vec3 backdrop = mix(blurred, vec3(luminance), 0.10);
        vec3 dark_glass = vec3(0.014) + backdrop * 0.90;
        vec3 light_glass = mix(vec3(0.64), vec3(0.98), backdrop);
        material = mix(dark_glass, light_glass, daylight);
        // Directional light follows the panel, independent of wallpaper motion.
        material = mix(material, accent_color, 0.046 + 0.13 * shoulder);
        material = mix(material, vec3(1.0), 0.085 * crown * crown);
        float lit_luma = dot(material, luminance_weights);
        material *= mix(0.34 / max(0.34, lit_luma), 1.0, daylight);
        transmission = 0.84;
    }
    vec3 color = mix(surface_color, material, transmission);
    vec3 edge_color = mix(vec3(1.0), vec3(0.28), daylight);
    float edge_strength = mix(0.10, 0.16 + 0.25 * shoulder, full_quality);
    color = mix(color, edge_color, rim * edge_strength);
    float opacity = alpha * coverage;
    gl_FragColor = vec4(color * opacity, opacity);
}
