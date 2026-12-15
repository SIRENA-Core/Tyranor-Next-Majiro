use crate::format::format_utc_timestamp;
pub fn install(bin_name: &str) {
    install_panic_reporting(bin_name.to_owned());
    install_services();
}
pub(crate) fn install_panic_reporting(bin_name: String) {
    std::panic::set_hook(
        Box::new(move |info| {
            web_sys::console::error_1(&format!("{bin_name} panic: {info}").into());
        }),
    );
}
fn install_services() {
    engine::platform_services::install_message_box(Box::new(message_ok));
    engine::platform_services::install_dialog_handler(Box::new(message_dialog));
    install_save_time_formatter();
}
pub(crate) fn install_save_time_formatter() {
    engine::platform_services::install_save_time_formatter(
        Box::new(|modified| { format_utc_timestamp(modified) }),
    );
}
fn message_dialog(
    request: engine::platform_services::DialogRequest,
) -> engine::platform_services::DialogAnswer {
    use engine::platform_services::DialogButton;
    let Some(window) = web_sys::window() else {
        return engine::platform_services::DialogAnswer::new(
            engine::platform_services::default_dialog_button(request.flags),
        );
    };
    let message = if request.title.is_empty() {
        request.text.clone()
    } else {
        format!("{}\n\n{}", request.title, request.text)
    };
    if request.flags & 0x0001_0000 != 0 {
        match window.prompt_with_message_and_default(
            &message,
            request.default_input.as_deref().unwrap_or(""),
        ) {
            Ok(Some(value)) => engine::platform_services::DialogAnswer {
                button: DialogButton::Ok,
                input: value,
            },
            _ => engine::platform_services::DialogAnswer::new(DialogButton::Cancel),
        }
    } else {
        let low = request.flags & 0xF;
        let button = if low == 0 {
            let _ = window.alert_with_message(&message);
            DialogButton::Ok
        } else {
            let confirmed = window.confirm_with_message(&message).unwrap_or(false);
            match low {
                1 => if confirmed { DialogButton::Ok } else { DialogButton::Cancel },
                4 => if confirmed { DialogButton::Yes } else { DialogButton::No },
                5 => if confirmed { DialogButton::Retry } else { DialogButton::Cancel },
                _ => DialogButton::Cancel,
            }
        };
        engine::platform_services::DialogAnswer::new(button)
    }
}
fn message_ok(text: &str) {
    web_sys::console::log_1(&format!("[MSGBOX] {text}").into());
    if let Some(window) = web_sys::window() {
        window
            .alert_with_message(text)
            .unwrap_or_else(|error| {
                web_sys::console::error_1(&format!("alert failed: {error:?}").into());
            });
    }
}
