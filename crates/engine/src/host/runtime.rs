use super::*;
const CONFIG_MAGIC: &[u8; 8] = b"OSTBCFG1";
const EXTERNAL_SAVE_NAME: &str = "majiro_external.sav";
type StringRegistry = std::collections::HashMap<Vec<u8>, Vec<u8>>;
fn registry_strings()
-> &'static std::sync::Mutex<std::collections::HashMap<String, StringRegistry>> {
    static MAP: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, StringRegistry>>,
    > = std::sync::OnceLock::new();
    MAP.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}
impl EngineHost {
    pub(super) fn unimplemented_handler_impl(
        &mut self,
        hash: u32,
        name: &str,
        args: &[vm::value::Value],
    ) {
        let count = self.unimplemented_counts.entry(hash).or_default();
        *count += 1;
        if *count == 1 {
            eprintln!(
                "[UNIMPL] first hit 0x{:08X} {} args={:?} (repeats suppressed)", hash,
                name, args
            );
        }
    }
    pub(super) fn sys_skip_logic_impl(&mut self, _flag: u16) {}
    pub(super) fn save_mark_ready_impl(&mut self) {
        self.save_system_ready = true;
    }
    pub(super) fn save_take_ready_flag_impl(&mut self) -> i32 {
        let ready = self.save_system_ready;
        self.save_system_ready = false;
        i32::from(ready)
    }
    pub(super) fn save_dialog_available_impl(&mut self) -> bool {
        !self.save_dialog_avail_flag
    }
    pub(super) fn save_set_dialog_available_impl(&mut self, available: bool) {
        self.save_dialog_avail_flag = available;
    }
    pub(super) fn load_script_impl(&mut self, name: &str) -> Option<LoadedScript> {
        match self.resolve_script(name) {
            Some(loaded) => {
                eprintln!(
                    "[SCRIPT] loaded {:?} ({} entries, {} bytes code)", name, loaded
                    .entries.len(), loaded.code.len()
                );
                Some(loaded)
            }
            None => {
                eprintln!("[SCRIPT] could not load {:?}", name);
                None
            }
        }
    }
    pub(super) fn generate_key_impl(&mut self, key_str: &[u8]) {
        if key_str.first().copied().unwrap_or(0) == 0 {
            return;
        }
        self.rct_key = formats::image::build_key_from_bytes(key_str);
        eprintln!(
            "[GFX] generated active TS/RCT key from {:?}",
            String::from_utf8_lossy(key_str)
        );
    }
    pub(super) fn show_message_ok_impl(&mut self, message: &[u8]) {
        let text = super::text_files::sjis_to_string(message);
        let text = self.text_renderer.restore_chars(&text).unwrap_or(text);
        crate::platform_services::message_ok(&text);
    }
    pub(super) fn message_dialog_impl(
        &mut self,
        flags: u32,
        title: &[u8],
        text: &[u8],
        default_input: Option<&[u8]>,
    ) -> vm::host::DialogResponse {
        let display = |bytes: &[u8]| {
            let text = if self.vfs.overlay.is_some() {
                vm::strings::display_text(vm::strings::cstr(bytes))
            } else {
                super::text_files::sjis_to_string(bytes)
            };
            self.text_renderer.restore_chars(&text).unwrap_or(text)
        };
        let title_text = display(title);
        let title_text = if title_text.is_empty() && flags & 0x0001_0000 == 0 {
            crate::platform_services::app_name().to_string()
        } else {
            title_text
        };
        let text = display(text);
        let default_input = default_input.map(super::text_files::sjis_to_string);
        let flags = dialog_flags(
            flags,
            self.controls.dialog_controls.warning_retrycancel_flags,
        );
        let answer = crate::platform_services::message_dialog(
            flags,
            &title_text,
            &text,
            default_input.as_deref(),
        );
        let input = vm::strings::encode_native(&answer.input);
        vm::host::DialogResponse {
            button: answer.button,
            input,
        }
    }
    pub(super) fn config_load_impl(&mut self, name: &[u8], default: i32) -> i32 {
        self.config_values.get(name).copied().unwrap_or(default)
    }
    pub(super) fn config_load_optional_impl(&mut self, name: &[u8]) -> Option<i32> {
        self.config_values.get(name).copied()
    }
    pub(super) fn config_load_string_impl(&mut self, name: &[u8]) -> Option<Vec<u8>> {
        registry_strings()
            .lock()
            .ok()
            .and_then(|registry| {
                registry
                    .get(&self.config_file)
                    .and_then(|values| values.get(name).cloned())
            })
    }
    pub(super) fn config_store_string_impl(&mut self, name: &[u8], value: &[u8]) {
        if let Ok(mut registry) = registry_strings().lock() {
            registry
                .entry(self.config_file.clone())
                .or_default()
                .insert(name.to_vec(), value.to_vec());
        }
        self.flush_config_file_impl();
    }
    pub(super) fn external_save_write_impl(
        &mut self,
        save: &formats::save::SavFile,
    ) -> bool {
        let mut save = save.clone();
        let sidecar = self.prepare_sav_text(&mut save);
        save.thumbnail = self.save_thumbnail.clone();
        if let Some(thumbnail) = &save.thumbnail {
            save.header.thumb_w = thumbnail.width;
            save.header.thumb_h = thumbnail.height;
        } else {
            save.header.thumb_w = 0;
            save.header.thumb_h = 0;
        }
        let bytes = match formats::save::write_sav_with_layout(
            &mut save,
            &self.sav_layout,
        ) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("[SAVE] failed to serialize external save: {}", error);
                return false;
            }
        };
        save_encoding::write_sidecar(self.sidecar_dir.as_deref(), &bytes, &sidecar);
        match self.storage.write(EXTERNAL_SAVE_NAME, &bytes) {
            Ok(()) => {
                eprintln!("[SAVE] wrote {}", EXTERNAL_SAVE_NAME);
                true
            }
            Err(error) => {
                eprintln!("[SAVE] failed to write {}: {}", EXTERNAL_SAVE_NAME, error);
                false
            }
        }
    }
    pub(super) fn external_save_read_impl(&mut self) -> Option<formats::save::SavFile> {
        let bytes = match self.storage.read(EXTERNAL_SAVE_NAME) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                eprintln!("[SAVE] external save {} not found", EXTERNAL_SAVE_NAME);
                return None;
            }
            Err(error) => {
                eprintln!("[SAVE] failed to read {}: {}", EXTERNAL_SAVE_NAME, error);
                return None;
            }
        };
        let sidecar = save_encoding::load_sidecar(self.sidecar_dir.as_deref(), &bytes);
        match formats::save::read_sav_with_layout(&bytes, &self.sav_layout) {
            Ok(mut save) => {
                self.restore_sav_text(&mut save, sidecar.as_ref());
                self.save_description = save
                    .header
                    .description
                    .iter()
                    .copied()
                    .take_while(|&byte| byte != 0)
                    .collect();
                self.save_thumbnail = save.thumbnail.clone();
                Some(save)
            }
            Err(error) => {
                eprintln!("[SAVE] rejected {}: {}", EXTERNAL_SAVE_NAME, error);
                None
            }
        }
    }
    pub(super) fn config_store_impl(&mut self, name: &[u8], value: i32) {
        self.config_values.insert(name.to_vec(), value);
        self.flush_config_file_impl();
    }
    pub(super) fn set_fullscreen_impl(&mut self, fullscreen: bool) {
        self.render_dirty = true;
        if self.window_fullscreen != fullscreen {
            self.window_fullscreen = fullscreen;
            self.pending_fullscreen = Some(fullscreen);
        }
        self.config_store_impl(b"WinStat", i32::from(fullscreen));
    }
    pub(super) fn is_fullscreen_impl(&mut self) -> bool {
        self.window_fullscreen
    }
    pub fn take_fullscreen_request(&mut self) -> Option<bool> {
        self.pending_fullscreen.take()
    }
    pub(super) fn get_effect_speed_impl(&mut self) -> i32 {
        self.config_load_impl(b"EffectSpeed", 1000)
    }
    pub(super) fn set_effect_speed_impl(&mut self, speed: i32) {
        self.config_store_impl(b"EffectSpeed", speed);
    }
    pub(super) fn config_set_autospeed_impl(&mut self, speed: i32) {
        self.config_store_impl(b"AutoSpeed", speed);
    }
    pub(super) fn get_voice_enable_flag_impl(&mut self) -> bool {
        self.config_load_impl(b"TalkFemale", 1) != 0
    }
    pub(super) fn get_voice_panning_flag_impl(&mut self) -> i32 {
        self.config_load_impl(b"VoicePanning", 0)
    }
    pub(super) fn set_voice_ts_flag_impl(&mut self) {
        self.voice_ts_flag = true;
    }
    pub(super) fn load_config_file_impl(&mut self) {
        let Ok(Some(bytes)) = self.storage.read(&self.config_file) else {
            return;
        };
        let Some(mut rest) = bytes.strip_prefix(CONFIG_MAGIC) else {
            eprintln!("[CONFIG] ignored invalid {}", self.config_file);
            return;
        };
        let Some(count_bytes) = rest.get(..4) else {
            return;
        };
        let count = u32::from_le_bytes(count_bytes.try_into().unwrap()) as usize;
        rest = &rest[4..];
        let mut loaded = HashMap::with_capacity(count.min(4096));
        for _ in 0..count.min(4096) {
            let Some(len_bytes) = rest.get(..4) else {
                return;
            };
            let len = u32::from_le_bytes(len_bytes.try_into().unwrap()) as usize;
            rest = &rest[4..];
            if len > 4096 || rest.len() < len + 4 {
                return;
            }
            let key = rest[..len].to_vec();
            let value = i32::from_le_bytes(rest[len..len + 4].try_into().unwrap());
            rest = &rest[len + 4..];
            loaded.insert(key, value);
        }
        let mut loaded_strings = StringRegistry::new();
        if rest.len() >= 4 {
            let string_count =
                u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
            rest = &rest[4..];
            for _ in 0..string_count.min(4096) {
                let Some(len_bytes) = rest.get(..4) else {
                    break;
                };
                let len = u32::from_le_bytes(len_bytes.try_into().unwrap()) as usize;
                rest = &rest[4..];
                if len > 4096 || rest.len() < len + 4 {
                    break;
                }
                let key = rest[..len].to_vec();
                rest = &rest[len..];
                let value_len =
                    u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
                rest = &rest[4..];
                if value_len > 65536 || rest.len() < value_len {
                    break;
                }
                let value = rest[..value_len].to_vec();
                rest = &rest[value_len..];
                loaded_strings.insert(key, value);
            }
        }
        if let Ok(mut registry) = registry_strings().lock() {
            registry.insert(self.config_file.clone(), loaded_strings);
        }
        self.config_values = loaded;
        let fullscreen = self.config_load_impl(b"WinStat", 0) != 0;
        if self.window_fullscreen != fullscreen {
            self.window_fullscreen = fullscreen;
            self.pending_fullscreen = Some(fullscreen);
        }
        self.voice_ts_flag = self.config_load_impl(b"VoiceSkipDef", 0) != 0;
        eprintln!(
            "[CONFIG] loaded {} values from {}", self.config_values.len(), self
            .config_file
        );
    }
    fn flush_config_file_impl(&self) {
        let mut entries: Vec<_> = self.config_values.iter().collect();
        entries.sort_unstable_by_key(|(left, _)| *left);
        let mut bytes = Vec::with_capacity(12 + entries.len() * 16);
        bytes.extend_from_slice(CONFIG_MAGIC);
        bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for (key, value) in entries {
            bytes.extend_from_slice(&(key.len() as u32).to_le_bytes());
            bytes.extend_from_slice(key);
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let strings = registry_strings()
            .lock()
            .ok()
            .map(|registry| registry.get(&self.config_file).cloned().unwrap_or_default())
            .unwrap_or_default();
        let mut string_entries: Vec<_> = strings.iter().collect();
        string_entries.sort_unstable_by_key(|(key, _)| *key);
        bytes.extend_from_slice(&(string_entries.len() as u32).to_le_bytes());
        for (key, value) in string_entries {
            bytes.extend_from_slice(&(key.len() as u32).to_le_bytes());
            bytes.extend_from_slice(key);
            bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
            bytes.extend_from_slice(value);
        }
        if let Err(error) = self.storage.write(&self.config_file, &bytes) {
            eprintln!("[CONFIG] failed to write {}: {}", self.config_file, error);
        }
    }
    pub(super) fn set_input_dispatch_mode_impl(&mut self, mode: i32) {
        self.input_dispatch_mode = mode;
    }
    pub(super) fn take_display_mode_impl(&mut self) -> i32 {
        std::mem::take(&mut self.display_mode)
    }
    pub(super) fn register_picture_hash_impl(&mut self, hash: u32) -> bool {
        self.picture_hashes.contains(&hash)
            || (self.picture_hashes.len() < 10_000 && self.picture_hashes.insert(hash))
    }
    pub(super) fn picture_hash_registered_impl(&mut self, hash: u32) -> bool {
        self.picture_hashes.contains(&hash)
    }
}
/// VM 以固定 37 发起 `$dialog_warning_retrycancel`（`inner_dialogs.rs` 0x253982F4），
/// 宿主按档案 `dialog_controls.warning_retrycancel_flags`（37/53）替换（`majiro_dialogs.lua:49-50`）。
fn dialog_flags(flags: u32, warning_retrycancel_flags: u8) -> u32 {
    if flags == 37 {
        u32::from(warning_retrycancel_flags)
    } else {
        flags
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine_controls::EngineControls;

    #[test]
    fn warning_retrycancel_flags_follow_controls() {
        let default_controls = EngineControls::defaults_for_generation(105);
        assert_eq!(
            dialog_flags(37, default_controls.dialog_controls.warning_retrycancel_flags),
            37
        );
        let mut modern = default_controls;
        modern.dialog_controls.warning_retrycancel_flags = 53;
        assert_eq!(
            dialog_flags(37, modern.dialog_controls.warning_retrycancel_flags),
            53
        );
        assert_eq!(dialog_flags(16, 53), 16);
        assert_eq!(dialog_flags(0x0001_0001, 53), 0x0001_0001);
    }
}
