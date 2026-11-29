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
uniform vec2 direction;
uniform vec2 texel;
varying vec2 v_coords;

vec4 sample_clamped(vec2 uv) {
    return texture2D(tex, clamp(uv, 0.5 * texel, vec2(1.0) - 0.5 * texel));
}

vec3 pair(float distance) {
    return sample_clamped(v_coords - distance * direction).rgb
         + sample_clamped(v_coords + distance * direction).rgb;
}

void main() {
    vec3 color;
    if (direction.x == 0.0 && direction.y == 0.0) {
        // Take four samples across the larger downsampling footprint.
        vec2 offset = 2.0 * texel;
        color = 0.25 * (sample_clamped(v_coords + offset).rgb
                      + sample_clamped(v_coords - offset).rgb
                      + sample_clamped(v_coords + vec2(offset.x, -offset.y)).rgb
                      + sample_clamped(v_coords + vec2(-offset.x, offset.y)).rgb);
    } else {
        // A 17-tap Gaussian, with adjacent taps combined by linear filtering.
        color = sample_clamped(v_coords).rgb * 0.103153;
        color += pair(1.476580) * 0.191011;
        color += pair(3.445530) * 0.140429;
        color += pair(5.414899) * 0.080715;
        color += pair(7.384912) * 0.036269;
    }
    gl_FragColor = vec4(color, 1.0) * alpha;
}
