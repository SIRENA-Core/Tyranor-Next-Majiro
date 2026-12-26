#[cfg(target_os = "android")]
mod android;
pub mod launch_settings;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod patch_select;
pub use shell::profile;
pub mod touch;
