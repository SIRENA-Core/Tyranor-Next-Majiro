use crate::SystemTime;
use std::sync::OnceLock;
pub use vm::host::DialogButton;
type MessageBoxFn = Box<dyn Fn(&str) + Send + Sync>;
type SaveTimeFormatFn = Box<dyn Fn(SystemTime) -> Option<String> + Send + Sync>;
pub struct DialogRequest {
    pub flags: u32,
    pub title: String,
    pub text: String,
    pub default_input: Option<String>,
}
pub struct DialogAnswer {
    pub button: DialogButton,
    pub input: String,
}
impl DialogAnswer {
    pub fn new(button: DialogButton) -> Self {
        Self { button, input: String::new() }
    }
}
type DialogHandlerFn = Box<dyn Fn(DialogRequest) -> DialogAnswer + Send + Sync>;
static MESSAGE_BOX: OnceLock<MessageBoxFn> = OnceLock::new();
static DIALOG_HANDLER: OnceLock<DialogHandlerFn> = OnceLock::new();
static SAVE_TIME_FORMAT: OnceLock<SaveTimeFormatFn> = OnceLock::new();
static APP_NAME: OnceLock<String> = OnceLock::new();
pub fn install_message_box(implementation: MessageBoxFn) {
    let _ = MESSAGE_BOX.set(implementation);
}
pub fn install_dialog_handler(implementation: DialogHandlerFn) {
    let _ = DIALOG_HANDLER.set(implementation);
}
pub fn install_save_time_formatter(implementation: SaveTimeFormatFn) {
    let _ = SAVE_TIME_FORMAT.set(implementation);
}
pub fn install_app_name(name: impl Into<String>) {
    let _ = APP_NAME.set(name.into());
}
pub fn app_name() -> &'static str {
    APP_NAME.get().map(String::as_str).unwrap_or("owarusekai")
}
pub fn default_dialog_button(flags: u32) -> DialogButton {
    match flags & 0xF {
        0 => DialogButton::Ok,
        4 => DialogButton::No,
        _ => DialogButton::Cancel,
    }
}
pub fn message_ok(text: &str) {
    match MESSAGE_BOX.get() {
        Some(show) => show(text),
        None => eprintln!("[SYS] message_ok {text:?}"),
    }
}
pub fn message_dialog(
    flags: u32,
    title: &str,
    text: &str,
    default_input: Option<&str>,
) -> DialogAnswer {
    let request = DialogRequest {
        flags,
        title: title.to_string(),
        text: text.to_string(),
        default_input: default_input.map(str::to_string),
    };
    match DIALOG_HANDLER.get() {
        Some(handle) => handle(request),
        None => {
            eprintln!(
                "[SYS] dialog flags=0x{flags:X} title={title:?} text={text:?} (no host dialog; using default)"
            );
            DialogAnswer::new(default_dialog_button(flags))
        }
    }
}
pub fn format_save_last_write_time(modified: SystemTime) -> Option<String> {
    let format = SAVE_TIME_FORMAT.get()?;
    format(modified)
}
