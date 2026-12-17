use super::*;
use super::pixel_ops;
use crate::SystemTime;
use encoding_rs::SHIFT_JIS;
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
        self.prepare_sav_for_disk(&mut save);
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
        transcode_ser_values_for_write(&mut system.values, self.is_localized_zh());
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
        match read_sav_with_layout(&bytes, &layout) {
            Ok(mut save) => {
                self.normalize_sav_from_disk(&mut save);
                self.save_description = nul_trim(&save.header.description).to_vec();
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
        match read_mss(&bytes) {
            Ok(mut system) => {
                if self.is_localized_zh() {
                    transcode_ser_values_for_read(&mut system.values, true);
                }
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
        let localized = self.localize_save_description_impl(title);
        let disk_desc = encode_pc_description_slice(&localized, self.is_localized_zh());
        let layout = self.sav_layout_for_bytes(&bytes);
        if let Err(error) = patch_sav_description_with_layout(&mut bytes, &disk_desc, &layout)
        {
            eprintln!("[SAVE] rejected title patch {}: {}", name, error);
            return;
        }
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
        self.storage
            .read(&name)
            .ok()
            .flatten()
            .and_then(|bytes| {
                let layout = self.sav_layout_for_bytes(&bytes);
                read_sav_meta_with_layout(&bytes, &layout).ok()
            })
            .map(|(header, _)| {
                let text = self.description_text(&header.description);
                self.remember_save_description_bytes(&text);
                text
            })
            .unwrap_or_default()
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
        self.patch.is_some() || self.vfs.overlay.is_some()
    }
    pub(super) fn prepare_sav_for_disk(&self, save: &mut SavFile) {
        let use_gbk = self.is_localized_zh();
        save.header.description = encode_pc_description(&save.header.description, use_gbk);
        save.header.text_state_blob =
            transcode_history_buf_for_write(&save.header.text_state_blob, use_gbk);
        transcode_ser_values_for_write(&mut save.globals, use_gbk);
        transcode_ser_values_for_write(&mut save.thread_globals, use_gbk);
        transcode_ser_values_for_write(&mut save.locals, use_gbk);
    }
    pub(super) fn normalize_sav_from_disk(&self, save: &mut SavFile) {
        if !self.is_localized_zh() {
            return;
        }
        save.header.text_state_blob =
            transcode_history_buf_for_read(&save.header.text_state_blob, true);
        transcode_ser_values_for_read(&mut save.globals, true);
        transcode_ser_values_for_read(&mut save.thread_globals, true);
        transcode_ser_values_for_read(&mut save.locals, true);
    }
    pub(super) fn description_text(&self, raw: &[u8]) -> String {
        decode_save_text(raw, self.is_localized_zh())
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
    bytes.split(|byte| *byte == 0).next().unwrap_or(bytes)
}
fn decode_sjis(bytes: &[u8]) -> String {
    SHIFT_JIS.decode(bytes).0.into_owned()
}
/// 将 UTF-8 文本编码为 PC 兼容单/双字节编码（中文汉化用 GBK，原版/日文用 CP932）。
/// 不可编码字符以 ASCII `?` 替换，不产生 `&#...;` HTML 实体，也不包含嵌入 NUL。
fn encode_pc_text(text: &str, use_gbk: bool) -> Vec<u8> {
    let encoding = if use_gbk { encoding_rs::GBK } else { SHIFT_JIS };
    let mut out = Vec::with_capacity(text.len());
    let mut ch_buf = [0u8; 4];
    for ch in text.chars() {
        if ch == '\0' {
            continue;
        }
        if ch.is_ascii() {
            out.push(ch as u8);
            continue;
        }
        let s = ch.encode_utf8(&mut ch_buf);
        let (encoded, _, had_unmappable) = encoding.encode(s);
        if had_unmappable {
            out.push(b'?');
        } else {
            out.extend_from_slice(&encoded);
        }
    }
    out
}
fn encode_pc_description_slice(raw: &[u8], use_gbk: bool) -> Vec<u8> {
    let trimmed = nul_trim(raw);
    if let Some(text) = crate::text::unicode_override_text(trimmed) {
        let encoding = if use_gbk { encoding_rs::GBK } else { SHIFT_JIS };
        let mut out = Vec::with_capacity(127);
        let mut ch_buf = [0u8; 4];
        for ch in text.chars() {
            if ch == '\0' {
                continue;
            }
            if ch.is_ascii() {
                if out.len() + 1 > 127 {
                    break;
                }
                out.push(ch as u8);
                continue;
            }
            let s = ch.encode_utf8(&mut ch_buf);
            let (encoded, _, had_unmappable) = encoding.encode(s);
            let piece: &[u8] = if had_unmappable { b"?" } else { &encoded };
            if out.len() + piece.len() > 127 {
                break;
            }
            out.extend_from_slice(piece);
        }
        return out;
    }
    trimmed[..trimmed.len().min(127)].to_vec()
}
fn encode_pc_description(raw: &[u8; 128], use_gbk: bool) -> [u8; 128] {
    let encoded = encode_pc_description_slice(raw, use_gbk);
    let mut out = [0u8; 128];
    let len = encoded.len().min(127);
    out[..len].copy_from_slice(&encoded[..len]);
    out
}
/// 区分 GBK 简体中文与 CP932 日文：仅当字节流能严格按 GBK 解码、包含 GB2312 双字节区
/// （`0xA1..=0xF7` + `0xA1..=0xFE`）且不含 Shift-JIS 假名/标点前导字节（`0x81..=0x9F`）时
/// 判定为 GBK，避免误把含假名或 Shift-JIS 脚本名的变量转码。
fn looks_like_gbk_over_sjis(bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.is_ascii() {
        return false;
    }
    if encoding_rs::GBK
        .decode_without_bom_handling_and_without_replacement(bytes)
        .is_none()
    {
        return false;
    }
    let mut gb2312_pairs = 0usize;
    let mut sjis_low_lead_pairs = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            i += 1;
            continue;
        }
        let Some(&next) = bytes.get(i + 1) else {
            return false;
        };
        if (0x81..=0x9F).contains(&b) {
            sjis_low_lead_pairs += 1;
        } else if (0xA1..=0xF7).contains(&b) && (0xA1..=0xFE).contains(&next) {
            gb2312_pairs += 1;
        }
        i += 2;
    }
    gb2312_pairs > 0 && sjis_low_lead_pairs == 0
}
fn decode_save_text(raw: &[u8], prefer_gbk: bool) -> String {
    let raw = nul_trim(raw);
    if let Some(text) = crate::text::unicode_override_text(raw) {
        return text.to_owned();
    }
    if prefer_gbk && looks_like_gbk_over_sjis(raw) {
        if let Some(decoded) =
            encoding_rs::GBK.decode_without_bom_handling_and_without_replacement(raw)
        {
            return decoded.into_owned();
        }
    }
    decode_sjis(raw)
}
/// 解析 40,000 字节右对齐反向链表 `history_buf`（`[payload][0x00][u16_le(total)]`），
/// 转换每条记录后以完全相同的定长结构重建。若不含需转码记录或格式不符则原样返回。
fn map_history_buf<F>(blob: &[u8], mut transform: F) -> Vec<u8>
where
    F: FnMut(&[u8]) -> Option<Vec<u8>>,
{
    if blob.len() < 3 {
        return blob.to_vec();
    }
    let mut records: Vec<Vec<u8>> = Vec::new();
    let mut any_changed = false;
    let mut cursor = blob.len();
    while cursor >= 3 {
        let total = u16::from_le_bytes([blob[cursor - 2], blob[cursor - 1]]) as usize;
        if total == 0 {
            break;
        }
        if total < 3 || total > cursor || blob[cursor - 3] != 0 {
            return blob.to_vec();
        }
        let payload = &blob[cursor - total..cursor - 3];
        if let Some(mapped) = transform(payload) {
            any_changed = true;
            records.push(mapped);
        } else {
            records.push(payload.to_vec());
        }
        cursor -= total;
    }
    if !any_changed {
        return blob.to_vec();
    }
    records.reverse();
    let mut rebuilt = vec![0u8; blob.len()];
    for payload in records {
        let trimmed = nul_trim(&payload);
        let total = trimmed.len().saturating_add(3);
        if total > rebuilt.len() || total > usize::from(u16::MAX) {
            continue;
        }
        let keep = rebuilt.len() - total;
        rebuilt.copy_within(total.., 0);
        rebuilt[keep..keep + trimmed.len()].copy_from_slice(trimmed);
        rebuilt[keep + trimmed.len()] = 0;
        let end = rebuilt.len();
        rebuilt[end - 2..].copy_from_slice(&(total as u16).to_le_bytes());
    }
    rebuilt
}
fn transcode_history_buf_for_write(blob: &[u8], use_gbk: bool) -> Vec<u8> {
    map_history_buf(blob, |payload| {
        crate::text::unicode_override_text(payload).map(|text| encode_pc_text(text, use_gbk))
    })
}
fn transcode_history_buf_for_read(blob: &[u8], prefer_gbk: bool) -> Vec<u8> {
    if !prefer_gbk {
        return blob.to_vec();
    }
    map_history_buf(blob, |payload| {
        if crate::text::unicode_override_text(payload).is_some()
            || !looks_like_gbk_over_sjis(payload)
        {
            return None;
        }
        encoding_rs::GBK
            .decode_without_bom_handling_and_without_replacement(payload)
            .map(|decoded| decoded.into_owned().into_bytes())
    })
}
fn transcode_ser_values_for_write(values: &mut [formats::save::SerValue], use_gbk: bool) {
    use formats::save::{ComplexPayload, SerValue};
    for value in values.iter_mut() {
        match value {
            SerValue::String(bytes) => {
                if let Some(text) = crate::text::unicode_override_text(bytes) {
                    let mut encoded = encode_pc_text(text, use_gbk);
                    if bytes.ends_with(&[0]) {
                        encoded.push(0);
                    }
                    *bytes = Arc::from(encoded);
                }
            }
            SerValue::Complex(complex) => {
                let any_utf8 = complex
                    .entries
                    .iter()
                    .flatten()
                    .any(|entry| crate::text::unicode_override_text(entry).is_some());
                if any_utf8 {
                    let entries = complex
                        .entries
                        .iter()
                        .map(|opt| {
                            opt.as_ref().map(|entry| {
                                if let Some(text) = crate::text::unicode_override_text(entry) {
                                    let mut encoded = encode_pc_text(text, use_gbk);
                                    if entry.ends_with(&[0]) {
                                        encoded.push(0);
                                    }
                                    Arc::from(encoded)
                                } else {
                                    Arc::clone(entry)
                                }
                            })
                        })
                        .collect();
                    *complex = Arc::new(ComplexPayload {
                        dims: complex.dims,
                        entries,
                    });
                }
            }
            _ => {}
        }
    }
}
fn transcode_ser_values_for_read(values: &mut [formats::save::SerValue], prefer_gbk: bool) {
    use formats::save::{ComplexPayload, SerValue};
    if !prefer_gbk {
        return;
    }
    let decode_entry = |bytes: &[u8]| -> Option<Arc<[u8]>> {
        let trimmed = nul_trim(bytes);
        if crate::text::unicode_override_text(trimmed).is_some()
            || !looks_like_gbk_over_sjis(trimmed)
        {
            return None;
        }
        let decoded = encoding_rs::GBK
            .decode_without_bom_handling_and_without_replacement(trimmed)?;
        let mut out = decoded.into_owned().into_bytes();
        if bytes.ends_with(&[0]) {
            out.push(0);
        }
        Some(Arc::from(out))
    };
    for value in values.iter_mut() {
        match value {
            SerValue::String(bytes) => {
                if let Some(decoded) = decode_entry(bytes) {
                    *bytes = decoded;
                }
            }
            SerValue::Complex(complex) => {
                let mut changed = false;
                let entries: Vec<Option<Arc<[u8]>>> = complex
                    .entries
                    .iter()
                    .map(|opt| {
                        opt.as_ref().map(|entry| {
                            if let Some(decoded) = decode_entry(entry) {
                                changed = true;
                                decoded
                            } else {
                                Arc::clone(entry)
                            }
                        })
                    })
                    .collect();
                if changed {
                    *complex = Arc::new(ComplexPayload {
                        dims: complex.dims,
                        entries,
                    });
                }
            }
            _ => {}
        }
    }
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

    #[test]
    fn pc_encoding_roundtrip_description_history_and_vars() {
        // 1. 中文 UTF-8 说明写入 GBK（非 UTF-8、无 HTML 实体），读回一致
        let mut raw_desc = [0u8; 128];
        let zh_src = "序章：合成样例甲😀测试";
        raw_desc[..zh_src.len()].copy_from_slice(zh_src.as_bytes());
        let gbk_desc = encode_pc_description(&raw_desc, true);
        let gbk_trimmed = nul_trim(&gbk_desc);
        assert!(crate::text::unicode_override_text(gbk_trimmed).is_none());
        assert!(!gbk_trimmed.windows(2).any(|w| w == b"&#"));
        assert_eq!(decode_save_text(&gbk_desc, true), "序章：合成样例甲?测试");

        // 2. 兼容此前写出的 UTF-8 旧档说明
        assert_eq!(decode_save_text(&raw_desc, true), zh_src);
        assert_eq!(decode_save_text(&raw_desc, false), zh_src);

        // 3. CP932 日文说明在日文与中文模式下均不误判为 GBK
        let (sjis_jp, _, _) = SHIFT_JIS.encode("「あっ…朝？」");
        assert!(!looks_like_gbk_over_sjis(&sjis_jp));
        assert_eq!(decode_save_text(&sjis_jp, true), "「あっ…朝？」");
        assert_eq!(decode_save_text(&sjis_jp, false), "「あっ…朝？」");

        // 4. 40,000 字节 history_buf 写入转 GBK、读回转 UTF-8，且保持定长结构
        let mut hist = vec![0u8; 40_000];
        let push_rec = |buf: &mut [u8], payload: &[u8]| {
            let total = payload.len() + 3;
            let keep = buf.len() - total;
            buf.copy_within(total.., 0);
            buf[keep..keep + payload.len()].copy_from_slice(payload);
            buf[keep + payload.len()] = 0;
            let end = buf.len();
            buf[end - 2..].copy_from_slice(&(total as u16).to_le_bytes());
        };
        push_rec(&mut hist, "第一句中文对白".as_bytes());
        push_rec(&mut hist, &sjis_jp);
        let disk_hist = transcode_history_buf_for_write(&hist, true);
        assert_eq!(disk_hist.len(), 40_000);
        // 末尾记录仍是日文 CP932，前一条已转为 GBK
        let last_total = u16::from_le_bytes([disk_hist[39_998], disk_hist[39_999]]) as usize;
        assert_eq!(&disk_hist[40_000 - last_total..40_000 - 3], &sjis_jp[..]);
        let prev_end = 40_000 - last_total;
        let prev_total = u16::from_le_bytes([disk_hist[prev_end - 2], disk_hist[prev_end - 1]]) as usize;
        let prev_payload = &disk_hist[prev_end - prev_total..prev_end - 3];
        assert!(crate::text::unicode_override_text(prev_payload).is_none());
        assert!(looks_like_gbk_over_sjis(prev_payload));
        let restored_hist = transcode_history_buf_for_read(&disk_hist, true);
        assert_eq!(restored_hist.len(), 40_000);
        let r_last = u16::from_le_bytes([restored_hist[39_998], restored_hist[39_999]]) as usize;
        let r_prev_end = 40_000 - r_last;
        let r_prev_total = u16::from_le_bytes([restored_hist[r_prev_end - 2], restored_hist[r_prev_end - 1]]) as usize;
        assert_eq!(
            &restored_hist[r_prev_end - r_prev_total..r_prev_end - 3],
            "第一句中文对白".as_bytes()
        );

        // 5. SerValue::String：中文变量往返 GBK，Shift-JIS 脚本名不被误改
        let (sjis_script, _, _) = SHIFT_JIS.encode("●vsバトル戦.mjo");
        let mut vals = vec![
            SerValue::String(Arc::from("主角名称\0".as_bytes())),
            SerValue::String(Arc::from(sjis_script.as_ref())),
        ];
        transcode_ser_values_for_write(&mut vals, true);
        match &vals[0] {
            SerValue::String(b) => {
                assert!(b.ends_with(&[0]));
                assert!(looks_like_gbk_over_sjis(nul_trim(b)));
            }
            _ => panic!("expected string"),
        }
        match &vals[1] {
            SerValue::String(b) => assert_eq!(b.as_ref(), sjis_script.as_ref()),
            _ => panic!("expected string"),
        }
        transcode_ser_values_for_read(&mut vals, true);
        match &vals[0] {
            SerValue::String(b) => assert_eq!(b.as_ref(), "主角名称\0".as_bytes()),
            _ => panic!("expected string"),
        }
        match &vals[1] {
            SerValue::String(b) => assert_eq!(b.as_ref(), sjis_script.as_ref()),
            _ => panic!("expected string"),
        }
    }

}