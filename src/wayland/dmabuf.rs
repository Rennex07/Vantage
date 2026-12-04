use crate::render_backend::SceneRenderer;
use smithay::{
    backend::{allocator::dmabuf::Dmabuf, renderer::ImportDma},
    delegate_dmabuf,
    wayland::dmabuf::{
        DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier,
    },
};

use super::State;

pub(super) struct Buffers {
    state: DmabufState,
    pending: Vec<(Dmabuf, ImportNotifier)>,
}

impl Buffers {
    pub fn new() -> Self {
        Self {
            state: DmabufState::new(),
            pending: Vec::new(),
        }
    }
}

impl State {
    pub fn advertise_dmabuf(&mut self, renderer: &SceneRenderer) {
        let formats = renderer.dmabuf_formats();
        if formats.iter().next().is_none() {
            return;
        }
        let feedback = renderer
            .vulkan()
            .ctx
            .as_ref()
            .and_then(|context| context.drm_render_device_id().ok().flatten())
            .and_then(|device| {
                DmabufFeedbackBuilder::new(device, formats.iter().copied())
                    .build()
                    .ok()
            });
        if let Some(feedback) = feedback {
            self.dmabuf
                .state
                .create_global_with_default_feedback::<Self>(&self.display, &feedback);
        } else {
            self.dmabuf
                .state
                .create_global::<Self>(&self.display, formats.iter().copied());
        }
    }

    pub fn import_pending_dmabufs(&mut self, renderer: &mut SceneRenderer) {
        for (buffer, notifier) in self.dmabuf.pending.drain(..) {
            if renderer.import_dmabuf(&buffer, None).is_ok() {
                let _ = notifier.successful::<Self>();
            } else {
                notifier.failed();
            }
        }
    }
}

impl DmabufHandler for State {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf.state
    }

    fn dmabuf_imported(&mut self, _: &DmabufGlobal, buffer: Dmabuf, notifier: ImportNotifier) {
        self.dmabuf.pending.push((buffer, notifier));
    }
}

delegate_dmabuf!(State);
