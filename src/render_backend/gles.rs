use std::ffi::CStr;

use smithay::{
    backend::renderer::gles::{UniformName, ffi},
    utils::{Buffer, Physical, Rectangle, Size, Transform},
};

use super::{FrameShaderExt, RendererShaderExt, SceneFrame, ShaderParameters};

pub use smithay::backend::renderer::gles::{
    GlesError as SceneError, GlesPixelProgram as PixelProgram, GlesRenderer as SceneRenderer,
    GlesTarget as SceneTarget, GlesTexProgram as TextureProgram, GlesTexture as SceneTexture,
};

pub fn renderer_name(renderer: &mut SceneRenderer) -> Result<String, SceneError> {
    renderer.with_context(|gl| {
        // GL_RENDERER is owned by the active context and is NUL terminated.
        let name = unsafe { gl.GetString(ffi::RENDERER) };
        if name.is_null() {
            "unknown GLES renderer".to_owned()
        } else {
            unsafe { CStr::from_ptr(name.cast()) }
                .to_string_lossy()
                .into_owned()
        }
    })
}

impl RendererShaderExt for SceneRenderer {
    fn compile_shell_texture(
        &mut self,
        source: &str,
        uniforms: &[UniformName<'_>],
    ) -> Result<TextureProgram, SceneError> {
        self.compile_custom_texture_shader(source, uniforms)
    }

    fn compile_shell_pixel(
        &mut self,
        source: &str,
        uniforms: &[UniformName<'_>],
    ) -> Result<PixelProgram, SceneError> {
        self.compile_custom_pixel_shader(source, uniforms)
    }
}

impl FrameShaderExt for SceneFrame<'_, '_> {
    fn render_shell_texture(
        &mut self,
        texture: &SceneTexture,
        src: Rectangle<f64, Buffer>,
        dst: Rectangle<i32, Physical>,
        damage: &[Rectangle<i32, Physical>],
        shader: ShaderParameters<'_, '_>,
    ) -> Result<(), SceneError> {
        self.render_texture_from_to(
            texture,
            src,
            dst,
            damage,
            &[],
            Transform::Normal,
            shader.alpha,
            Some(shader.program),
            shader.uniforms,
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
        self.render_pixel_shader_to(
            shader.program,
            src,
            dst,
            size,
            damage,
            shader.alpha,
            shader.uniforms,
        )
    }
}
