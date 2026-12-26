pub use web_time::{Instant, SystemTime};
pub use diag::diag_log_enabled;
macro_rules! eprintln {
    () => {
        if crate ::diag_log_enabled() { crate ::diag::emit_log(format_args!("")); }
    };
    ($format:literal $(, $arg:expr)* $(,)?) => {
        if crate ::diag::runtime_log_enabled($format) { crate
        ::diag::emit_log(format_args!($format $(, $arg)*)); }
    };
    ($($arg:tt)*) => {
        if crate ::diag_log_enabled() { crate ::diag::emit_log(format_args!($($arg)*)); }
    };
}
pub mod audio;
pub mod audio_out;
pub mod boot;
pub mod char_restore;
pub mod diag;
pub mod engine_controls;
pub mod fontpatch;
#[cfg(feature = "renderer")]
pub mod gpu;
pub mod host;
pub mod installed;
pub mod overlay;
pub mod patch;
pub mod platform_services;
pub mod profile;
pub mod render_model;
#[cfg(feature = "renderer")]
pub mod render_profile;
#[cfg(feature = "renderer")]
pub mod renderer;
pub mod storage;
pub mod text;
pub mod vfs;
pub mod video;
pub use boot::EngineBoot;
pub use engine_controls::{AudioControls, EngineControls};
pub use fontpatch::FontPatch;
#[cfg(feature = "renderer")]
pub use gpu::GpuContext;
pub use host::EngineHost;
pub use patch::{
    normalize_encoding_label, PatchBundle, PresentationConfig,
};
pub use render_model::{
    PageColorMode, PageCopyMode, PageFillMode, PageOp, PagePoint, RenderFrame,
    RenderPage, RenderQuad,
};
#[cfg(feature = "renderer")]
pub use render_profile::{RenderProfileConfig, RenderProfileMode};
pub use render_model::{present_viewport, RuntimeCpuTimings};
#[cfg(feature = "renderer")]
pub use renderer::Renderer;
pub use vfs::Vfs;
