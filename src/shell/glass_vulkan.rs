//! The native backend currently exposes reduced effects. Never claim GLES
//! refraction is available when it is not implemented on the Vulkan device.
use crate::{
    palette::Theme,
    render_backend::{SceneError, SceneRenderer, SceneTexture, unavailable},
    wayland::WindowScene,
};
use smithay::{
    backend::renderer::element::Id,
    utils::{Physical, Rectangle, Size},
};

pub struct FrostedWindow {
    pub behind: usize,
    pub bounds: Rectangle<i32, Physical>,
    pub opacity: f32,
    pub radius: f32,
    pub theme: Theme,
}

pub struct GlassStyle<'a> {
    pub overview: f32,
    pub full_effects: bool,
    pub theme: Theme,
    pub wallpaper_moving: bool,
    pub surface_epoch: u64,
    pub surface_epochs: &'a std::collections::HashMap<Id, u64>,
}

pub struct Glass {
    _private: (),
}
impl Glass {
    pub fn new(_: &mut SceneRenderer) -> Result<Self, SceneError> {
        Err(unavailable("Vulkan glass shaders are not implemented"))
    }
    pub fn invalidate_backdrop(&mut self) {}
    pub fn invalidate_lock_blur(&mut self) {}
    pub fn lock_blur(
        &mut self,
        _: &mut SceneRenderer,
        _: &SceneTexture,
        _: Size<i32, Physical>,
        _: Theme,
        _: bool,
    ) -> Result<SceneTexture, SceneError> {
        Err(unavailable("Vulkan lock blur is not implemented"))
    }
    pub fn compose(
        &mut self,
        _: &mut SceneRenderer,
        _: &SceneTexture,
        _: Size<i32, Physical>,
        _: &WindowScene,
        _: GlassStyle<'_>,
    ) -> Result<&SceneTexture, SceneError> {
        Err(unavailable("Vulkan glass composition is not implemented"))
    }
}
