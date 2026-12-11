//! Shared shell shader interface for the native Vulkan and EGL/GLES builds.
#[cfg(feature = "native-vulkan")]
use ash::vk;
#[cfg(feature = "native-vulkan")]
use smithay::backend::renderer::Texture;
use smithay::{
    backend::renderer::{
        Frame,
        gles::{Uniform, UniformName},
    },
    utils::{Buffer, Physical, Rectangle, Size},
};
#[cfg(feature = "native-vulkan")]
use smithay_renderer_vulkan::custom_shader::Program;
#[cfg(feature = "native-vulkan")]
pub use smithay_renderer_vulkan::{
    NativeError as SceneError, NativeFramebuffer as SceneTarget, NativeRenderer as SceneRenderer,
    VulkanTexture as SceneTexture,
};
#[cfg(feature = "native-vulkan")]
use std::{collections::HashMap, sync::Arc};
#[cfg(not(feature = "native-vulkan"))]
mod gles;
#[cfg(not(feature = "native-vulkan"))]
pub use gles::renderer_name;
#[cfg(not(feature = "native-vulkan"))]
pub use gles::{
    PixelProgram, SceneError, SceneRenderer, SceneTarget, SceneTexture, TextureProgram,
};

#[cfg(feature = "native-vulkan")]
pub type SceneFrame<'frame, 'buffer> = smithay_renderer_vulkan::NativeFrame<'frame>;
#[cfg(not(feature = "native-vulkan"))]
pub type SceneFrame<'frame, 'buffer> = smithay::backend::renderer::gles::GlesFrame<'frame, 'buffer>;
#[cfg(feature = "native-vulkan")]
pub type TextureProgram = Arc<Program>;
#[cfg(feature = "native-vulkan")]
pub type PixelProgram = Arc<Program>;

pub struct ShaderParameters<'a, 'uniform, Program = TextureProgram> {
    pub program: &'a Program,
    pub alpha: f32,
    pub uniforms: &'a [Uniform<'uniform>],
}

#[cfg(feature = "native-vulkan")]
fn artifacts(source: &str) -> Result<(&'static str, &'static [u8]), SceneError> {
    macro_rules! shader {
        ($file:literal, $name:literal) => {
            if source == include_str!($file) {
                return Ok((
                    include_str!(concat!(env!("OUT_DIR"), "/", $name, ".source")),
                    include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".spv")),
                ));
            }
        };
    }
    shader!("shell/dock.frag", "dock");
    shader!("shell/frost.frag", "frost");
    shader!("shell/gaussian.frag", "gaussian");
    shader!("shell/launch.frag", "launch");
    shader!("wallpaper.frag", "wallpaper");
    shader!("wallpaper-light.frag", "wallpaper-light");
    Err(SceneError::Other("unknown built-in shell shader".into()))
}
pub trait RendererShaderExt {
    fn compile_shell_texture(
        &mut self,
        source: &str,
        uniforms: &[UniformName<'_>],
    ) -> Result<TextureProgram, SceneError>;
    fn compile_shell_pixel(
        &mut self,
        source: &str,
        uniforms: &[UniformName<'_>],
    ) -> Result<PixelProgram, SceneError>;
}
#[cfg(feature = "native-vulkan")]
impl RendererShaderExt for SceneRenderer {
    fn compile_shell_texture(
        &mut self,
        source: &str,
        _: &[UniformName<'_>],
    ) -> Result<TextureProgram, SceneError> {
        let (interface, spirv) = artifacts(source)?;
        let context = self
            .vulkan()
            .ctx
            .as_ref()
            .cloned()
            .ok_or_else(|| SceneError::Other("Vulkan device unavailable".into()))?;
        let program = Program::from_shell_spirv(context, interface, spirv)
            .map_err(|e| SceneError::Other(e.to_string()))?;
        for format in [vk::Format::R8G8B8A8_UNORM, vk::Format::B8G8R8A8_UNORM] {
            program
                .prepare_format(format)
                .map_err(|e| SceneError::Other(e.to_string()))?;
        }
        Ok(program)
    }
    fn compile_shell_pixel(
        &mut self,
        source: &str,
        uniforms: &[UniformName<'_>],
    ) -> Result<PixelProgram, SceneError> {
        self.compile_shell_texture(source, uniforms)
    }
}
pub trait FrameShaderExt {
    fn render_shell_texture(
        &mut self,
        texture: &SceneTexture,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        shader: ShaderParameters<'_, '_>,
    ) -> Result<(), SceneError>;
    fn render_shell_pixel(
        &mut self,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        size: Size<i32, Buffer>,
        damage: Option<&[Rectangle<i32, Physical>]>,
        shader: ShaderParameters<'_, '_, PixelProgram>,
    ) -> Result<(), SceneError>;
}
#[cfg(feature = "native-vulkan")]
fn normalized(src: Rectangle<f64, Buffer>, size: Size<i32, Buffer>) -> Rectangle<f64, Buffer> {
    let (w, h) = (f64::from(size.w), f64::from(size.h));
    Rectangle::new(
        (src.loc.x / w, src.loc.y / h).into(),
        (src.size.w / w, src.size.h / h).into(),
    )
}
#[cfg(feature = "native-vulkan")]
impl FrameShaderExt for SceneFrame<'_, '_> {
    fn render_shell_texture(
        &mut self,
        texture: &SceneTexture,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        shader: ShaderParameters<'_, '_>,
    ) -> Result<(), SceneError> {
        if src.size.is_empty() || texture.size().is_empty() {
            return Ok(());
        }
        let textures = HashMap::from([("tex".to_owned(), texture.clone())]);
        let mut values: Vec<_> = shader.uniforms.iter().map(Uniform::to_owned).collect();
        values.push(Uniform::new("alpha", shader.alpha));
        self.draw_animation_shader(
            shader.program,
            &textures,
            &values,
            normalized(src, texture.size()),
            dst,
            damage,
        )
    }
    fn render_shell_pixel(
        &mut self,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        size: Size<i32, Buffer>,
        damage: Option<&[Rectangle<i32, Physical>]>,
        shader: ShaderParameters<'_, '_, PixelProgram>,
    ) -> Result<(), SceneError> {
        if size.is_empty() {
            return Ok(());
        }
        let mut values: Vec<_> = shader.uniforms.iter().map(Uniform::to_owned).collect();
        values.push(Uniform::new("alpha", shader.alpha));
        values.push(Uniform::new("size", (size.w as f32, size.h as f32)));
        let all = [Rectangle::from_size(dst.size)];
        self.draw_animation_shader(
            shader.program,
            &HashMap::new(),
            &values,
            normalized(src, size),
            dst,
            damage.unwrap_or(&all),
        )
    }
}
pub fn finish_offscreen(frame: SceneFrame<'_, '_>) -> Result<(), SceneError> {
    let completion = frame.finish()?;
    #[cfg(feature = "native-vulkan")]
    completion
        .wait()
        .map_err(|error| SceneError::Other(error.to_string()))?;
    #[cfg(not(feature = "native-vulkan"))]
    drop(completion);
    Ok(())
}

pub fn is_retryable(error: &SceneError) -> bool {
    #[cfg(feature = "native-vulkan")]
    {
        error.is_busy()
    }
    #[cfg(not(feature = "native-vulkan"))]
    {
        let _ = error;
        false
    }
}

pub fn render_device_id(renderer: &SceneRenderer) -> Option<libc::dev_t> {
    #[cfg(feature = "native-vulkan")]
    {
        renderer
            .vulkan()
            .ctx
            .as_ref()?
            .drm_render_device_id()
            .ok()?
    }
    #[cfg(not(feature = "native-vulkan"))]
    smithay::backend::egl::EGLDevice::device_for_display(renderer.egl_context().display())
        .and_then(|device| device.try_get_render_node())
        .ok()
        .flatten()
        .map(|node| node.dev_id())
}

#[cfg(all(test, feature = "native-vulkan"))]
mod tests {
    use super::*;
    #[test]
    fn cropped_uvs_are_normalized() {
        let uv = normalized(
            Rectangle::new((20.0, 10.0).into(), (100.0, 50.0).into()),
            (200, 100).into(),
        );
        assert_eq!(uv.loc.x, 0.1);
        assert_eq!(uv.loc.y, 0.1);
        assert_eq!(uv.size.w, 0.5);
        assert_eq!(uv.size.h, 0.5);
    }
    #[test]
    fn all_shell_materials_are_precompiled() {
        for source in [
            include_str!("shell/dock.frag"),
            include_str!("shell/frost.frag"),
            include_str!("shell/gaussian.frag"),
            include_str!("shell/launch.frag"),
            include_str!("wallpaper.frag"),
            include_str!("wallpaper-light.frag"),
        ] {
            let (interface, code) = artifacts(source).unwrap();
            smithay_renderer_vulkan::custom_shader::validate_shell_spirv(interface, code).unwrap();
            assert_eq!(&code[..4], &0x0723_0203u32.to_le_bytes());
        }
    }
}
