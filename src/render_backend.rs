//! Native Vulkan rendering and the original Vantage material shader interface.
use ash::vk;
use smithay::{
    backend::renderer::{
        Frame, Texture,
        gles::{Uniform, UniformName},
    },
    utils::{Buffer, Physical, Rectangle, Size, Transform},
};
use smithay_renderer_vulkan::custom_shader::Program;
pub use smithay_renderer_vulkan::{
    NativeError as SceneError, NativeFrame as SceneFrame, NativeFramebuffer as SceneTarget,
    NativeRenderer as SceneRenderer, VulkanTexture as SceneTexture,
};
use std::{collections::HashMap, sync::Arc};
pub type TextureProgram = Arc<Program>;
pub type PixelProgram = Arc<Program>;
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
    fn compile_custom_texture_shader(
        &mut self,
        source: &str,
        uniforms: &[UniformName<'_>],
    ) -> Result<TextureProgram, SceneError>;
    fn compile_custom_pixel_shader(
        &mut self,
        source: &str,
        uniforms: &[UniformName<'_>],
    ) -> Result<PixelProgram, SceneError>;
}
impl RendererShaderExt for SceneRenderer {
    fn compile_custom_texture_shader(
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
    fn compile_custom_pixel_shader(
        &mut self,
        source: &str,
        uniforms: &[UniformName<'_>],
    ) -> Result<PixelProgram, SceneError> {
        self.compile_custom_texture_shader(source, uniforms)
    }
}
pub trait FrameShaderExt {
    fn render_shell_texture(
        &mut self,
        texture: &SceneTexture,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque: &[Rectangle<i32, Physical>],
        transform: Transform,
        alpha: f32,
        program: Option<&TextureProgram>,
        uniforms: &[Uniform<'_>],
    ) -> Result<(), SceneError>;
    fn render_shell_pixel(
        &mut self,
        program: &PixelProgram,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        size: Size<i32, Buffer>,
        damage: Option<&[Rectangle<i32, Physical>]>,
        alpha: f32,
        uniforms: &[Uniform<'_>],
    ) -> Result<(), SceneError>;
}
fn normalized(src: Rectangle<f64, Buffer>, size: Size<i32, Buffer>) -> Rectangle<f64, Buffer> {
    let (w, h) = (f64::from(size.w), f64::from(size.h));
    Rectangle::new(
        (src.loc.x / w, src.loc.y / h).into(),
        (src.size.w / w, src.size.h / h).into(),
    )
}
impl FrameShaderExt for SceneFrame<'_> {
    fn render_shell_texture(
        &mut self,
        texture: &SceneTexture,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        opaque: &[Rectangle<i32, Physical>],
        transform: Transform,
        alpha: f32,
        program: Option<&TextureProgram>,
        uniforms: &[Uniform<'_>],
    ) -> Result<(), SceneError> {
        let Some(program) = program else {
            return Frame::render_texture_from_to(
                self, texture, src, dst, damage, opaque, transform, alpha,
            );
        };
        if transform != Transform::Normal {
            return Err(SceneError::Other(
                "unsupported transformed shell material".into(),
            ));
        }
        if src.size.is_empty() || texture.size().is_empty() {
            return Ok(());
        }
        let textures = HashMap::from([("tex".to_owned(), texture.clone())]);
        let mut values: Vec<_> = uniforms.iter().map(Uniform::to_owned).collect();
        values.push(Uniform::new("alpha", alpha));
        self.draw_animation_shader(
            program,
            &textures,
            &values,
            normalized(src, texture.size()),
            dst,
            damage,
        )
    }
    fn render_shell_pixel(
        &mut self,
        program: &PixelProgram,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        size: Size<i32, Buffer>,
        damage: Option<&[Rectangle<i32, Physical>]>,
        alpha: f32,
        uniforms: &[Uniform<'_>],
    ) -> Result<(), SceneError> {
        if size.is_empty() {
            return Ok(());
        }
        let mut values: Vec<_> = uniforms.iter().map(Uniform::to_owned).collect();
        values.push(Uniform::new("alpha", alpha));
        values.push(Uniform::new("size", (size.w as f32, size.h as f32)));
        let all = [Rectangle::from_size(dst.size)];
        self.draw_animation_shader(
            program,
            &HashMap::new(),
            &values,
            normalized(src, size),
            dst,
            damage.unwrap_or(&all),
        )
    }
}
pub fn finish_offscreen(frame: SceneFrame<'_>) -> Result<(), SceneError> {
    frame
        .finish()?
        .wait()
        .map_err(|e| SceneError::Other(e.to_string()))
}
#[cfg(test)]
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
