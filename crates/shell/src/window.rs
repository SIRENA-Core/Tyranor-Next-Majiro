//! 保留原 Android、桌面和 Web 宿主接口。只有这一层持有具体渲染器。
use super::*;
use engine::Renderer;

pub struct GameSession {
    core: CoreSession,
    renderer: Box<Renderer>,
}

impl GameSession {
    pub fn bootstrap(
        host: EngineHost,
        renderer: Renderer,
        profile: &GameProfile,
        step_budget: usize,
    ) -> Self {
        Self {
            core: CoreSession::bootstrap(host, profile, step_budget).expect("bootstrap"),
            renderer: Box::new(renderer),
        }
    }
    pub fn on_frame(&mut self) -> FrameOutcome {
        self.core
            .drive(
                |frame, timings| {
                    self.renderer.record_runtime_cpu(timings);
                    self.renderer.submit_frame(frame);
                },
                false,
            )
            .expect("legacy drive reports errors through diagnostics")
    }
    pub fn on_input(&mut self, input: vm::host::Input) {
        self.core.on_input(input)
    }
    pub fn pointer_client_position(&self) -> (i32, i32) {
        self.core.pointer_client_position()
    }
    pub fn pointer_poll_generation(&self) -> u64 {
        self.core.pointer_poll_generation()
    }
    pub fn hotspot_hover_pending_at(&self, x: i32, y: i32) -> bool {
        self.core.hotspot_hover_pending_at(x, y)
    }
    pub fn suspend_audio(&mut self) {
        self.core.suspend_audio()
    }
    pub fn resume_audio(&mut self) {
        self.core.resume_audio()
    }
    pub fn stop_audio(&mut self) {
        self.core.stop_audio()
    }
    pub fn persist_and_quit(&mut self) -> bool {
        self.core.persist_and_quit()
    }
    pub fn draw(&mut self) {
        self.core.loop_diag.redraws = self.core.loop_diag.redraws.wrapping_add(1);
        let draw_started = engine::Instant::now();
        self.renderer.draw_frame();
        self.core.loop_diag.draw_us = self
            .core
            .loop_diag
            .draw_us
            .wrapping_add(draw_started.elapsed().as_micros());
    }
    pub fn resize(&mut self, width: u32, height: u32) {
        self.renderer
            .resize(winit::dpi::PhysicalSize::new(width, height));
    }
    /// Android destroys the native surface on suspend; VM and GPU caches stay alive.
    pub fn suspend_surface(&mut self) {
        self.renderer.suspend_surface();
    }
    pub fn resume_surface(
        &mut self,
        window: std::sync::Arc<winit::window::Window>,
    ) -> Result<(), String> {
        self.renderer.resume_surface(window)
    }
}
