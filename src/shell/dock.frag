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
uniform vec2 wallpaper_origin;
uniform vec2 wallpaper_step;
uniform vec2 hovered;
uniform vec2 pressed;
uniform vec3 accent_color;
uniform vec2 launching;
uniform float reduce_motion;
varying vec2 v_coords;

float box(vec2 point, vec2 half_size, float radius) {
    vec2 corner = abs(point) - half_size + vec2(radius);
    return length(max(corner, 0.0)) + min(max(corner.x, corner.y), 0.0) - radius;
}

float aa(float distance_to_edge) {
    return 1.0 - smoothstep(-0.6, 0.6, distance_to_edge);
}

float segment(vec2 point, vec2 from, vec2 to) {
    vec2 ray = to - from;
    return length(point - from - ray * clamp(dot(point - from, ray) / dot(ray, ray), 0.0, 1.0));
}

vec4 over(vec4 backdrop, vec3 color, float coverage) {
    return vec4(color * coverage, coverage) + backdrop * (1.0 - coverage);
}

vec4 app_icon(vec4 color, vec2 point, float index, vec3 highlight) {
    float hover = hovered.y * (1.0 - smoothstep(0.0, 1.0, abs(hovered.x - index)));
    float down = pressed.y * (1.0 - smoothstep(0.0, 1.0, abs(pressed.x - index)));
    float busy = index == 1.0 ? launching.x : index == 2.0 ? launching.y : 0.0;
    vec2 p = point - vec2(23.0 + index * 46.0, 24.0);
    float tile = aa(box(p, vec2(21.0, 20.0), 6.0));
    color = over(color, mix(accent_color, highlight, 0.10), tile * (0.16 * hover + 0.12 * busy + 0.18 * down));
    p.y -= (1.0 - reduce_motion) * (1.5 * down - hover);
    p /= 0.86 * (1.0 - (1.0 - reduce_motion) * (0.09 * down + 0.08 * busy - 0.03 * hover));
    if (index < 0.5) {
        vec2 a = vec2(-15.0, 9.0), b = vec2(-4.0, -9.0);
        vec2 c = vec2(3.0, 1.0), d = vec2(7.0, -5.0), e = vec2(15.0, 9.0);
        float ridge = min(min(segment(p,a,b),segment(p,b,c)), min(segment(p,c,d),segment(p,d,e)));
        color = over(color, accent_color, aa(min(ridge,segment(p,e,a))-1.65));
    } else if (index < 1.5) {
        float screen = box(p, vec2(14.5, 11.0), 4.5);
        float prompt = min(segment(p, vec2(-8.0, -4.0), vec2(-4.0, 0.0)),
                           segment(p, vec2(-4.0, 0.0), vec2(-8.0, 4.0)));
        float cursor = segment(p, vec2(0.5, 4.0), vec2(7.0, 4.0));
        color = over(color, vec3(0.09, 0.19, 0.31), aa(screen));
        float screen_rim = aa(screen - 0.55) - aa(screen + 0.65);
        color = over(color, vec3(0.80, 0.91, 1.0), screen_rim * 0.78);
        color = over(color, vec3(0.97, 0.99, 1.0), aa(min(prompt, cursor) - 1.05));
    } else if (index < 2.5) {
        float tab = box(p - vec2(-5.0, -4.0), vec2(9.5, 7.0), 3.0);
        float body = box(p - vec2(0.0, 2.0), vec2(14.5, 9.0), 3.5);
        color = over(color, vec3(0.53, 0.30, 0.11), aa(min(tab, body)));
        color = over(color, vec3(0.80, 0.56, 0.29), aa(tab + 1.2));
        color = over(color, vec3(0.93, 0.74, 0.47), aa(body + 1.2));
    }
    return color;
}

void main() {
    vec2 point = (v_coords - wallpaper_origin) / wallpaper_step;
    vec3 highlight = texture2D(tex, v_coords).rgb;
    gl_FragColor = alpha * app_icon(vec4(0.0), point, floor(point.x / 46.0), highlight);
}
