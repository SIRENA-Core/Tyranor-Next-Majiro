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
    if let Some(format) = SAVE_TIME_FORMAT.get() {
        return format(modified);
    }
    format_utc_timestamp(modified)
}

fn format_utc_timestamp(modified: SystemTime) -> Option<String> {
    let since_epoch = modified.duration_since(web_time::UNIX_EPOCH).ok()?;
    let total_seconds = since_epoch.as_secs();
    let days = (total_seconds / 86_400) as i64;
    let seconds_of_day = total_seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    Some(format!(
        "{:02}/{:02}/{:02} {:02}:{:02}:{:02}",
        year.rem_euclid(100),
        month,
        day,
        seconds_of_day / 3_600,
        (seconds_of_day % 3_600) / 60,
        seconds_of_day % 60,
    ))
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn default_save_timestamp_formats_unix_epoch_and_known_date() {
        assert_eq!(
            format_utc_timestamp(web_time::UNIX_EPOCH).as_deref(),
            Some("70/01/01 00:00:00")
        );
        // 2026-12-16 19:23:33 UTC = 1797449013s
        let ts = web_time::UNIX_EPOCH + Duration::from_secs(1_797_449_013);
        assert_eq!(format_utc_timestamp(ts).as_deref(), Some("26/12/16 19:23:33"));
    }
}
