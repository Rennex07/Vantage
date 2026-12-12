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
uniform float panel_width;
uniform vec3 surface_color;
uniform vec2 hovered;
uniform vec2 pressed;
uniform vec3 accent_color;
uniform float full_quality;
uniform vec2 launching;
uniform float solid;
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

vec3 blur_wallpaper(vec2 center) {
    vec2 d = 16.0 * wallpaper_step;
    vec2 farther = 29.0 * wallpaper_step;
    vec3 sum = texture2D(tex, center).rgb * 4.0;
    sum += texture2D(tex, center + vec2(d.x, 0.0)).rgb * 2.0;
    sum += texture2D(tex, center - vec2(d.x, 0.0)).rgb * 2.0;
    sum += texture2D(tex, center + vec2(0.0, d.y)).rgb * 2.0;
    sum += texture2D(tex, center - vec2(0.0, d.y)).rgb * 2.0;
    sum += texture2D(tex, center + d).rgb;
    sum += texture2D(tex, center - d).rgb;
    sum += texture2D(tex, center + vec2(d.x, -d.y)).rgb;
    sum += texture2D(tex, center + vec2(-d.x, d.y)).rgb;
    sum += texture2D(tex, center + vec2(farther.x, 0.0)).rgb;
    sum += texture2D(tex, center - vec2(farther.x, 0.0)).rgb;
    sum += texture2D(tex, center + vec2(0.0, farther.y)).rgb;
    sum += texture2D(tex, center - vec2(0.0, farther.y)).rgb;
    return sum / 20.0;
}

vec4 over(vec4 backdrop, vec3 color, float coverage) {
    return vec4(color * coverage, coverage) + backdrop * (1.0 - coverage);
}

vec4 app_icon(vec4 color, vec2 point, float index, vec3 highlight) {
    float hover = hovered.y * (1.0 - smoothstep(0.0, 1.0, abs(hovered.x - index)));
    float down = pressed.y * (1.0 - smoothstep(0.0, 1.0, abs(pressed.x - index)));
    float busy = index < 0.5 ? launching.x : index < 1.5 ? launching.y : 0.0;
    vec3 accent = index < 0.5 ? vec3(0.15, 0.31, 0.49) : vec3(0.53, 0.30, 0.11);
    vec2 p = point - vec2(42.0 + index * 62.0, 35.0 + (1.0 - reduce_motion) * (-4.0 * hover + 3.5 * down));
    p /= 1.0 - (1.0 - reduce_motion) * (0.14 * down + 0.12 * busy - 0.09 * hover);
    float tile = box(p, vec2(24.0, 22.0), 16.0);
    float tile_coverage = aa(tile);
    color = over(color, mix(accent_color, highlight, 0.18), tile_coverage * (0.20 * hover + 0.12 * busy));
    color = over(color, accent_color, tile_coverage * down * 0.26);

    if (index < 0.5) {
        float screen = box(p, vec2(14.5, 11.0), 4.5);
        float prompt = min(segment(p, vec2(-8.0, -4.0), vec2(-4.0, 0.0)),
                           segment(p, vec2(-4.0, 0.0), vec2(-8.0, 4.0)));
        float cursor = segment(p, vec2(0.5, 4.0), vec2(7.0, 4.0));
        color = over(color, vec3(0.09, 0.19, 0.31), aa(screen));
        float screen_rim = aa(screen - 0.55) - aa(screen + 0.65);
        color = over(color, vec3(0.80, 0.91, 1.0), screen_rim * 0.78);
        color = over(color, vec3(0.97, 0.99, 1.0), aa(min(prompt, cursor) - 1.05));
    } else if (index < 1.5) {
        float tab = box(p - vec2(-5.0, -4.0), vec2(9.5, 7.0), 3.0);
        float body = box(p - vec2(0.0, 2.0), vec2(14.5, 9.0), 3.5);
        color = over(color, accent, aa(min(tab, body)));
        color = over(color, vec3(0.80, 0.56, 0.29), aa(tab + 1.2));
        color = over(color, vec3(0.93, 0.74, 0.47), aa(body + 1.2));
    } else if (42.0 + index * 62.0 > panel_width - 50.0) {
        float plate = length(p) - 13.0;
        float rim = aa(plate) - aa(plate + 1.0);
        color = over(color, vec3(0.09, 0.19, 0.31), aa(plate) * 0.70);
        color = over(color, vec3(0.84, 0.94, 1.0), rim * 0.75);
        float cross = min(segment(p, vec2(-5.0, 0.0), vec2(5.0, 0.0)),
                          segment(p, vec2(0.0, -5.0), vec2(0.0, 5.0)));
        color = over(color, vec3(1.0), aa(cross - 0.9));
    }
    float marker = box(point - vec2(42.0 + index * 62.0, 60.0), vec2(4.5, 1.2), 1.0);
    return over(color, accent_color, aa(marker) * max(hover * 0.56, busy));
}

void main() {
    vec2 point = (v_coords - wallpaper_origin) / wallpaper_step;
    vec2 local = point - vec2(panel_width * 0.5, 36.0);

    float spine = panel_width * 0.5 - 34.0;
    vec2 radial = local - vec2(clamp(local.x, -spine, spine), 0.0);
    float panel = length(radial) - 30.0;
    float shape = aa(panel);
    float shadow = (1.0 - smoothstep(0.0, 5.0, panel)) * 0.20;
    if (panel >= 0.6) {
        gl_FragColor = vec4(0.0, 0.0, 0.0, alpha * shadow);
        return;
    }

    float light_surface = step(0.5, dot(surface_color, vec3(0.2126, 0.7152, 0.0722)));
    float crown = 1.0 - smoothstep(4.0, 42.0, point.y);
    float focus = hovered.y * (1.0 - smoothstep(0.0, 66.0, abs(point.x - 42.0 - hovered.x * 62.0)));
    vec4 dock;
    if (solid > 0.5) {
        dock = vec4(surface_color, 1.0);
    } else {
        vec3 wallpaper = blur_wallpaper(v_coords);
        float luminance = dot(wallpaper, vec3(0.2126, 0.7152, 0.0722));
        vec3 frost = mix(wallpaper, vec3(luminance), 0.75);
        vec3 material = mix(surface_color, frost, 0.23);
        float opacity = 0.92;
        if (full_quality > 0.5) {
            vec3 tinted = mix(wallpaper, accent_color, 0.16);
            material = mix(surface_color, tinted, mix(0.64, 0.32, light_surface));
            material = mix(material, vec3(1.0), 0.12 * crown * crown);
            opacity = 0.86;
        }
        dock = vec4(material * opacity, opacity);
    }

    float outline = aa(panel) - aa(panel + 1.0);
    vec3 highlight = vec3(1.0 - light_surface);
    float glass = full_quality * (1.0 - solid);
    dock = over(dock, accent_color, focus * (0.10 + 0.16 * crown) * glass);
    dock = over(dock, highlight, outline * (0.16 + glass * (0.26 * crown + 0.18 * focus)));
    dock = app_icon(dock, point, max(0.0, floor((point.x - 11.0) / 62.0)), highlight);
    dock *= shape;
    gl_FragColor = alpha * vec4(dock.rgb, dock.a + (1.0 - shape) * shadow);
}
