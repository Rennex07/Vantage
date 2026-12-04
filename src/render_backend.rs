//! Compile-time renderer selection. The experimental native Vulkan build uses
//! Smithay's renderer traits directly, not an EGL/Zink translation layer.
#[cfg(not(feature = "native-vulkan"))]
pub use smithay::backend::renderer::gles::{
    GlesError as SceneError, GlesPixelProgram as PixelProgram, GlesRenderer as SceneRenderer,
    GlesTarget as SceneTarget, GlesTexProgram as TextureProgram, GlesTexture as SceneTexture,
};
#[cfg(feature = "native-vulkan")]
pub use smithay_renderer_vulkan::{
    NativeError as SceneError, NativeFramebuffer as SceneTarget, NativeRenderer as SceneRenderer,
    VulkanTexture as SceneTexture,
};
pub type SceneFrame<'frame, 'buffer> =
    <SceneRenderer as smithay::backend::renderer::RendererSuper>::Frame<'frame, 'buffer>;

#[cfg(feature = "native-vulkan")]
pub fn unavailable(message: &str) -> SceneError {
    SceneError::Other(message.into())
}
