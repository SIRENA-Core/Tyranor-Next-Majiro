use super::*;
use super::pixel_ops;
use crate::SystemTime;
use formats::save::{
    patch_sav_description_with_layout, read_mss, read_readmarks, read_sav_meta_with_layout,
    read_sav_with_layout, write_mss, write_readmarks, write_sav_with_layout, MssFile,
    ReadmarkRecord, SavFile, Thumbnail,
};
impl EngineHost {
    pub(super) fn load_picture_hashes_impl(&mut self) {
        self.picture_hashes.clear();
        let Ok(Some(bytes)) = self.storage.read(SYSTEM_MSS) else {
            return;
        };
        match read_mss(&bytes) {
            Ok(system) => {
                self.picture_hashes.extend(system.picture_hashes());
                eprintln!(
                    "[BOOT] loaded {} viewed-picture hashes from {}", self.picture_hashes
                    .len(), SYSTEM_MSS
                );
            }
            Err(error) => {
                eprintln!(
                    "[BOOT] could not restore viewed-picture hashes from {}: {}",
                    SYSTEM_MSS, error
                )
            }
        }
    }
    fn merge_picture_hashes(&mut self, system: &MssFile) {
        self.picture_hashes.extend(system.picture_hashes());
    }
    pub(super) fn save_write_slot_impl(
        &mut self,
        slot: i64,
        save: &SavFile,
        system: &MssFile,
    ) -> bool {
        self.save_last_command_active = true;
        let name = self.save_slot_name(slot);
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
        let bytes = match write_sav_with_layout(&mut save, &self.sav_layout) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("[SAVE] failed to serialize {}: {}", name, error);
                return false;
            }
        };
        // 先原子写入私有侧车，再原子替换存档文件，避免中途强退导致新档缺少侧车。
        save_encoding::write_sidecar(self.sidecar_dir.as_deref(), &bytes, &sidecar);
        if let Err(error) = self.storage.write(&name, &bytes) {
            eprintln!("[SAVE] failed to write {}: {}", name, error);
            return false;
        }
        if !self.save_write_system_impl(system) {
            return false;
        }
        eprintln!("[SAVE] wrote {}", name);
        true
    }
    pub(super) fn save_write_system_impl(&mut self, system: &MssFile) -> bool {
        let mut system = system.clone();
        let sidecar = save_encoding::prepare_mss_for_disk(&mut system, self.is_localized_zh());
        if let Ok(Some(bytes)) = self.storage.read(SYSTEM_MSS) {
            if let Ok(existing) = read_mss(&bytes) {
                system.header_tail = existing.header_tail;
            }
        }
        let mut picture_hashes = self.picture_hashes.iter().copied().collect::<Vec<_>>();
        picture_hashes.sort_unstable();
        system.set_picture_hashes(picture_hashes);
        let system_bytes = match write_mss(&mut system) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("[SAVE] failed to serialize {}: {}", SYSTEM_MSS, error);
                return false;
            }
        };
        save_encoding::write_sidecar(self.sidecar_dir.as_deref(), &system_bytes, &sidecar);
        if let Err(error) = self.storage.write(SYSTEM_MSS, &system_bytes) {
            eprintln!("[SAVE] failed to write {}: {}", SYSTEM_MSS, error);
            return false;
        }
        eprintln!("[SAVE] wrote {}", SYSTEM_MSS);
        true
    }
    pub(super) fn save_read_readmarks_impl(&mut self) -> Option<Vec<ReadmarkRecord>> {
        match self.storage.read(READMARK_MSS) {
            Ok(Some(bytes)) => {
                match read_readmarks(&bytes) {
                    Ok(records) => Some(records),
                    Err(error) => {
                        eprintln!("[SAVE] rejected {}: {}", READMARK_MSS, error);
                        None
                    }
                }
            }
            Ok(None) => Some(Vec::new()),
            Err(error) => {
                eprintln!("[SAVE] failed to read {}: {}", READMARK_MSS, error);
                None
            }
        }
    }
    pub(super) fn save_write_readmarks_impl(
        &mut self,
        records: &[ReadmarkRecord],
    ) -> bool {
        let bytes = match write_readmarks(records) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("[SAVE] failed to serialize {}: {}", READMARK_MSS, error);
                return false;
            }
        };
        if let Err(error) = self.storage.write(READMARK_MSS, &bytes) {
            eprintln!("[SAVE] failed to write {}: {}", READMARK_MSS, error);
            return false;
        }
        eprintln!("[SAVE] wrote {} ({} records)", READMARK_MSS, records.len());
        true
    }
    pub fn reset_for_outer_scene_cycle(&mut self) {
        self.reset_outer_scene_state_impl("outer scene cycle", false);
    }
    pub fn reset_for_outer_scene_cycle_preserve_audio(&mut self) {
        self.reset_outer_scene_state_impl("outer scene cycle (preserve audio)", true);
    }
    pub(super) fn save_prepare_restore_impl(&mut self) {
        self.reset_outer_scene_state_impl("save restore", false);
    }
    fn reset_outer_scene_state_impl(&mut self, boundary: &str, preserve_audio: bool) {
        self.frontbuffer = self.base_page;
        self.display_page = Some(self.base_page);
        eprintln!("[VIDEO] scene-cycle cleanup drops movie (boundary {boundary})");
        self.movie.cleanup();
        if preserve_audio {
            vm::text_trace!(
                "[AUDIO] outer scene cycle preserves audio nodes ({boundary})"
            );
        } else {
            self.audio.reset_scene_state();
        }
        self.reset_input_for_load_impl();
        self.native_mode_bits = 0;
        self.native_mode_special = false;
        self.clock_scale = 1.0;
        self.clock_anchor_real_ms = 0;
        self.clock_offset_ms = 0;
        self.last_animation_update_ms = None;
        self.cursor_visible = true;
        self.cursor_visibility_dirty = true;
        for sprite in self.sprites.values_mut() {
            sprite.position = Some((100_000, 100_000));
            sprite.position_animation = None;
            sprite.alpha_animation = None;
            sprite.frame_animation = None;
        }
        self.sprite_visibility_depths.clear();
        self.sprite_rotations.clear();
        self.sprite_xmodifies.clear();
        self.sprite_ymodifies.clear();
        let transient_sprites = self
            .sprites
            .keys()
            .copied()
            .filter(|sprite| !self.scene_resident_sprites.contains(sprite))
            .collect::<Vec<_>>();
        for sprite in &transient_sprites {
            self.sprite_release_impl(*sprite);
        }
        let smooth_pages = std::mem::take(&mut self.sprite_smooth_pages);
        self.sprite_smooth_page_states.clear();
        for page in smooth_pages.into_values() {
            if self.pages.contains_key(&page)
                && !self.scene_resident_pages.contains(&page)
            {
                self.release_unowned_page(page);
            }
        }
        let resident_sprite_pages = self
            .sprites
            .values()
            .map(|sprite| base_page_handle(sprite.page))
            .collect::<HashSet<_>>();
        let transient_pages = self
            .pages
            .keys()
            .copied()
            .filter(|page| {
                *page != self.base_page && !self.scene_resident_pages.contains(page)
                    && !resident_sprite_pages.contains(page)
            })
            .collect::<Vec<_>>();
        for page in &transient_pages {
            if self.pages.contains_key(page) {
                self.release_unowned_page(*page);
            }
        }
        self.pending_quads.clear();
        self.clear_dialogue();
        self.presented_scene = None;
        self.scene_dirty_freeze = 0;
        self.save_system_ready = false;
        self.save_dialog_avail_flag = false;
        self.save_last_command_active = false;
        self.display_epoch = self.display_epoch.wrapping_add(1);
        self.render_dirty = true;
        eprintln!(
            "[SCENE] {} selected base page {}; retired {} sprites and {} pages",
            boundary, self.base_page, transient_sprites.len(), transient_pages.len()
        );
    }
    pub(super) fn save_refresh_after_restore_impl(&mut self) {
        self.frontbuffer = self.base_page;
        self.display_page = Some(self.base_page);
        self.display_epoch = self.display_epoch.wrapping_add(1);
        self.render_dirty = true;
        eprintln!(
            "[SAVE] post-restore display selected resident base page {}", self.base_page
        );
    }
    fn sav_layout_for_bytes(&self, bytes: &[u8]) -> SavLayout {
        SavLayout::detect(bytes).unwrap_or(self.sav_layout)
    }
    pub(super) fn save_read_slot_impl(&mut self, slot: i64) -> Option<SavFile> {
        self.save_last_command_active = true;
        let name = self.save_slot_name(slot);
        let bytes = match self.storage.read(&name) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return None,
            Err(error) => {
                eprintln!("[SAVE] failed to read {}: {}", name, error);
                return None;
            }
        };
        let layout = self.sav_layout_for_bytes(&bytes);
        let sidecar = save_encoding::load_sidecar(self.sidecar_dir.as_deref(), &bytes);
        match read_sav_with_layout(&bytes, &layout) {
            Ok(mut save) => {
                self.restore_sav_text(&mut save, sidecar.as_ref());
                self.save_description = save_encoding::nul_trim(&save.header.description).to_vec();
                self.save_thumbnail = save.thumbnail.clone();
                Some(save)
            }
            Err(error) => {
                eprintln!("[SAVE] rejected {}: {}", name, error);
                None
            }
        }
    }
    pub(super) fn save_read_system_impl(&mut self) -> Option<MssFile> {
        let bytes = match self.storage.read(SYSTEM_MSS) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return None,
            Err(error) => {
                eprintln!("[SAVE] failed to read {}: {}", SYSTEM_MSS, error);
                return None;
            }
        };
        let sidecar = save_encoding::load_sidecar(self.sidecar_dir.as_deref(), &bytes);
        match read_mss(&bytes) {
            Ok(mut system) => {
                save_encoding::restore_mss_from_disk(
                    &mut system,
                    sidecar.as_ref(),
                    self.is_localized_zh(),
                );
                self.merge_picture_hashes(&system);
                Some(system)
            }
            Err(error) => {
                eprintln!("[SAVE] rejected {}: {}", SYSTEM_MSS, error);
                None
            }
        }
    }
    pub(super) fn save_copy_slot_impl(&mut self, src: i64, dst: i64) {
        let source = self.save_slot_name(src);
        let destination = self.save_slot_name(dst);
        if let Err(error) = self.storage.copy(&source, &destination) {
            eprintln!("[SAVE] failed to copy {} to {}: {}", source, destination, error);
        }
    }
    pub(super) fn save_write_title_impl(&mut self, slot: i64, title: &[u8]) {
        let name = self.save_slot_name(slot);
        let mut bytes = match self.storage.read(&name) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                eprintln!("[SAVE] failed to read {}: not found", name);
                return;
            }
            Err(error) => {
                eprintln!("[SAVE] failed to read {}: {}", name, error);
                return;
            }
        };
        let old_sidecar = save_encoding::load_sidecar(self.sidecar_dir.as_deref(), &bytes);
        let localized = self.localize_save_description_impl(title);
        let (disk_desc, orig_utf8_desc) =
            save_encoding::encode_pc_description_slice(&localized, self.is_localized_zh());
        let layout = self.sav_layout_for_bytes(&bytes);
        if let Err(error) = patch_sav_description_with_layout(&mut bytes, &disk_desc, &layout)
        {
            eprintln!("[SAVE] rejected title patch {}: {}", name, error);
            return;
        }
        let mut next_sidecar = old_sidecar.unwrap_or_default();
        next_sidecar.description = orig_utf8_desc;
        save_encoding::write_sidecar(self.sidecar_dir.as_deref(), &bytes, &next_sidecar);
        if let Err(error) = self.storage.write(&name, &bytes) {
            eprintln!("[SAVE] failed to patch {}: {}", name, error);
        }
    }
    pub(super) fn save_read_thumbnail_impl(
        &mut self,
        slot: i64,
        dst_page: u32,
        x: i32,
        y: i32,
    ) -> Option<[i32; 4]> {
        let name = self.save_slot_name(slot);
        let bytes = self.storage.read(&name).ok().flatten()?;
        let layout = self.sav_layout_for_bytes(&bytes);
        let Ok((_, thumbnail)) = read_sav_meta_with_layout(&bytes, &layout) else {
            return None;
        };
        let thumbnail = thumbnail?;
        let rect = [x, y, thumbnail.width as i32, thumbnail.height as i32];
        self.blit_save_thumbnail(&thumbnail, dst_page, x, y).then_some(rect)
    }
    pub(super) fn save_delete_slot_impl(&mut self, slot: i64) {
        let name = self.save_slot_name(slot);
        self.storage.delete(&name);
    }
    pub(super) fn save_read_meta_impl(&mut self, slot: i64) -> String {
        let name = self.save_slot_name(slot);
        let Some(bytes) = self.storage.read(&name).ok().flatten() else {
            return String::new();
        };
        let layout = self.sav_layout_for_bytes(&bytes);
        let Ok((header, _)) = read_sav_meta_with_layout(&bytes, &layout) else {
            return String::new();
        };
        let text = if let Some(orig) = save_encoding::load_sidecar(self.sidecar_dir.as_deref(), &bytes)
            .and_then(|sc| sc.description)
        {
            self.description_text(&orig)
        } else {
            let desc_raw = save_encoding::nul_trim(&header.description);
            let bias = if !self.text_renderer.has_char_restore()
                && crate::text::unicode_override_text(desc_raw).is_none()
                && matches!(
                    save_encoding::classify_non_utf8(desc_raw),
                    save_encoding::TextEncodingGuess::Ambiguous
                        | save_encoding::TextEncodingGuess::GbkWeak
                )
            {
                read_sav_with_layout(&bytes, &layout)
                    .ok()
                    .and_then(|sav| save_encoding::compute_save_gbk_bias(&sav))
            } else {
                None
            };
            self.save_text(&header.description, bias)
        };
        self.remember_save_description_bytes(&text);
        text
    }
    pub(super) fn save_get_timestamp_impl(&mut self, slot: i64) -> String {
        let name = self.save_slot_name(slot);
        let valid = self
            .storage
            .read(&name)
            .ok()
            .flatten()
            .and_then(|bytes| {
                let layout = self.sav_layout_for_bytes(&bytes);
                read_sav_meta_with_layout(&bytes, &layout).ok()
            })
            .is_some();
        if !valid {
            return String::new();
        }
        self.storage
            .last_modified(&name)
            .and_then(format_last_write_time)
            .unwrap_or_default()
    }
    pub(super) fn save_get_description_impl(&mut self) -> String {
        let text = self.description_text(&self.save_description);
        self.remember_save_description_bytes(&text);
        text
    }
    pub(super) fn is_localized_zh(&self) -> bool {
        if self.vfs.overlay.is_some() {
            return true;
        }
        self.patch
            .as_ref()
            .and_then(|patch| patch.locale())
            .is_some_and(save_encoding::is_zh_gbk_locale)
    }
    pub(super) fn description_text(&self, raw: &[u8]) -> String {
        self.save_text(raw, None)
    }
    /// 字符替换型汉化的存档与 PC 原版相同，始终是 CP932 字节，不做 GBK 猜测。
    fn save_text(&self, raw: &[u8], bias: Option<bool>) -> String {
        if self.text_renderer.has_char_restore() {
            let raw = nul_trim(raw);
            return crate::text::unicode_override_text(raw)
                .map_or_else(|| sjis_to_string(raw), str::to_owned);
        }
        save_encoding::decode_save_text(raw, self.is_localized_zh(), bias)
    }
    pub(super) fn prepare_sav_text(&self, save: &mut SavFile) -> save_encoding::SaveTextSidecar {
        if self.text_renderer.has_char_restore() {
            return save_encoding::prepare_sav_for_disk_as(save, false);
        }
        save_encoding::prepare_sav_for_disk(save, self.is_localized_zh())
    }
    pub(super) fn restore_sav_text(
        &self,
        save: &mut SavFile,
        sidecar: Option<&save_encoding::SaveTextSidecar>,
    ) {
        if sidecar.is_some() || !self.text_renderer.has_char_restore() {
            save_encoding::restore_sav_from_disk(save, sidecar, self.is_localized_zh());
        }
    }
    pub(super) fn remember_save_description_bytes(&mut self, text: &str) {
        self.last_save_meta_bytes = vm::Value::string_text(text)
            .as_str_bytes()
            .unwrap_or(&[])
            .to_vec();
    }
    pub fn renders_save_description_verbatim(&self, text: &[u8]) -> bool {
        let desc = &self.last_save_meta_bytes;
        desc.len() >= 4 && text.len() >= desc.len()
            && text.windows(desc.len()).any(|window| window == desc.as_slice())
    }
    pub(super) fn decode_save_description_render(&self, text: &[u8]) -> Option<String> {
        let desc = &self.last_save_meta_bytes;
        let decoded_desc = std::str::from_utf8(desc).ok()?;
        if decoded_desc.is_ascii() {
            return None;
        }
        if text.len() < desc.len() {
            return None;
        }
        let position = text
            .windows(desc.len())
            .position(|window| window == desc.as_slice())?;
        let head = sjis_to_string(&text[..position]);
        let tail = sjis_to_string(&text[position + desc.len()..]);
        Some(format!("{head}{decoded_desc}{tail}"))
    }
    pub(super) fn localize_save_description_impl<'a>(
        &self,
        description: &'a [u8],
    ) -> std::borrow::Cow<'a, [u8]> {
        if !self.patch.as_ref().is_some_and(|patch| patch.one_way_save_titles()) {
            return std::borrow::Cow::Borrowed(description);
        }
        let raw = nul_trim(description);
        let Some(text) = self.localize_ir_display(raw) else {
            return std::borrow::Cow::Borrowed(description);
        };
        let mut bytes = text.into_bytes();
        let mut end = bytes.len().min(127);
        while end > 0 && end < bytes.len() && bytes[end] & 0xC0 == 0x80 {
            end -= 1;
        }
        bytes.truncate(end);
        std::borrow::Cow::Owned(bytes)
    }
    pub(super) fn save_set_description_impl(&mut self, description: &[u8]) {
        self.save_description.clear();
        self.save_description
            .extend_from_slice(
                nul_trim(description).get(..127).unwrap_or(nul_trim(description)),
            );
    }
    pub(super) fn save_make_thumbnail_impl(
        &mut self,
        width: u32,
        height: u32,
        source: Option<u32>,
    ) {
        self.save_thumbnail = self.capture_save_thumbnail(width, height, source);
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn save_make_thumbnail_rect_impl(
        &mut self,
        source_page: u32,
        sx: i32,
        sy: i32,
        w: i32,
        h: i32,
        dest_page: u32,
        dx: i32,
        dy: i32,
        dw: i32,
        dh: i32,
    ) -> Option<[i32; 4]> {
        self.note_composite_writeback("thumbrect", source_page, dest_page);
        let dst_base = base_page_handle(dest_page);
        let Some(source) = self.page_for_read(source_page) else {
            eprintln!(
                "[SAVE] make_thumbnail_rect skipped: unknown source page {}", source_page
            );
            return None;
        };
        let Some((dst_width, dst_height, dst_indexed)) = self
            .pages
            .get(&dst_base)
            .map(|page| (page.width, page.height, page.indexed_samples.is_some()))
        else {
            eprintln!(
                "[SAVE] make_thumbnail_rect skipped: unknown destination page {}",
                dest_page
            );
            return None;
        };
        if source.indexed_samples.is_some() || dst_indexed {
            return None;
        }
        if !(w > 0 && h > 0 && dw > 0 && dh > 0 && dw <= 32768 && dh <= 32768) {
            eprintln!(
                "[SAVE] make_thumbnail_rect rejected: src=({},{}) {}x{} dst={}x{}",
                sx, sy, w, h, dw, dh
            );
            return None;
        }
        if i64::from(sx) < 0
            || i64::from(sy) < 0
            || i64::from(sx) + i64::from(w) > i64::from(source.width)
            || i64::from(sy) + i64::from(h) > i64::from(source.height)
        {
            eprintln!(
                "[SAVE] make_thumbnail_rect rejected: source rectangle ({},{}) {}x{} \
                 outside page {}x{}",
                sx, sy, w, h, source.width, source.height
            );
            return None;
        }
        let dst_alpha = self.alpha_bindings.get(&dst_base).copied();
        let mut dst_mask_page = dst_alpha.and_then(|handle| self.pages.remove(&handle));
        let Some(mut destination) = self.pages.remove(&dst_base) else {
            if let (Some(handle), Some(page)) = (dst_alpha, dst_mask_page.take()) {
                self.pages.insert(handle, page);
            }
            return None;
        };
        let result = {
            let mut dst_mask_arg = match dst_mask_page.as_mut() {
                Some(page) => {
                    let width = page.width as usize;
                    let height = page.height as usize;
                    match page.indexed_samples.as_mut() {
                        Some(samples) => {
                            Some((Arc::make_mut(samples).as_mut_slice(), width, height))
                        }
                        None => None,
                    }
                }
                None => None,
            };
            let destination_pixels = Arc::make_mut(&mut destination.pixels);
            pixel_ops::thumbnail_rect_region(
                &source.pixels,
                source.width as usize,
                source.height as usize,
                destination_pixels,
                dst_width as usize,
                dst_height as usize,
                i64::from(sx),
                i64::from(sy),
                i64::from(w),
                i64::from(h),
                i64::from(dx),
                i64::from(dy),
                i64::from(dw),
                i64::from(dh),
                dst_mask_arg.take(),
            )
        };
        self.pages.insert(dst_base, destination);
        if let Some(page) = dst_mask_page {
            if let Some(handle) = dst_alpha {
                self.pages.insert(handle, page);
            }
        }
        let rect = match result {
            Ok(rect) => rect?,
            Err(reason) => {
                eprintln!("[SAVE] make_thumbnail_rect rejected: {}", reason);
                return None;
            }
        };
        self.mark_page_dirty_rect(dst_base, rect[0], rect[1], rect[2], rect[3]);
        if let Some(handle) = dst_alpha {
            self.mark_page_dirty_rect(handle, rect[0], rect[1], rect[2], rect[3]);
            self.refresh_alpha_links_rect(handle, rect[0], rect[1], rect[2], rect[3]);
        }
        Some(rect)
    }
    pub(super) fn save_blit_thumbnail_impl(
        &mut self,
        dst_page: u32,
        x: i32,
        y: i32,
    ) -> bool {
        let Some(thumbnail) = self.save_thumbnail.clone() else {
            return false;
        };
        self.blit_save_thumbnail(&thumbnail, dst_page, x, y)
    }
    pub(super) fn save_free_data_impl(&mut self) {
        self.save_thumbnail = None;
        self.save_last_command_active = false;
    }
    pub(super) fn save_begin_serialize_impl(&mut self) -> i32 {
        let was_available = self.save_dialog_avail_flag;
        self.save_dialog_avail_flag = false;
        i32::from(was_available)
    }
    pub(super) fn scene_unload_and_exit_impl(&mut self) {
        self.exit_requested = true;
    }
    pub fn take_exit_requested(&mut self) -> bool {
        std::mem::take(&mut self.exit_requested)
    }
    fn save_slot_name(&self, slot: i64) -> String {
        if slot < 0 || slot == 10_001 {
            "majiro_last.sav".to_string()
        } else if slot >= 10_000 {
            let quick_num = i64::from(
                self.config_values.get(b"QuickNum".as_slice()).copied().unwrap_or(0),
            );
            let index = (10_011 - slot + quick_num).rem_euclid(8);
            format!("majiro_quick{index}.sav")
        } else {
            format!("majiro_{slot:04}.sav")
        }
    }
    fn capture_save_thumbnail(
        &self,
        width: u32,
        height: u32,
        source: Option<u32>,
    ) -> Option<Thumbnail> {
        if width == 0 || height == 0 {
            return None;
        }
        let source = source.filter(|handle| *handle != 0).unwrap_or(self.frontbuffer);
        let page = self.page_for_read(source)?;
        if page.width == 0 || page.height == 0 {
            return None;
        }
        let mut pixels_bgr = vec![0; width as usize * height as usize * 3];
        let dst_stride = width as usize * 3;
        let sample_offsets = [
            (1usize, 1usize),
            (2usize, 3usize),
            (3usize, 4usize),
            (4usize, 2usize),
        ];
        for dst_y in 0..height as usize {
            for dst_x in 0..width as usize {
                let dst = dst_y * dst_stride + dst_x * 3;
                let base_x = dst_x * page.width as usize / width as usize;
                let base_y = dst_y * page.height as usize / height as usize;
                let block_w = page.width as usize / width as usize;
                let block_h = page.height as usize / height as usize;
                let mut totals = [0u32; 3];
                for (x_fifth, y_fifth) in sample_offsets {
                    let src_x = (base_x + x_fifth * block_w / 5)
                        .min(page.width as usize - 1);
                    let src_y = (base_y + y_fifth * block_h / 5)
                        .min(page.height as usize - 1);
                    let src = (src_y * page.width as usize + src_x) * 4;
                    totals[0] += u32::from(page.pixels[src + 2]);
                    totals[1] += u32::from(page.pixels[src + 1]);
                    totals[2] += u32::from(page.pixels[src]);
                }
                pixels_bgr[dst] = (totals[0] / 4) as u8;
                pixels_bgr[dst + 1] = (totals[1] / 4) as u8;
                pixels_bgr[dst + 2] = (totals[2] / 4) as u8;
            }
        }
        Some(Thumbnail {
            width,
            height,
            pixels_bgr,
            pixels_extra: None,
        })
    }
    fn blit_save_thumbnail(
        &mut self,
        thumbnail: &Thumbnail,
        dst_page: u32,
        x: i32,
        y: i32,
    ) -> bool {
        let page_handle = base_page_handle(dst_page);
        let Some(page) = self.pages.get_mut(&page_handle) else {
            return false;
        };
        let page_width = page.width as i32;
        let page_height = page.height as i32;
        let pixels = Arc::make_mut(&mut page.pixels);
        let mut changed = false;
        for src_y in 0..thumbnail.height as i32 {
            let dst_y = y.saturating_add(src_y);
            if !(0..page_height).contains(&dst_y) {
                continue;
            }
            for src_x in 0..thumbnail.width as i32 {
                let dst_x = x.saturating_add(src_x);
                if !(0..page_width).contains(&dst_x) {
                    continue;
                }
                let source = (src_y as usize * thumbnail.width as usize + src_x as usize)
                    * 3;
                let destination = (dst_y as usize * page.width as usize + dst_x as usize)
                    * 4;
                let rgba = [
                    thumbnail.pixels_bgr[source + 2],
                    thumbnail.pixels_bgr[source + 1],
                    thumbnail.pixels_bgr[source],
                    0xFF,
                ];
                if pixels[destination..destination + 4] != rgba {
                    pixels[destination..destination + 4].copy_from_slice(&rgba);
                    changed = true;
                }
            }
        }
        if changed {
            let rect = [x, y, thumbnail.width as i32, thumbnail.height as i32];
            self.mark_page_dirty_rect(page_handle, rect[0], rect[1], rect[2], rect[3]);
        }
        true
    }
}
fn nul_trim(bytes: &[u8]) -> &[u8] {
    save_encoding::nul_trim(bytes)
}
fn format_last_write_time(modified: SystemTime) -> Option<String> {
    crate::platform_services::format_save_last_write_time(modified)
}
const SYSTEM_MSS: &str = "majiro_system.mss";
const READMARK_MSS: &str = "majiro_readmark.mss";
#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::MemoryStore;
    use encoding_rs::SHIFT_JIS;
    use formats::save::{SavFile, SavHeader, SerValue};

    fn test_host() -> EngineHost {
        let vfs = Vfs::from_memory(Vec::new()).expect("memory vfs");
        EngineHost::new(vfs)
    }
    fn set_pixel(host: &mut EngineHost, handle: u32, x: u32, y: u32, rgba: [u8; 4]) {
        let page = host.pages.get_mut(&handle).expect("page");
        let offset = (y as usize * page.width as usize + x as usize) * 4;
        Arc::make_mut(&mut page.pixels)[offset..offset + 4].copy_from_slice(&rgba);
    }
    fn get_pixel(host: &EngineHost, handle: u32, x: u32, y: u32) -> [u8; 4] {
        let page = host.pages.get(&handle).expect("page");
        let offset = (y as usize * page.width as usize + x as usize) * 4;
        [
            page.pixels[offset],
            page.pixels[offset + 1],
            page.pixels[offset + 2],
            page.pixels[offset + 3],
        ]
    }
    fn fill_pixels(host: &mut EngineHost, handle: u32, rgba: [u8; 4]) {
        let page = host.pages.get_mut(&handle).expect("page");
        for pixel in Arc::make_mut(&mut page.pixels).chunks_exact_mut(4) {
            pixel.copy_from_slice(&rgba);
        }
    }
    fn get_indexed_sample(host: &EngineHost, handle: u32, x: u32, y: u32) -> u8 {
        let page = host.pages.get(&handle).expect("page");
        native_8bit_sample(page, x as usize, y as usize)
    }
    fn set_alpha_mask(
        host: &mut EngineHost,
        color_page: u32,
        alpha_page: u32,
        mask: &[u8],
    ) {
        {
            let color = host.pages.get_mut(&color_page).expect("color");
            let pixels = Arc::make_mut(&mut color.pixels);
            for (index, value) in mask.iter().enumerate() {
                pixels[index * 4 + 3] = 255 - *value;
            }
            color.alpha_masked = true;
        }
        let alpha = host.pages.get_mut(&alpha_page).expect("alpha");
        let samples = Arc::make_mut(alpha.indexed_samples.as_mut().expect("samples"));
        samples[..mask.len()].copy_from_slice(mask);
        let pixels = Arc::make_mut(&mut alpha.pixels);
        for (index, value) in mask.iter().enumerate() {
            pixels[index * 4..index * 4 + 3].fill(*value);
            pixels[index * 4 + 3] = 255;
        }
    }

    fn save_bytes(layout: &SavLayout, description: &[u8]) -> Vec<u8> {
        let mut header = SavHeader::new(layout);
        let len = description.len().min(127);
        header.description[..len].copy_from_slice(&description[..len]);
        let mut save = SavFile {
            header,
            thumbnail: None,
            script_state: vec![Default::default()],
            global_slot_heads: Vec::new(),
            thread_slot_heads: Vec::new(),
            local_slot_heads: Vec::new(),
            globals: vec![SerValue::Int(7)],
            thread_globals: Vec::new(),
            locals: Vec::new(),
        };
        write_sav_with_layout(&mut save, layout).expect("write save fixture")
    }

    #[test]
    fn save_reads_auto_detect_layouts_and_writes_profile_layout() {
        let store = Arc::new(MemoryStore::new());
        let vfs = Vfs::from_memory(Vec::new()).expect("memory vfs");
        let mut host = EngineHost::new(vfs);
        assert_eq!(host.sav_layout(), SavLayout::OWARUSEKAI);
        host.set_save_store(store.clone());
        for (index, layout) in SavLayout::ALL.into_iter().enumerate() {
            let slot = index as i64;
            let description = format!("LAYOUT {index} DESCRIPTION");
            store
                .write(
                    &format!("majiro_{slot:04}.sav"),
                    &save_bytes(&layout, description.as_bytes()),
                )
                .unwrap();
            assert_eq!(host.save_read_meta_impl(slot), description);
            let parsed = host.save_read_slot_impl(slot).expect("read slot");
            assert_eq!(&parsed.header.magic[..15], &layout.magic[..]);
            assert_eq!(parsed.header.audio_blob.len(), layout.audio_blob_size());
            assert!(matches!(parsed.globals.as_slice(), [SerValue::Int(7)]));
        }
        // V102 经 1.103 档案读取后仍用 profile 布局写回（写路径不随读到的 magic 改变）。
        let v102 = host.save_read_slot_impl(0).expect("read v102");
        assert!(host.save_write_slot_impl(0, &v102, &MssFile::default()));
        let written = store.read("majiro_0000.sav").unwrap().unwrap();
        assert_eq!(SavLayout::detect(&written), Some(SavLayout::OWARUSEKAI));
        // profile 切换为 V102 后按 V102 写入并保留 0x2E0 音频 blob。
        host.set_sav_layout(SavLayout::V102);
        let v102 = host.save_read_slot_impl(0).expect("read slot");
        assert!(host.save_write_slot_impl(1, &v102, &MssFile::default()));
        let written = store.read("majiro_0001.sav").unwrap().unwrap();
        assert_eq!(SavLayout::detect(&written), Some(SavLayout::V102));
        let written_save = host.save_read_slot_impl(1).expect("read written v102");
        assert_eq!(written_save.header.audio_blob.len(), 0x2E0);
        // 标题补丁按检测布局处理 V102 头长。
        host.save_write_title_impl(1, b"V102 TITLE");
        assert_eq!(host.save_read_meta_impl(1), "V102 TITLE");
    }

    #[test]
    fn make_thumbnail_rect_samples_four_points_and_preserves_destination_alpha() {
        let mut host = test_host();
        let source = host.page_create_impl(10, 10, false);
        let source_pixel = |x: u32, y: u32| -> [u8; 4] {
            [
                (x * 7 + y * 3) as u8,
                (x * 5 + y * 11) as u8,
                (x * 13 + y * 2) as u8,
                255,
            ]
        };
        for y in 0..10 {
            for x in 0..10 {
                set_pixel(&mut host, source, x, y, source_pixel(x, y));
            }
        }
        let destination = host.page_create_impl(2, 2, false);
        fill_pixels(&mut host, destination, [9, 8, 7, 77]);
        let rect = host
            .save_make_thumbnail_rect_impl(source, 0, 0, 10, 10, destination, 0, 0, 2, 2)
            .expect("rectangle");
        assert_eq!(rect, [0, 0, 2, 2]);
        let cw: i64 = 10 / 2;
        let ch: i64 = 10 / 2;
        let offsets = [
            (cw / 5, ch / 5),
            (2 * cw / 5, 3 * ch / 5),
            (3 * cw / 5, 4 * ch / 5),
            (4 * cw / 5, 2 * ch / 5),
        ];
        for y in 0..2usize {
            for x in 0..2usize {
                let px = (10 * x as i64 / 2) as u32;
                let py = (10 * y as i64 / 2) as u32;
                let mut totals = [0u32; 3];
                for (offset_x, offset_y) in offsets {
                    let rgba = source_pixel(px + offset_x as u32, py + offset_y as u32);
                    for channel in 0..3 {
                        totals[channel] += u32::from(rgba[channel]);
                    }
                }
                let expected = [
                    (totals[0] / 4) as u8,
                    (totals[1] / 4) as u8,
                    (totals[2] / 4) as u8,
                    77,
                ];
                assert_eq!(get_pixel(&host, destination, x as u32, y as u32), expected);
            }
        }
    }

    #[test]
    fn make_thumbnail_rect_clips_and_clears_destination_antidata() {
        let mut host = test_host();
        let source = host.page_create_impl(4, 4, false);
        let source_pixel = |x: u32, y: u32| -> [u8; 4] {
            [(y * 4 + x) as u8 * 10, 0, 0, 255]
        };
        for y in 0..4 {
            for x in 0..4 {
                set_pixel(&mut host, source, x, y, source_pixel(x, y));
            }
        }
        let destination = host.page_create_with_antidata_impl(2, 2, false);
        let dest_alpha = *host.alpha_bindings.get(&destination).expect("alpha");
        for y in 0..2 {
            for x in 0..2 {
                set_pixel(&mut host, destination, x, y, [5, 5, 5, 255]);
            }
        }
        set_alpha_mask(&mut host, destination, dest_alpha, &[200, 200, 200, 200]);
        let rect = host
            .save_make_thumbnail_rect_impl(source, 0, 0, 4, 4, destination, 1, 1, 2, 2)
            .expect("rectangle");
        assert_eq!(rect, [1, 1, 1, 1]);
        let average = (0 + 10 + 50 + 40) / 4;
        assert_eq!(get_pixel(&host, destination, 1, 1), [average, 0, 0, 255]);
        assert_eq!(get_indexed_sample(&host, dest_alpha, 1, 1), 0);
        assert_eq!(get_pixel(&host, destination, 0, 0), [5, 5, 5, 55]);
        assert_eq!(get_indexed_sample(&host, dest_alpha, 0, 0), 200);

        let clipped = host.page_create_impl(2, 2, false);
        fill_pixels(&mut host, clipped, [9, 0, 0, 9]);
        let rect = host
            .save_make_thumbnail_rect_impl(source, 0, 0, 4, 4, clipped, -1, -1, 2, 2)
            .expect("rectangle");
        assert_eq!(rect, [0, 0, 1, 1]);
        let clipped_average = (100 + 140 + 150 + 110) / 4;
        assert_eq!(
            get_pixel(&host, clipped, 0, 0),
            [clipped_average as u8, 0, 0, 9]
        );
        assert_eq!(get_pixel(&host, clipped, 1, 1), [9, 0, 0, 9]);
    }

    #[test]
    fn make_thumbnail_rect_rejects_invalid_dimensions_rect_and_depth() {
        let mut host = test_host();
        let source = host.page_create_impl(4, 4, false);
        fill_pixels(&mut host, source, [10, 20, 30, 255]);
        let destination = host.page_create_impl(4, 4, false);
        fill_pixels(&mut host, destination, [1, 2, 3, 4]);
        let before = host.pages.get(&destination).unwrap().pixels.clone();
        for call in [
            (source, 0, 0, 0, 4, destination, 0, 0, 4, 4),
            (source, 0, 0, 4, 4, destination, 0, 0, 0, 4),
            (source, 0, 0, 4, 4, destination, 0, 0, 4, 32769),
            (source, 0, 0, 4, 32768, destination, 0, 0, 32768, 32768),
            (source, -1, 0, 2, 2, destination, 0, 0, 2, 2),
            (source, 0, -1, 2, 2, destination, 0, 0, 2, 2),
            (source, 0, 0, 5, 4, destination, 0, 0, 4, 4),
            (source, 3, 0, 2, 2, destination, 0, 0, 2, 2),
            (source, 0, 3, 2, 2, destination, 0, 0, 2, 2),
            (source, 0, 0, 4, 4, destination, 100, 0, 2, 2),
        ] {
            assert!(
                host.save_make_thumbnail_rect_impl(
                    call.0, call.1, call.2, call.3, call.4, call.5, call.6, call.7,
                    call.8, call.9,
                )
                .is_none()
            );
            assert_eq!(host.pages.get(&destination).unwrap().pixels, before);
        }
        let indexed_source = host.page_create_impl(2, 2, true);
        let plain = host.page_create_impl(2, 2, false);
        fill_pixels(&mut host, plain, [7, 7, 7, 7]);
        let plain_before = host.pages.get(&plain).unwrap().pixels.clone();
        assert!(host
            .save_make_thumbnail_rect_impl(indexed_source, 0, 0, 2, 2, plain, 0, 0, 2, 2)
            .is_none());
        assert_eq!(host.pages.get(&plain).unwrap().pixels, plain_before);
        let indexed_destination = host.page_create_impl(2, 2, true);
        let indexed_before = host
            .pages
            .get(&indexed_destination)
            .unwrap()
            .pixels
            .clone();
        assert!(host
            .save_make_thumbnail_rect_impl(
                plain,
                0,
                0,
                2,
                2,
                indexed_destination,
                0,
                0,
                2,
                2,
            )
            .is_none());
        assert_eq!(
            host.pages.get(&indexed_destination).unwrap().pixels,
            indexed_before
        );
    }

    #[test]
    fn make_thumbnail_rect_freezes_same_page_source() {
        let mut host = test_host();
        let page = host.page_create_impl(3, 1, false);
        set_pixel(&mut host, page, 0, 0, [11, 1, 1, 255]);
        set_pixel(&mut host, page, 1, 0, [22, 2, 2, 255]);
        set_pixel(&mut host, page, 2, 0, [33, 3, 3, 255]);
        let rect = host
            .save_make_thumbnail_rect_impl(page, 0, 0, 2, 1, page, 1, 0, 2, 1)
            .expect("rectangle");
        assert_eq!(rect, [1, 0, 2, 1]);
        assert_eq!(get_pixel(&host, page, 0, 0), [11, 1, 1, 255]);
        assert_eq!(get_pixel(&host, page, 1, 0), [11, 1, 1, 255]);
        assert_eq!(get_pixel(&host, page, 2, 0), [22, 2, 2, 255]);
    }

    fn push_history_rec(buf: &mut [u8], payload: &[u8]) {
        let total = payload.len() + 3;
        let keep = buf.len() - total;
        buf.copy_within(total.., 0);
        buf[keep..keep + payload.len()].copy_from_slice(payload);
        buf[keep + payload.len()] = 0;
        let end = buf.len();
        buf[end - 2..].copy_from_slice(&(total as u16).to_le_bytes());
    }

    fn read_history_recs_from_end(buf: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut cursor = buf.len();
        while cursor >= 3 {
            let total = u16::from_le_bytes([buf[cursor - 2], buf[cursor - 1]]) as usize;
            if total == 0 || total < 3 || total > cursor || buf[cursor - 3] != 0 {
                break;
            }
            out.push(buf[cursor - total..cursor - 3].to_vec());
            cursor -= total;
        }
        out
    }

    #[test]
    fn sidecar_lossless_roundtrip_and_pc_semantic_substitutions() {
        assert_eq!(
            save_encoding::sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let sidecar_root = std::env::temp_dir().join(format!(
            "remajiro-sidecar-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&sidecar_root);
        let store = Arc::new(MemoryStore::new());
        let mut host = test_host();
        host.set_save_store(store.clone());
        host.set_sidecar_dir(sidecar_root.clone());

        // 构造覆盖全部反例字符的合成存档（不含任何作品台词）
        let desc_orig = "澪・栞〜咲良♪♥";
        let mut header = SavHeader::new(&SavLayout::OWARUSEKAI);
        header.description[..desc_orig.len()].copy_from_slice(desc_orig.as_bytes());
        let (papa_sjis, _, _) = SHIFT_JIS.encode("ﾊﾟﾊﾟ");
        for rec in [
            "我买了個包".as_bytes(),
            "“喆”先生".as_bytes(),
            "冴・優花・囧〜♪♥".as_bytes(),
            papa_sjis.as_ref(),
        ] {
            push_history_rec(&mut header.text_state_blob, rec);
        }
        let complex = formats::save::ComplexPayload {
            dims: [2, 1, 1],
            entries: vec![
                Some(Arc::from("澪♪\0".as_bytes())),
                Some(Arc::from(papa_sjis.as_ref())),
            ],
        };
        let save = SavFile {
            header,
            thumbnail: None,
            script_state: vec![Default::default()],
            global_slot_heads: Vec::new(),
            thread_slot_heads: Vec::new(),
            local_slot_heads: Vec::new(),
            globals: vec![
                SerValue::String(Arc::from("咲良・栞〜♥\0".as_bytes())),
                SerValue::Complex(Arc::new(complex)),
            ],
            thread_globals: vec![SerValue::String(Arc::from("冴\0".as_bytes()))],
            locals: vec![SerValue::String(Arc::from("優花\0".as_bytes()))],
        };
        let sys = MssFile {
            keys: vec![1u32],
            values: vec![SerValue::String(Arc::from("囧・我买了個包♪\0".as_bytes()))],
            header_tail: Vec::new(),
        };

        assert!(host.save_write_slot_impl(1, &save, &sys));

        // 1. 磁盘文件为 PC 编码：无 UTF-8 残留，有语义等价替换（・→·、〜→～），无 HTML 实体
        let disk_bytes = store.read("majiro_0001.sav").unwrap().unwrap();
        let disk_sav = read_sav_with_layout(&disk_bytes, &SavLayout::OWARUSEKAI).unwrap();
        let disk_desc_raw = nul_trim(&disk_sav.header.description);
        assert!(crate::text::unicode_override_text(disk_desc_raw).is_none());
        assert!(!disk_desc_raw.windows(2).any(|w| w == b"&#"));
        let disk_desc_gbk = encoding_rs::GBK
            .decode_without_bom_handling_and_without_replacement(disk_desc_raw)
            .expect("disk desc valid GBK");
        assert_eq!(disk_desc_gbk, "澪·栞～咲良??");

        // 2. 本机读回经侧车逐字节无损还原（说明、历史、globals/thread/locals/Complex、system）
        assert_eq!(host.save_read_meta_impl(1), desc_orig);
        let loaded = host.save_read_slot_impl(1).expect("read slot 1");
        assert_eq!(nul_trim(&loaded.header.description), desc_orig.as_bytes());
        let recs = read_history_recs_from_end(&loaded.header.text_state_blob);
        assert_eq!(recs[0], papa_sjis.as_ref());
        assert_eq!(recs[1], "冴・優花・囧〜♪♥".as_bytes());
        assert_eq!(recs[2], "“喆”先生".as_bytes());
        assert_eq!(recs[3], "我买了個包".as_bytes());
        match &loaded.globals[0] {
            SerValue::String(b) => assert_eq!(b.as_ref(), "咲良・栞〜♥\0".as_bytes()),
            _ => panic!("expected global string"),
        }
        match &loaded.globals[1] {
            SerValue::Complex(c) => {
                assert_eq!(c.entries[0].as_deref(), Some("澪♪\0".as_bytes()));
                assert_eq!(nul_trim(c.entries[1].as_deref().unwrap()), papa_sjis.as_ref());
            }
            _ => panic!("expected complex"),
        }
        match &loaded.thread_globals[0] {
            SerValue::String(b) => assert_eq!(b.as_ref(), "冴\0".as_bytes()),
            _ => panic!("expected thread string"),
        }
        match &loaded.locals[0] {
            SerValue::String(b) => assert_eq!(b.as_ref(), "優花\0".as_bytes()),
            _ => panic!("expected local string"),
        }
        let loaded_sys = host.save_read_system_impl().expect("read system");
        match &loaded_sys.values[0] {
            SerValue::String(b) => assert_eq!(b.as_ref(), "囧・我买了個包♪\0".as_bytes()),
            _ => panic!("expected system string"),
        }

        // 3. 复制存档自动共享同哈希侧车；改标题后新哈希侧车同步更新
        host.save_copy_slot_impl(1, 2);
        assert_eq!(host.save_read_meta_impl(2), desc_orig);
        host.save_write_title_impl(2, "新标题・♪♥".as_bytes());
        assert_eq!(host.save_read_meta_impl(2), "新标题・♪♥");
        let loaded2 = host.save_read_slot_impl(2).expect("read slot 2");
        assert_eq!(
            read_history_recs_from_end(&loaded2.header.text_state_blob)[1],
            "冴・優花・囧〜♪♥".as_bytes()
        );

        // 4. 侧车损坏或哈希不符时静默回退启发式，不崩溃
        let hash1 = save_encoding::sha256_hex(&disk_bytes);
        let sc_path = sidecar_root.join(format!("{hash1}.json"));
        std::fs::write(&sc_path, b"{corrupt json").unwrap();
        assert_eq!(host.save_read_meta_impl(1), "澪·栞～咲良??");
        std::fs::write(
            &sc_path,
            br#"{"version":1,"sav_hash":"0000","description":[65]}"#,
        )
        .unwrap();
        assert_eq!(host.save_read_meta_impl(1), "澪·栞～咲良??");

        // 5. 侧车数量清理
        for i in 0..5 {
            std::fs::write(sidecar_root.join(format!("dummy_{i}.json")), b"{}").unwrap();
        }
        save_encoding::prune_sidecar_dir(&sidecar_root, 2);
        let remaining = std::fs::read_dir(&sidecar_root)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
            .count();
        assert!(remaining <= 2);

        let _ = std::fs::remove_dir_all(&sidecar_root);
    }

    #[test]
    fn fallback_heuristic_handles_gbk_ext_halfwidth_kana_and_ja_mode() {
        // 1. 纯半角片假名 "ﾊﾟﾊﾟ" (CP932 CA DF CA DF) 判为日文，绝不误判成中文
        let (papa_sjis, _, _) = SHIFT_JIS.encode("ﾊﾟﾊﾟ");
        assert_eq!(
            save_encoding::classify_non_utf8(&papa_sjis),
            save_encoding::TextEncodingGuess::SjisStrong
        );
        assert_eq!(save_encoding::decode_save_text(&papa_sjis, true, Some(true)), "ﾊﾟﾊﾟ");
        assert_eq!(save_encoding::decode_save_text(&papa_sjis, false, None), "ﾊﾟﾊﾟ");

        // 2. 含 GBK 扩展区汉字的中文词/句无侧车时仍正确判为中文（含 ja 模式）
        for sample in ["我买了個包", "“喆”先生", "咲良", "優花"] {
            let (gbk, _, unmappable) = encoding_rs::GBK.encode(sample);
            assert!(!unmappable, "{sample}");
            assert_eq!(
                save_encoding::classify_non_utf8(&gbk),
                save_encoding::TextEncodingGuess::GbkStrong,
                "expected GbkStrong for {sample}"
            );
            assert_eq!(save_encoding::decode_save_text(&gbk, false, None), sample);
            assert_eq!(save_encoding::decode_save_text(&gbk, true, None), sample);
        }

        // 2b. 几乎没有假名的连续汉字 CP932 文本不能误判成 GBK（、。按 GBK 会解成 丄丅）
        for sample in ["亜哀愛、悪握圧扱。", "暗案以位依、委意易異。", "一右雨円王音"] {
            let (sjis, _, unmappable) = SHIFT_JIS.encode(sample);
            assert!(!unmappable, "{sample}");
            assert_eq!(
                save_encoding::classify_non_utf8(&sjis),
                save_encoding::TextEncodingGuess::SjisStrong,
                "expected SjisStrong for {sample}"
            );
            for prefer_gbk in [false, true] {
                assert_eq!(save_encoding::decode_save_text(&sjis, prefer_gbk, None), sample);
            }
        }

        // 3. 单字 GBK 扩展区（澪/栞/冴/囧）在同存档中文上下文倾向辅助下正确解为中文
        for ch in ["澪", "栞", "冴", "囧"] {
            let (gbk, _, _) = encoding_rs::GBK.encode(ch);
            assert_eq!(save_encoding::decode_save_text(&gbk, false, Some(true)), ch);
            assert_eq!(save_encoding::decode_save_text(&gbk, true, Some(true)), ch);
        }

        // 4. ja 模式读取无侧车中文档（标题 + 历史），再存盘不把中文写坏为 ???
        let store = Arc::new(MemoryStore::new());
        let mut ja_host = test_host(); // patch=None, overlay=None -> ja 模式
        assert!(!ja_host.is_localized_zh());
        ja_host.set_save_store(store.clone());

        let mut header = SavHeader::new(&SavLayout::OWARUSEKAI);
        let (gbk_title, _, _) = encoding_rs::GBK.encode("我买了個包");
        header.description[..gbk_title.len()].copy_from_slice(&gbk_title);
        let (gbk_mio, _, _) = encoding_rs::GBK.encode("澪");
        let (gbk_line, _, _) = encoding_rs::GBK.encode("“喆”先生与咲良");
        push_history_rec(&mut header.text_state_blob, &gbk_line);
        push_history_rec(&mut header.text_state_blob, &gbk_mio);
        let (sjis_script, _, _) = SHIFT_JIS.encode("●vsバトル戦.mjo");
        let mut pc_cn_sav = SavFile {
            header,
            thumbnail: None,
            script_state: vec![Default::default()],
            global_slot_heads: Vec::new(),
            thread_slot_heads: Vec::new(),
            local_slot_heads: Vec::new(),
            globals: vec![SerValue::String(Arc::from(sjis_script.as_ref()))],
            thread_globals: Vec::new(),
            locals: Vec::new(),
        };
        let raw_pc = write_sav_with_layout(&mut pc_cn_sav, &SavLayout::OWARUSEKAI).unwrap();
        store.write("majiro_0001.sav", &raw_pc).unwrap();

        // ja 模式读列表标题、历史均显示中文，Shift-JIS 脚本名变量保持原字节
        assert_eq!(ja_host.save_read_meta_impl(1), "我买了個包");
        let loaded = ja_host.save_read_slot_impl(1).expect("ja reads cn save");
        let recs = read_history_recs_from_end(&loaded.header.text_state_blob);
        assert_eq!(recs[0], "澪".as_bytes());
        assert_eq!(recs[1], "“喆”先生与咲良".as_bytes());
        match &loaded.globals[0] {
            SerValue::String(b) => assert_eq!(nul_trim(b), sjis_script.as_ref()),
            _ => panic!("expected sjis script name untouched"),
        }

        // ja 模式再存盘：中文历史不会变成 ???
        assert!(ja_host.save_write_slot_impl(2, &loaded, &MssFile::default()));
        let loaded2 = ja_host.save_read_slot_impl(2).expect("read re-saved slot");
        let recs2 = read_history_recs_from_end(&loaded2.header.text_state_blob);
        assert_eq!(recs2[0], "澪".as_bytes());
        assert_eq!(recs2[1], "“喆”先生与咲良".as_bytes());
    }

    #[test]
    fn char_table_games_keep_cp932_saves_in_pc_form() {
        let store = Arc::new(MemoryStore::new());
        let mut host = test_host();
        host.set_save_store(store.clone());
        host.set_char_restore(crate::char_restore::CharRestore::new(vec![('澪', '你')]));
        // 单看字节会被判成 GBK 中文的文本，在这类游戏里仍是脚本原有的 CP932 字节。
        let (title, _, _) = encoding_rs::GBK.encode("我买了個包");
        let decoded = sjis_to_string(&title);
        let mut header = SavHeader::new(&SavLayout::OWARUSEKAI);
        header.description[..title.len()].copy_from_slice(&title);
        push_history_rec(&mut header.text_state_blob, &title);
        let mut pc = SavFile {
            header,
            thumbnail: None,
            script_state: vec![Default::default()],
            global_slot_heads: Vec::new(),
            thread_slot_heads: Vec::new(),
            local_slot_heads: Vec::new(),
            globals: vec![SerValue::String(Arc::from(title.as_ref()))],
            thread_globals: Vec::new(),
            locals: Vec::new(),
        };
        let raw = write_sav_with_layout(&mut pc, &SavLayout::OWARUSEKAI).unwrap();
        store.write("majiro_0001.sav", &raw).unwrap();
        assert_eq!(host.save_read_meta_impl(1), decoded);
        let mut loaded = host.save_read_slot_impl(1).unwrap();
        assert_eq!(nul_trim(&loaded.header.description), title.as_ref());
        assert_eq!(read_history_recs_from_end(&loaded.header.text_state_blob)[0], title.as_ref());
        // 运行期转成 UTF-8 的字符串写盘时仍回到 CP932，而且存的是未还原的脚本文字。
        loaded.globals = vec![SerValue::String(Arc::from("澪".as_bytes()))];
        assert!(host.save_write_slot_impl(2, &loaded, &MssFile::default()));
        let raw = store.read("majiro_0002.sav").unwrap().unwrap();
        let saved = read_sav_with_layout(&raw, &SavLayout::OWARUSEKAI).unwrap();
        assert_eq!(nul_trim(&saved.header.description), title.as_ref());
        match &saved.globals[0] {
            SerValue::String(b) => assert_eq!(nul_trim(b), SHIFT_JIS.encode("澪").0.as_ref()),
            _ => panic!("expected string"),
        }
    }

    #[test]
    fn patch_locale_controls_zh_detection() {
        assert!(save_encoding::is_zh_gbk_locale("zh"));
        assert!(save_encoding::is_zh_gbk_locale("zh-CN"));
        assert!(save_encoding::is_zh_gbk_locale("zh_Hans"));
        assert!(!save_encoding::is_zh_gbk_locale("en"));
        assert!(!save_encoding::is_zh_gbk_locale("ja"));
        assert!(!save_encoding::is_zh_gbk_locale("zh-TW"));
        assert!(!save_encoding::is_zh_gbk_locale(""));

        // 仅换图/英文/无 locale 的 patch.toml 不被误判为中文
        for (tag, toml_content, expected_zh) in [
            ("img-only", "format = 1\nid = \"hd\"\n[presentation]\nscale = 2\n", false),
            ("en-patch", "format = 1\nid = \"en\"\n[localization]\nlocale = \"en\"\n", false),
            ("zh-patch", "format = 1\nid = \"cn\"\n[localization]\nlocale = \"zh-CN\"\n", true),
        ] {
            let dir = std::env::temp_dir().join(format!(
                "remajiro-patch-loc-{tag}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("patch.toml"), toml_content).unwrap();
            let bundle = crate::patch::PatchBundle::load(&dir).expect("load synthetic patch");
            let vfs = Vfs::from_memory(Vec::new()).expect("vfs");
            let host = EngineHost::with_profile(vfs, None, Some(bundle), &crate::profile::GameProfile::OWARUSEKAI)
                .expect("host");
            assert_eq!(host.is_localized_zh(), expected_zh, "case {tag}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

}