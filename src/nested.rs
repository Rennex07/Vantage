use crate::{
    frame_metrics::FrameMetrics,
    graphics::Profile,
    nested_host::{self, WinitEvent},
    render_backend::{SceneError, SceneRenderer, SceneTexture, is_retryable},
    session::{DrawGeometry, Scene, Server},
    shell::launch,
    wayland::State,
};
use smithay::{
    backend::renderer::{Bind, Offscreen},
    reexports::{
        calloop::EventLoop,
        winit::{
            dpi::LogicalSize,
            raw_window_handle::{
                HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
            },
            window::Window,
        },
    },
    utils::{Physical, Size, Transform},
};
use smithay_renderer_vulkan::{
    VulkanContext, VulkanRenderer,
    device::VulkanSurfaceHandle,
    wsi::{PresentResult, VulkanWsi},
};
use std::{
    error::Error,
    time::{Duration, Instant},
};

fn surface_handle(window: &Window) -> Result<VulkanSurfaceHandle, Box<dyn Error>> {
    Ok(
        match (
            window.display_handle()?.as_raw(),
            window.window_handle()?.as_raw(),
        ) {
            (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) => {
                VulkanSurfaceHandle::Wayland {
                    display: d.display.as_ptr(),
                    surface: w.surface.as_ptr(),
                }
            }
            (RawDisplayHandle::Xlib(d), RawWindowHandle::Xlib(w)) => VulkanSurfaceHandle::Xlib {
                display: d.display.ok_or("Missing Xlib display")?.as_ptr(),
                window: w.window,
            },
            (RawDisplayHandle::Xcb(d), RawWindowHandle::Xcb(w)) => VulkanSurfaceHandle::Xcb {
                connection: d.connection.ok_or("Missing XCB connection")?.as_ptr(),
                window: w.window.get(),
            },
            _ => return Err("Unsupported Vulkan host window".into()),
        },
    )
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let (window, events) = nested_host::open(
        Window::default_attributes()
            .with_title("Vantage")
            .with_inner_size(LogicalSize::new(1280, 720))
            .with_min_inner_size(LogicalSize::new(320, 200)),
    )?;
    let surface = surface_handle(&window)?;
    let context = VulkanContext::init_for_surface(surface)?;
    let initial = window.inner_size();
    let mut wsi = VulkanWsi::new(context.clone(), surface, initial.width, initial.height)?;
    let mut vulkan = VulkanRenderer::new();
    vulkan.init_with_context(context)?;
    let mut renderer = SceneRenderer::new(vulkan)?;
    renderer.set_completion_export_required(false);
    let device = &renderer.vulkan().info.device_name;
    let safe_graphics = Profile::from_environment().safe("", device);
    let software_renderer = Profile::Auto.safe("", device);
    let mut scene = Scene::new(&mut renderer, false, safe_graphics, software_renderer)?;
    let mut event_loop = EventLoop::<State>::try_new()?;
    let handle = event_loop.handle();
    let mut server = Server::new(&handle)?;
    let mut state = State::new(
        &server.handle(),
        (initial.width as i32, initial.height as i32).into(),
    )?;
    state.advertise_dmabuf(&renderer);
    renderer.install_completion_wakeup(&handle)?;
    let client_socket = server.socket.clone();
    let app_exits = server.app_exits.clone();
    handle.insert_source(events, move |event, _, state| match event {
        WinitEvent::CloseRequested => state.closed = true,
        WinitEvent::Redraw | WinitEvent::Resized => state.redraw = true,
        WinitEvent::Focus(focused) => state.host_focus(focused),
        WinitEvent::Input(event) => state.input(
            event,
            (
                |app, started| launch::open(app, started, &client_socket, &app_exits, None),
                |tool: crate::desktop::Tool| tool.open(&client_socket),
            ),
            None,
        ),
    })?;
    println!("WAYLAND_DISPLAY={}", server.socket.to_string_lossy());
    let mut metrics = FrameMetrics::new("nested-vulkan", None);
    let mut effects_status = crate::graphics::EffectsStatus::new(&server.socket);
    let mut next_frame: Option<Instant> = None;
    // Never overwrite a target that Vulkan WSI still needs to acquire/present.
    let mut pending: Option<SceneTexture> = None;
    while !state.closed {
        let now = Instant::now();
        let refresh = host_refresh(&window);
        let host = window.inner_size();
        let mut retry = false;
        server.dispatch(&mut state)?;
        renderer.poll_preparation()?;
        state.import_pending_dmabufs(&mut renderer);
        if host.width == 0 || host.height == 0 {
            // An acquired WSI image must be presented or retired before resize.
            if !wsi.has_acquired_image() {
                pending = None;
            }
            next_frame = None;
            state.dock_hits = None;
            state.status_hits = None;
            server.flush()?;
            event_loop.dispatch(None, &mut state)?;
            continue;
        }
        if wsi.requested_size() != Some((host.width, host.height)) && !wsi.has_acquired_image() {
            if !wsi.resize(host.width, host.height)? {
                retry = true;
            } else {
                pending = None;
                state.redraw = true;
            }
        }
        if next_frame.is_some_and(|deadline| now >= deadline)
            || scene
                .wallpaper_wait(&state, now)
                .is_some_and(|wait| wait.is_zero())
        {
            state.redraw = true;
            next_frame = None;
        }
        if let Some(extent) = wsi.extent() {
            let size: Size<i32, Physical> = (extent.width as i32, extent.height as i32).into();
            state.resize_output(size, refresh);
            if !retry && pending.is_none() && std::mem::take(&mut state.redraw) {
                let start = metrics.start();
                let format = wsi.format().ok_or("Unsupported Vulkan swapchain format")?;
                renderer.prepare_output_format(format)?;
                renderer.begin_scene();
                let draw_start = metrics.start();
                let result = (|| -> Result<SceneTexture, Box<dyn Error>> {
                    let mut texture = renderer.create_buffer(format, (size.w, size.h).into())?;
                    {
                        let mut target = renderer.bind(&mut texture)?;
                        // WSI presents on the renderer's graphics queue, after this draw.
                        let _completion = scene.draw(
                            &mut state,
                            &mut renderer,
                            &mut target,
                            DrawGeometry {
                                size,
                                transform: Transform::Normal,
                                scale: window.scale_factor(),
                            },
                            false,
                        )?;
                    }
                    Ok(texture)
                })();
                match result {
                    Ok(texture) if !renderer.scene_was_deferred() => {
                        pending = Some(texture);
                        let submit_start = metrics.start();
                        metrics.submitted(start, draw_start, submit_start);
                    }
                    Ok(_) => {
                        state.redraw = true;
                        retry = true;
                    }
                    Err(error) if error.downcast_ref::<SceneError>().is_some_and(is_retryable) => {
                        state.redraw = true;
                        retry = true;
                    }
                    Err(error) => return Err(error),
                }
            }
            if !retry && let Some(texture) = pending.as_ref() {
                match wsi.present_from(texture, &window)? {
                    PresentResult::Presented => {
                        pending = None;
                        effects_status.publish(scene.effects_status(), state.appearance);
                        state.frame_presented(Instant::now(), false, None);
                        next_frame = scene
                            .is_animating(&state)
                            .then_some(now + frame_interval(refresh));
                    }
                    PresentResult::Pending => retry = true,
                    PresentResult::Recreate => {
                        pending = None;
                        state.redraw = true;
                        retry = true;
                    }
                }
            }
        } else {
            retry = true;
        }
        server.flush()?;
        let wait = next_frame
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
            .into_iter()
            .chain(scene.wallpaper_wait(&state, Instant::now()))
            .chain((retry || pending.is_some() || state.redraw).then_some(Duration::from_millis(8)))
            .min();
        event_loop.dispatch(wait, &mut state)?;
    }
    Ok(())
}

fn host_refresh(window: &Window) -> i32 {
    window
        .current_monitor()
        .and_then(|monitor| monitor.refresh_rate_millihertz())
        .and_then(|refresh| i32::try_from(refresh).ok())
        .filter(|&refresh| refresh > 0)
        .unwrap_or(60_000)
}
fn frame_interval(refresh: i32) -> Duration {
    Duration::from_nanos(1_000_000_000_000 / refresh as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_interval_tracks_host_refresh() {
        assert_eq!(frame_interval(60_000), Duration::from_nanos(16_666_666));
        assert_eq!(frame_interval(144_000), Duration::from_nanos(6_944_444));
    }
}
