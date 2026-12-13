precision highp float;
uniform vec2 size;
uniform float alpha;
uniform vec3 accent;
uniform vec3 surface;
uniform vec3 raised;
varying vec2 v_coords;

void main() {
    float width = min(size.x, size.y);
    float radius = min(15.0, width * 0.36);
    vec2 p = (v_coords - 0.5) * size;
    vec2 corner = abs(p) - size * 0.5 + radius + 0.5;
    float edge = length(max(corner, 0.0)) + min(max(corner.x, corner.y), 0.0) - radius;
    float fill = 1.0 - smoothstep(-0.55, 0.55, edge);
    float rim = fill - (1.0 - smoothstep(-0.55, 0.55, edge + 1.2));
    vec3 base = mix(surface, raised, 0.30);
    // Keep the opening tile visibly tied to the active accent, rather than
    // reading as a nearly neutral or unrelated dark block.
    base = mix(base, accent, 0.16);
    vec3 color = mix(base, accent, rim * 0.72);
    float opacity = alpha * fill;
    gl_FragColor = vec4(color * opacity, opacity);
}
