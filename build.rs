use std::{env, fs, path::Path, process::Command};
const SHADERS: &[(&str, &str)] = &[
    ("dock", "src/shell/dock.frag"),
    ("frost", "src/shell/frost.frag"),
    ("gaussian", "src/shell/gaussian.frag"),
    ("launch", "src/shell/launch.frag"),
    ("wallpaper", "src/wallpaper.frag"),
    ("wallpaper-light", "src/wallpaper-light.frag"),
];
fn normalize(source: &str) -> String {
    source
        .lines()
        .filter(|line| {
            let line = line.trim();
            !line.starts_with("#version")
                && !line.starts_with("//_DEFINES_")
                && !line.starts_with("#if")
                && !line.starts_with("#extension")
                && !line.starts_with("#else")
                && !line.starts_with("#endif")
                && !line.starts_with("uniform samplerExternalOES")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .replace("v_coords", "clarion_v_coords")
}
fn translate(source: &str) -> String {
    let mut body = String::new();
    let mut slots = 0usize;
    let mut samplers = 0usize;
    for line in source.lines() {
        let t = line.trim();
        if t.starts_with("precision ") || t.starts_with("varying ") {
            continue;
        }
        if let Some(declaration) = t.strip_prefix("uniform ") {
            let mut words = declaration.trim_end_matches(';').split_whitespace();
            let ty = words.next().expect("uniform type");
            let name = words.next().expect("uniform name");
            assert!(words.next().is_none(), "unsupported uniform declaration");
            if ty == "sampler2D" {
                body.push_str(&format!(
                    "layout(set=0,binding={samplers}) uniform sampler2D {name};\n"
                ));
                samplers += 1;
                continue;
            }
            let suffix = match ty {
                "float" => ".x",
                "vec2" => ".xy",
                "vec3" => ".xyz",
                "vec4" => "",
                _ => panic!("unsupported uniform type {ty}"),
            };
            body.push_str(&format!("#define {name} (u.data[{slots}]{suffix})\n"));
            slots += 1;
        } else {
            body.push_str(line);
            body.push('\n');
        }
    }
    format!(
        "#version 450\nlayout(std140,set=0,binding={}) uniform Data {{ vec4 data[{}]; }} u;\nlayout(location=0) in vec2 clarion_v_coords;\nlayout(location=0) out vec4 clarion_out;\n#define gl_FragColor clarion_out\n#define texture2D texture\n{body}",
        samplers.max(2),
        slots.max(1)
    )
}
fn main() {
    if !cfg!(feature = "native-vulkan") {
        return;
    }
    println!("cargo:rerun-if-env-changed=GLSLC");
    let out = env::var_os("OUT_DIR").expect("OUT_DIR");
    let out = Path::new(&out);
    let compiler = env::var_os("GLSLC").unwrap_or_else(|| "glslc".into());
    for (name, path) in SHADERS {
        println!("cargo:rerun-if-changed={path}");
        let source = normalize(&fs::read_to_string(path).expect("read shell shader"));
        fs::write(out.join(format!("{name}.source")), &source).expect("write shader interface");
        let translated = out.join(format!("{name}.frag"));
        fs::write(&translated, translate(&source)).expect("write Vulkan GLSL");
        let status = Command::new(&compiler)
            .args(["--target-env=vulkan1.2", "-fshader-stage=frag", "-o"])
            .arg(out.join(format!("{name}.spv")))
            .arg(&translated)
            .status()
            .expect("glslc is required to build Vantage's Vulkan shaders");
        assert!(status.success(), "Vulkan shader failed: {path}");
    }
}
