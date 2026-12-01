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
varying vec2 v_coords;
uniform vec3 palette_tint;
uniform float palette_strength;
void main() {
    vec3 source = texture2D(tex,v_coords).rgb;
    vec3 weights = vec3(0.2126,0.7152,0.0722);
    float luminance = dot(source,weights);
    vec3 tint = palette_tint / max(dot(palette_tint,weights),0.01);
    vec3 toned = clamp(luminance * mix(tint,vec3(1.0),smoothstep(0.55,1.0,luminance)*0.55),0.0,1.0);
    gl_FragColor=vec4(mix(source,toned,palette_strength)*alpha,alpha);
}
