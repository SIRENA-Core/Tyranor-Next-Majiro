#![allow(clippy::too_many_arguments)]
use super::pixel_ops;
use super::pixel_ops::{
    blend_indexed_source_page_region, extcopy_rgb_page_region,
    extcopy_rgb_page_region_in_place, ExtCopyProfile,
};
use super::*;
impl EngineHost {
    pub(super) fn page_set_draw_mode_impl(&mut self, page: u32, mode: u32) {
        let page = base_page_handle(page);
        let Some(target) = self.pages.get_mut(&page) else {
            return;
        };
        if target.indexed_samples.is_some() {
            return;
        }
        if target.draw_mode != mode {
            target.draw_mode = mode;
            self.render_dirty = true;
        }
    }
    pub(super) fn pic_unpack_impl(&mut self, filename: &[u8]) {
        let _ = self.cached_page_template(filename);
    }
    pub(super) fn pic_unpack_into_impl(
        &mut self,
        dst_page: u32,
        filename: &[u8],
        dst_x: i32,
        dst_y: i32,
    ) {
        if dst_page == 0 {
            let _ = self.cached_page_template(filename);
            return;
        }
        let name = sjis_to_string(filename);
        if name.is_empty() {
            return;
        }
        let h = self.load_page(filename);
        if h == 0 {
            return;
        }
        let image = match self.pages.get(&h) {
            Some(page) => page.clone(),
            None => return,
        };
        let destination = base_page_handle(dst_page);
        let before = self.page_revision(destination);
        let destination_has_alpha = self.page_has_alpha_semantics(destination);
        let changed = self
            .pages
            .get_mut(&destination)
            .is_some_and(|destination| blit_decoded_page(
                &image,
                destination,
                dst_x,
                dst_y,
            ));
        if changed {
            self.clear_composite_provenance(destination);
            self.mark_page_dirty_rect(
                destination,
                dst_x,
                dst_y,
                image.width as i32,
                image.height as i32,
            );
            if image.alpha_masked {
                let _ = self
                    .sync_bound_alpha_from_color_rect(
                        destination,
                        dst_x,
                        dst_y,
                        image.width as i32,
                        image.height as i32,
                    );
            } else {
                self.refresh_alpha_links_rect(
                    destination,
                    dst_x,
                    dst_y,
                    image.width as i32,
                    image.height as i32,
                );
            }
        }
        self.queue_page_op_if_changed(
            before,
            destination,
            crate::render_model::PageOp::Copy {
                source: h,
                source_is_presented_scene: false,
                destination,
                source_rect: [0, 0, image.width as i32, image.height as i32],
                destination_rect: [
                    dst_x,
                    dst_y,
                    image.width as i32,
                    image.height as i32,
                ],
                mode: if image.alpha_masked {
                    crate::render_model::PageCopyMode::Alpha
                } else {
                    crate::render_model::PageCopyMode::Replace
                },
                parameter: 0,
                source_has_alpha: image.alpha_masked,
                destination_has_alpha,
                source_alpha_view: false,
                destination_alpha_view: false,
            },
        );
        if destination == self.frontbuffer {
            self.display_page = Some(destination);
            self.display_epoch = self.display_epoch.wrapping_add(1);
            self.render_dirty = true;
        }
        eprintln!(
            "[GFX] pic_unpack_into page={} at=({},{}) → {:?} (loaded handle {}, mode={})",
            dst_page, dst_x, dst_y, name, h, if image.alpha_masked { "alpha-over" } else
            { "copy" }
        );
        self.release_unowned_page(h);
    }
    pub(super) fn page_create_file_impl(&mut self, filename: &[u8]) -> u32 {
        let page = self.load_page_with_antidata(filename, false);
        if page != 0 {
            page
        } else {
            self.page_create_impl(1, 1, native_missing_page_is_indexed(filename))
        }
    }
    pub(super) fn page_create_file_alpha_impl(&mut self, filename: &[u8]) -> u32 {
        let handle = self.load_page_with_antidata(filename, true);
        if handle != 0 && !self.alpha_bindings.contains_key(&handle) {
            let (width, height, indexed) = match self.pages.get(&handle) {
                Some(page) => (
                    page.width as i32,
                    page.height as i32,
                    page.indexed_samples.is_some(),
                ),
                None => (1, 1, false),
            };
            // Indexed (8-bit) pages have no separate alpha plane in the original.
            if indexed {
                return handle;
            }
            let antidata = self.page_create_impl(width, height, true);
            self.alpha_bindings.insert(handle, antidata);
            self.owned_alpha_bindings.insert(handle);
            self.refresh_alpha_links(antidata);
            eprintln!(
                "[GFX] page_create_file_alpha fallback antidata page={} alpha_page={}",
                handle, antidata
            );
        }
        handle
    }
    pub(super) fn pic_get_width_impl(&mut self, filename: &[u8]) -> i32 {
        self.cached_page_template(filename)
            .map(|template| template.page.width as i32)
            .unwrap_or(1)
    }
    pub(super) fn pic_get_height_impl(&mut self, filename: &[u8]) -> i32 {
        self.cached_page_template(filename)
            .map(|template| template.page.height as i32)
            .unwrap_or(1)
    }
    pub(super) fn set_frontbuffer_impl(&mut self, page: u32) -> u32 {
        let old = self.frontbuffer;
        let page = base_page_handle(page);
        if !self.pages.contains_key(&page) {
            eprintln!(
                "[GFX] set_frontbuffer skipped: invalid page={} (old={})", page, old
            );
            return old;
        }
        self.frontbuffer = page;
        if let Some(image) = self.pages.get(&page) {
            if image.width == self.internal_w && image.height == self.internal_h {
                self.display_page = Some(page);
                self.display_epoch = self.display_epoch.wrapping_add(1);
                self.render_dirty = true;
            }
        }
        eprintln!("[GFX] set_frontbuffer page={} (old={})", page, old);
        old
    }
    pub(super) fn page_get_width_impl(&mut self, page: u32) -> i32 {
        self.pages.get(&base_page_handle(page)).map(|img| img.width as i32).unwrap_or(0)
    }
    pub(super) fn page_get_height_impl(&mut self, page: u32) -> i32 {
        self.pages.get(&base_page_handle(page)).map(|img| img.height as i32).unwrap_or(0)
    }
    pub(super) fn page_get_pixel_impl(&mut self, page: u32, x: i32, y: i32) -> i32 {
        let Some(image) = self.page_for_read(page) else {
            return 0;
        };
        if x < 0 || y < 0 || x >= image.width as i32 || y >= image.height as i32 {
            return -1;
        }
        let offset = (y as usize * image.width as usize + x as usize) * 4;
        let pixel = &image.pixels[offset..offset + 4];
        if is_alpha_page(page) {
            let anti = 255u8.wrapping_sub(pixel[3]);
            i32::from(anti) | (i32::from(anti) << 8) | (i32::from(anti) << 16)
        } else {
            i32::from(pixel[0]) | (i32::from(pixel[1]) << 8)
                | (i32::from(pixel[2]) << 16)
        }
    }
    pub(super) fn page_get_alpha_impl(&mut self, page_or_sprite: u32) -> u32 {
        let page = self
            .sprites
            .get(&page_or_sprite)
            .map_or(page_or_sprite, |sprite| sprite.page);
        let base = base_page_handle(page);
        self.alpha_bindings.get(&base).copied().unwrap_or(0)
    }
    pub(super) fn page_release_impl(&mut self, page: u32) {
        if is_alpha_page(page) {
            return;
        }
        let base = base_page_handle(page);
        let sprite_owned = self.sprites.values().any(|sprite| sprite.page == base);
        if sprite_owned {
            return;
        }
        if base != self.frontbuffer && base != self.base_page {
            self.release_unowned_page(base);
        }
    }
    pub(super) fn release_unowned_page(&mut self, base: u32) {
        self.scene_resident_pages.remove(&base);
        let antidata = self.alpha_bindings.remove(&base);
        let owns_antidata = self.owned_alpha_bindings.remove(&base);
        let page_is_queued_source = self
            .pending_page_ops
            .iter()
            .any(|operation| match operation {
                crate::render_model::PageOp::Copy {
                    source,
                    source_is_presented_scene,
                    ..
                }
                | crate::render_model::PageOp::TransformCopy {
                    source,
                    source_is_presented_scene,
                    ..
                } => !source_is_presented_scene && *source == base,
                crate::render_model::PageOp::Swap { source, destination, .. } => {
                    *source == base || *destination == base
                }
                _ => false,
            });
        if page_is_queued_source {
            self.ensure_page_presentation(base);
        }
        if let Some(page) = self.pages.remove(&base) {
            self.forget_dialogue_page(base);
            if page_is_queued_source {
                self.released_page_snapshots.insert(base, page);
            }
        }
        self.page_presentation_names.remove(&base);
        self.dirty_pages.remove(&base);
        self.dirty_regions.remove(&base);
        self.released_pages.push(base);
        let released_antidata = antidata.filter(|_| owns_antidata);
        if let Some(alpha) = released_antidata {
            self.scene_resident_pages.remove(&alpha);
            let alpha_is_queued_source = self
                .pending_page_ops
                .iter()
                .any(|operation| match operation {
                    crate::render_model::PageOp::Copy {
                        source,
                        source_is_presented_scene,
                        ..
                    }
                    | crate::render_model::PageOp::TransformCopy {
                        source,
                        source_is_presented_scene,
                        ..
                    } => !source_is_presented_scene && *source == alpha,
                    crate::render_model::PageOp::Swap { source, destination, .. } => {
                        *source == alpha || *destination == alpha
                    }
                    _ => false,
                });
            if alpha_is_queued_source {
                self.ensure_page_presentation(alpha);
            }
            if let Some(page) = self.pages.remove(&alpha) {
                if alpha_is_queued_source {
                    self.released_page_snapshots.insert(alpha, page);
                }
            }
            self.page_presentation_names.remove(&alpha);
            self.dirty_pages.remove(&alpha);
            self.dirty_regions.remove(&alpha);
            self.released_pages.push(alpha);
        }
        let detached_colors: Vec<u32> = self
            .alpha_bindings
            .iter()
            .filter_map(|(&color, &alpha)| {
                (alpha == base || Some(alpha) == released_antidata).then_some(color)
            })
            .collect();
        for color in detached_colors {
            self.alpha_bindings.remove(&color);
            self.owned_alpha_bindings.remove(&color);
            self.make_page_opaque(color);
        }
        self.render_dirty = true;
    }
    pub(super) fn page_create_impl(&mut self, w: i32, h: i32, indexed: bool) -> u32 {
        let w = w.max(1) as u32;
        let h = h.max(1) as u32;
        let pixel_count = (w as usize) * (h as usize);
        let mut pixels = vec![0u8; pixel_count * 4];
        for alpha in pixels[3..].iter_mut().step_by(4) {
            *alpha = 255;
        }
        let indexed_samples = indexed.then(|| vec![0u8; pixel_count]);
        let handle = self.alloc_handle();
        self.insert_page(handle, w, h, pixels, indexed_samples, false);
        eprintln!("[GFX] page_create {}x{} → handle {}", w, h, handle);
        handle
    }
    pub(super) fn movie_texture_page_create_impl(
        &mut self,
        width: u32,
        height: u32,
        name: &str,
    ) -> u32 {
        let width = width.max(1);
        let height = height.max(1);
        let pixels = vec![0u8; width as usize * height as usize * 4];
        let handle = self.alloc_handle();
        self.insert_page(handle, width, height, pixels, None, false);
        self.page_debug_names.insert(handle, Arc::from(name));
        eprintln!(
            "[VIDEO] texture page={} {}x{} name={}", handle, width, height, name
        );
        handle
    }
    pub(super) fn movie_texture_page_update_impl(
        &mut self,
        page: u32,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        name: &str,
    ) {
        let page = base_page_handle(page);
        let width = width.max(1);
        let height = height.max(1);
        if rgba.len() != width as usize * height as usize * 4 {
            return;
        }
        let needs_replace = self.pages.get(&page).is_none_or(|existing| {
            existing.width != width
                || existing.height != height
                || existing.indexed_samples.is_some()
        });
        if needs_replace {
            self.dirty_regions.remove(&page);
            self.insert_page(page, width, height, rgba, None, false);
            self.page_debug_names.insert(page, Arc::from(name));
        } else if let Some(existing) = self.pages.get_mut(&page) {
            let pixels = Arc::make_mut(&mut existing.pixels);
            pixels.copy_from_slice(&rgba);
            self.mark_page_dirty_rect(page, 0, 0, width as i32, height as i32);
        }
        self.render_dirty = true;
    }
    pub(super) fn page_create_with_antidata_impl(
        &mut self,
        w: i32,
        h: i32,
        indexed: bool,
    ) -> u32 {
        let color_page = self.page_create_impl(w, h, indexed);
        let antidata_page = self.page_create_impl(w, h, true);
        self.alpha_bindings.insert(color_page, antidata_page);
        self.owned_alpha_bindings.insert(color_page);
        self.refresh_alpha_links(antidata_page);
        eprintln!(
            "[GFX] page_create_with_antidata page={} alpha_page={}", color_page,
            antidata_page
        );
        color_page
    }
    pub(super) fn grp_boxfill_impl(
        &mut self,
        page: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
    ) {
        let base = base_page_handle(page);
        let explicit_antidata = self
            .alpha_bindings
            .values()
            .any(|alpha_page| *alpha_page == base);
        let Some(image) = self.pages.get_mut(&base) else {
            eprintln!("[GFX] grp_boxfill skipped: unknown page {}", page);
            return;
        };
        let changed = if is_alpha_page(page) {
            fill_page_alpha_rect(image, x, y, w, h, color as u8)
        } else if explicit_antidata {
            fill_antidata_rect(image, x, y, w, h, color as u8)
        } else {
            fill_page_rect(image, x, y, w, h, color)
        };
        if changed {
            self.mark_page_dirty_rect(base, x, y, w, h);
            self.refresh_alpha_links_rect(base, x, y, w, h);
        }
    }
    pub(super) fn grp_copy_impl(
        &mut self,
        src_page: u32,
        src_x: i32,
        src_y: i32,
        w: i32,
        h: i32,
        dst_page: u32,
        dst_x: i32,
        dst_y: i32,
    ) {
        if base_page_handle(src_page) <= 34 || base_page_handle(dst_page) <= 34 {
            eprintln!(
                "[GFX-DIAG] grp_copy src={} ({},{}) {}x{} -> dst={} ({},{})", src_page,
                src_x, src_y, w, h, dst_page, dst_x, dst_y
            );
        }
        self.note_composite_writeback("grp_copy", src_page, dst_page);
        let src_base = base_page_handle(src_page);
        let dst_base = base_page_handle(dst_page);
        let dst_antidata = self.alpha_bindings.get(&dst_base).copied();
        if src_base == dst_base && !is_alpha_page(src_page) && !is_alpha_page(dst_page)
            && dst_antidata.is_none()
        {
            let changed = self
                .pages
                .get_mut(&dst_base)
                .is_some_and(|page| {
                    copy_page_region_within(page, src_x, src_y, w, h, dst_x, dst_y)
                });
            if changed {
                self.mark_page_dirty_rect(dst_base, dst_x, dst_y, w, h);
                self.refresh_alpha_links_rect(dst_base, dst_x, dst_y, w, h);
            }
            return;
        }
        let Some(src) = self.page_for_read(src_page) else {
            eprintln!("[GFX] grp_copy skipped: unknown source page {}", src_page);
            return;
        };
        let src_antidata = self.alpha_bindings.get(&src_base).copied();
        let Some(dst) = self.pages.get_mut(&dst_base) else {
            eprintln!("[GFX] grp_copy skipped: unknown destination page {}", dst_page);
            return;
        };
        let changed = if is_alpha_page(src_page) || is_alpha_page(dst_page) {
            copy_page_region_with_alpha_view(
                &src,
                dst,
                src_x,
                src_y,
                w,
                h,
                dst_x,
                dst_y,
                is_alpha_page(src_page),
                is_alpha_page(dst_page),
            )
        } else {
            copy_page_color_region(&src, dst, src_x, src_y, w, h, dst_x, dst_y)
        };
        if changed {
            self.mark_page_dirty_rect(dst_base, dst_x, dst_y, w, h);
            if !is_alpha_page(dst_page) {
                if let (Some(src_antidata), Some(dst_antidata)) = (
                    src_antidata,
                    dst_antidata,
                ) {
                    let source = self.pages.get(&src_antidata).cloned();
                    let antidata_changed = source
                        .is_some_and(|source| {
                            self.pages
                                .get_mut(&dst_antidata)
                                .is_some_and(|destination| {
                                    copy_antidata_region(
                                        &source,
                                        destination,
                                        src_x,
                                        src_y,
                                        w,
                                        h,
                                        dst_x,
                                        dst_y,
                                    )
                                })
                        });
                    if antidata_changed {
                        self.mark_page_dirty_rect(dst_antidata, dst_x, dst_y, w, h);
                        self.refresh_alpha_links_rect(dst_antidata, dst_x, dst_y, w, h);
                    }
                }
            }
            self.refresh_alpha_links_rect(dst_base, dst_x, dst_y, w, h);
        }
    }
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn grp_extcopy_impl(
        &mut self,
        src_page: u32,
        src_x: i32,
        src_y: i32,
        w: i32,
        h: i32,
        dst_page: u32,
        dst_x: i32,
        dst_y: i32,
        alpha: i32,
    ) {
        self.grp_extcopy_impl_with_profile(
            src_page,
            src_x,
            src_y,
            w,
            h,
            dst_page,
            dst_x,
            dst_y,
            alpha,
            ExtCopyProfile::DEFAULT,
        );
    }
    pub(super) fn grp_extcopy_impl_with_profile(
        &mut self,
        src_page: u32,
        src_x: i32,
        src_y: i32,
        w: i32,
        h: i32,
        dst_page: u32,
        dst_x: i32,
        dst_y: i32,
        alpha: i32,
        profile: ExtCopyProfile,
    ) {
        eprintln!(
            "[GFX-DIAG] grp_extcopy src=page{} ({},{}) {}x{} -> dst=page{} ({},{}) alpha={}",
            src_page, src_x, src_y, w, h, dst_page, dst_x, dst_y, alpha
        );
        self.note_composite_writeback("grp_extcopy", src_page, dst_page);
        let dst_base = base_page_handle(dst_page);
        let Some(src) = self.page_for_read(src_page) else {
            eprintln!("[GFX] grp_extcopy skipped: unknown source page {src_page}");
            return;
        };
        let src_base = base_page_handle(src_page);
        let src_is_indexed = src.indexed_samples.is_some();
        let src_has_antidata = self.alpha_bindings.contains_key(&src_base)
            || src.alpha_masked;
        let dst_is_indexed = self
            .pages
            .get(&dst_base)
            .is_some_and(|page| page.indexed_samples.is_some());
        if dst_is_indexed && (!profile.indexed_extcopy || !src_is_indexed || src_has_antidata) {
            return;
        }
        let destination_has_alpha = self.alpha_bindings.contains_key(&dst_base)
            || self.pages.get(&dst_base).is_some_and(|page| page.alpha_masked);
        let synthesized_frontbuffer = self.reads_synthesized_frontbuffer(src_page);
        let Some(dst) = self.pages.get_mut(&dst_base) else {
            eprintln!("[GFX] grp_extcopy skipped: unknown destination page {dst_page}");
            return;
        };
        let transparency = alpha.clamp(0, 255) as u8;
        let changed = if dst_is_indexed {
            blend_indexed_page_region(
                &src,
                dst,
                src_x,
                src_y,
                w,
                h,
                dst_x,
                dst_y,
                transparency,
            )
        } else if src_is_indexed {
            blend_indexed_source_page_region(
                &src,
                dst,
                src_x,
                src_y,
                w,
                h,
                dst_x,
                dst_y,
                transparency,
            )
        } else if profile.color_bytes == 4 {
            let opacity = 255_u8.saturating_sub(transparency);
            blend_page_region_over(
                &src,
                dst,
                src_x,
                src_y,
                w,
                h,
                dst_x,
                dst_y,
                opacity,
                src.alpha_masked,
                destination_has_alpha,
            )
        } else if src_base == dst_base
            && !synthesized_frontbuffer
            && !src_has_antidata
            && !destination_has_alpha
        {
            extcopy_rgb_page_region_in_place(
                dst,
                src_x,
                src_y,
                w,
                h,
                dst_x,
                dst_y,
                transparency,
                profile,
            )
        } else {
            extcopy_rgb_page_region(
                &src,
                dst,
                src_x,
                src_y,
                w,
                h,
                dst_x,
                dst_y,
                transparency,
                profile,
                src.alpha_masked,
                destination_has_alpha,
            )
        };
        if changed {
            self.mark_page_dirty_rect(dst_base, dst_x, dst_y, w, h);
            if self.alpha_bindings.contains_key(&dst_base) {
                let _ = self
                    .sync_bound_alpha_from_color_rect(dst_base, dst_x, dst_y, w, h);
            }
        }
    }
    pub(super) fn grp_mulcopy_impl(
        &mut self,
        src_page: u32,
        src_x: i32,
        src_y: i32,
        w: i32,
        h: i32,
        dst_page: u32,
        dst_x: i32,
        dst_y: i32,
    ) {
        self.note_composite_writeback("grp_mulcopy", src_page, dst_page);
        let dst_base = base_page_handle(dst_page);
        let Some(src) = self.page_for_read(src_page) else {
            return;
        };
        if src.indexed_samples.is_none()
            || self
                .pages
                .get(&dst_base)
                .is_none_or(|page| page.indexed_samples.is_none())
        {
            return;
        }
        let Some(dst) = self.pages.get_mut(&dst_base) else {
            return;
        };
        if multiply_alpha_region(
            &src,
            dst,
            src_x,
            src_y,
            w,
            h,
            dst_x,
            dst_y,
            false,
            false,
        ) {
            self.mark_page_dirty_rect(dst_base, dst_x, dst_y, w, h);
            self.refresh_alpha_links_rect(dst_base, dst_x, dst_y, w, h);
        }
    }
    pub(super) fn grp_point_set_impl(&mut self, page: u32, x: i32, y: i32, color: u32) {
        let base = base_page_handle(page);
        let explicit_antidata = self.alpha_bindings.values().any(|value| *value == base);
        let Some(image) = self.pages.get_mut(&base) else {
            return;
        };
        if x < 0 || y < 0 || x >= image.width as i32 || y >= image.height as i32 {
            return;
        }
        let offset = (y as usize * image.width as usize + x as usize) * 4;
        let pixels = Arc::make_mut(&mut image.pixels);
        if is_alpha_page(page) {
            pixels[offset + 3] = 255 - color as u8;
        } else if explicit_antidata || image.indexed_samples.is_some() {
            pixels[offset..offset + 3].fill(color as u8);
            pixels[offset + 3] = 255;
        } else {
            pixels[offset] = color as u8;
            pixels[offset + 1] = (color >> 8) as u8;
            pixels[offset + 2] = (color >> 16) as u8;
            pixels[offset + 3] = 255;
        }
        if !is_alpha_page(page) {
            if let Some(samples) = image.indexed_samples.as_mut() {
                Arc::make_mut(samples)[y as usize * image.width as usize + x as usize] = color
                    as u8;
            }
        }
        self.mark_page_dirty_rect(base, x, y, 1, 1);
        self.refresh_alpha_links_rect(base, x, y, 1, 1);
    }
    pub(super) fn grp_reverse_impl(
        &mut self,
        page: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) {
        let base = base_page_handle(page);
        let Some(image) = self.pages.get_mut(&base) else {
            return;
        };
        if is_alpha_page(page) || image.indexed_samples.is_some() {
            return;
        }
        let Some((x0, y0, x1, y1)) = clipped_rect(image, x, y, w, h) else {
            return;
        };
        let stride = image.width as usize * 4;
        let pixels = Arc::make_mut(&mut image.pixels);
        for row in y0..y1 {
            for pixel in pixels[row * stride + x0 * 4..row * stride + x1 * 4]
                .chunks_exact_mut(4)
            {
                pixel[0] = 255 - pixel[0];
                pixel[1] = 255 - pixel[1];
                pixel[2] = 255 - pixel[2];
            }
        }
        self.mark_page_dirty(base);
    }
    pub(super) fn grp_mulboxfill_impl(
        &mut self,
        page: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
    ) {
        let base = base_page_handle(page);
        let Some(image) = self.pages.get_mut(&base) else {
            return;
        };
        if is_alpha_page(page) || image.indexed_samples.is_some() {
            return;
        }
        let Some((x0, y0, x1, y1)) = clipped_rect(image, x, y, w, h) else {
            return;
        };
        let factors = [color as u8, (color >> 8) as u8, (color >> 16) as u8];
        let stride = image.width as usize * 4;
        let pixels = Arc::make_mut(&mut image.pixels);
        for row in y0..y1 {
            for pixel in pixels[row * stride + x0 * 4..row * stride + x1 * 4]
                .chunks_exact_mut(4)
            {
                for channel in 0..3 {
                    pixel[channel] = ((u16::from(pixel[channel])
                        * (u16::from(factors[channel]) + 1)) >> 8) as u8;
                }
            }
        }
        self.mark_page_dirty(base);
    }
    pub(super) fn grp_alphablend_impl(
        &mut self,
        page: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
    ) {
        let base = base_page_handle(page);
        let Some(image) = self.pages.get_mut(&base) else {
            return;
        };
        if is_alpha_page(page) || image.indexed_samples.is_some() {
            return;
        }
        let Some((x0, y0, x1, y1)) = clipped_rect(image, x, y, w, h) else {
            return;
        };
        let blend = [color as u8, (color >> 8) as u8, (color >> 16) as u8];
        let stride = image.width as usize * 4;
        let pixels = Arc::make_mut(&mut image.pixels);
        for row in y0..y1 {
            for pixel in pixels[row * stride + x0 * 4..row * stride + x1 * 4]
                .chunks_exact_mut(4)
            {
                for channel in 0..3 {
                    let source = u32::from(pixel[channel]);
                    let factor = u32::from(blend[channel]);
                    let value = if source < 128 {
                        2 * factor * source / 255
                    } else {
                        2 * (factor + source - factor * source / 255) + 1
                    };
                    pixel[channel] = value as u8;
                }
            }
        }
        self.mark_page_dirty(base);
    }
    pub(super) fn grp_sepia_impl(
        &mut self,
        page: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        dark_color: u32,
        light_color: u32,
        mix: Option<i32>,
    ) {
        let base = base_page_handle(page);
        let Some(image) = self.pages.get_mut(&base) else {
            return;
        };
        if is_alpha_page(page) {
            return;
        }
        if image.indexed_samples.is_some() {
            eprintln!(
                "[GFX] grp_sepia ignored: page {} is indexed, sepia requires depth 32",
                page
            );
            return;
        }
        let Some((x0, y0, x1, y1)) = clipped_rect(image, x, y, w, h) else {
            return;
        };
        let dark = [
            (dark_color & 0xFF) as i32,
            ((dark_color >> 8) & 0xFF) as i32,
            ((dark_color >> 16) & 0xFF) as i32,
        ];
        let light = [
            (light_color & 0xFF) as i32,
            ((light_color >> 8) & 0xFF) as i32,
            ((light_color >> 16) & 0xFF) as i32,
        ];
        let weights = mix
            .map(|value| (value.wrapping_add(1), 256i32.wrapping_sub(value)));
        let stride = image.width as usize * 4;
        let pixels = Arc::make_mut(&mut image.pixels);
        for row in y0..y1 {
            for pixel in pixels[row * stride + x0 * 4..row * stride + x1 * 4]
                .chunks_exact_mut(4)
            {
                let luma = i32::from(pixel[2])
                    + 2 * (i32::from(pixel[0]) + 2 * i32::from(pixel[1])) + 1;
                for channel in 0..3 {
                    let sepia = (dark[channel] * (2049 - luma) + light[channel] * luma)
                        / 2048;
                    pixel[channel] = if let Some((old_weight, new_weight)) = weights {
                        ((old_weight * i32::from(pixel[channel]) + new_weight * sepia)
                            / 256) as u8
                    } else {
                        sepia as u8
                    };
                }
            }
        }
        self.mark_page_dirty(base);
    }
    pub(super) fn grp_extboxfill_impl(
        &mut self,
        page: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
        alpha: i32,
    ) {
        let base = base_page_handle(page);
        let explicit_antidata = self.alpha_bindings.values().any(|value| *value == base);
        let Some(image) = self.pages.get_mut(&base) else {
            return;
        };
        let Some((x0, y0, x1, y1)) = clipped_rect(image, x, y, w, h) else {
            return;
        };
        let old_weight = alpha.saturating_add(1).clamp(1, 256) as u16;
        let new_weight = 257 - old_weight;
        let channels = [color as u8, (color >> 8) as u8, (color >> 16) as u8];
        let width = image.width as usize;
        let stride = width * 4;
        let mut indexed_samples = image.indexed_samples.as_deref().cloned();
        let pixels = Arc::make_mut(&mut image.pixels);
        for row in y0..y1 {
            for (column, pixel) in pixels[row * stride + x0 * 4..row * stride + x1 * 4]
                .chunks_exact_mut(4)
                .enumerate()
            {
                if is_alpha_page(page) {
                    let old = 255 - pixel[3];
                    let value = (u16::from(color as u8) * new_weight
                        + u16::from(old) * old_weight) >> 8;
                    pixel[3] = 255 - value as u8;
                } else if let Some(samples) = indexed_samples.as_mut() {
                    let pixel_index = row * width + x0 + column;
                    let old = samples[pixel_index];
                    let value = (u16::from(color as u8) * new_weight
                        + u16::from(old) * old_weight) >> 8;
                    samples[pixel_index] = value as u8;
                    pixel[..3].fill(value as u8);
                } else if explicit_antidata {
                    let value = (u16::from(color as u8) * new_weight
                        + u16::from(pixel[0]) * old_weight) >> 8;
                    pixel[..3].fill(value as u8);
                } else {
                    for channel in 0..3 {
                        pixel[channel] = ((u16::from(channels[channel]) * new_weight
                            + u16::from(pixel[channel]) * old_weight) >> 8) as u8;
                    }
                }
            }
        }
        if let Some(samples) = indexed_samples {
            image.indexed_samples = Some(Arc::new(samples));
        }
        self.mark_page_dirty_rect(base, x, y, w, h);
        self.refresh_alpha_links_rect(base, x, y, w, h);
    }
    pub(super) fn grp_revmulcopy_impl(
        &mut self,
        src_page: u32,
        src_x: i32,
        src_y: i32,
        w: i32,
        h: i32,
        dst_page: u32,
        dst_x: i32,
        dst_y: i32,
    ) {
        self.note_composite_writeback("grp_revmulcopy", src_page, dst_page);
        let dst_base = base_page_handle(dst_page);
        let Some(src) = self.page_for_read(src_page) else {
            return;
        };
        let Some(dst_snapshot) = self.pages.get(&dst_base) else {
            return;
        };
        if src.indexed_samples.is_none() || dst_snapshot.indexed_samples.is_none() {
            return;
        }
        let Some((sx, sy, dx, dy, width, height)) = clipped_copy_rects(
            &src,
            dst_snapshot,
            src_x,
            src_y,
            w,
            h,
            dst_x,
            dst_y,
        ) else {
            return;
        };
        let mut dst_samples = dst_snapshot.indexed_samples.as_deref().cloned().unwrap();
        let Some(dst) = self.pages.get_mut(&dst_base) else {
            return;
        };
        let dst_pixels = Arc::make_mut(&mut dst.pixels);
        for row in 0..height {
            for column in 0..width {
                let doff = ((dy + row) * dst.width as usize + dx + column) * 4;
                let source = native_8bit_sample(&src, sx + column, sy + row);
                let sample_offset = (dy + row) * dst.width as usize + dx + column;
                let target = dst_samples[sample_offset];
                let value = 255
                    - (((256 - u16::from(source)) * (255 - u16::from(target))) >> 8)
                        as u8;
                dst_samples[sample_offset] = value;
                dst_pixels[doff..doff + 3].fill(value);
                dst_pixels[doff + 3] = 255;
            }
        }
        dst.indexed_samples = Some(Arc::new(dst_samples));
        self.mark_page_dirty_rect(dst_base, dst_x, dst_y, w, h);
        self.refresh_alpha_links_rect(dst_base, dst_x, dst_y, w, h);
    }
    pub(super) fn grp_swap_impl(
        &mut self,
        src_page: u32,
        src_x: i32,
        src_y: i32,
        w: i32,
        h: i32,
        dst_page: u32,
        dst_x: i32,
        dst_y: i32,
    ) {
        self.note_composite_writeback("grp_swap", src_page, dst_page);
        let src_base = base_page_handle(src_page);
        let dst_base = base_page_handle(dst_page);
        let Some(src_snapshot) = self.page_for_read(src_page) else {
            return;
        };
        let Some(dst_snapshot) = self.page_for_read(dst_page) else {
            return;
        };
        let indexed = src_snapshot.indexed_samples.is_some();
        if indexed != dst_snapshot.indexed_samples.is_some() {
            return;
        }
        let Some((sx, sy, dx, dy, width, height)) = clipped_copy_rects(
            &src_snapshot,
            &dst_snapshot,
            src_x,
            src_y,
            w,
            h,
            dst_x,
            dst_y,
        ) else {
            return;
        };
        let source_values = read_native_plane_region(
            &src_snapshot,
            sx,
            sy,
            width,
            height,
            indexed,
        );
        let target_values = read_native_plane_region(
            &dst_snapshot,
            dx,
            dy,
            width,
            height,
            indexed,
        );
        {
            let src = self.pages.get_mut(&src_base).unwrap();
            write_native_plane_region(
                src,
                sx,
                sy,
                width,
                height,
                indexed,
                &target_values,
            );
        }
        {
            let dst = self.pages.get_mut(&dst_base).unwrap();
            write_native_plane_region(
                dst,
                dx,
                dy,
                width,
                height,
                indexed,
                &source_values,
            );
        }
        self.mark_page_dirty_rect(
            src_base,
            sx as i32,
            sy as i32,
            width as i32,
            height as i32,
        );
        self.mark_page_dirty_rect(
            dst_base,
            dx as i32,
            dy as i32,
            width as i32,
            height as i32,
        );
        self.refresh_alpha_links_rect(
            src_base,
            sx as i32,
            sy as i32,
            width as i32,
            height as i32,
        );
        self.refresh_alpha_links_rect(
            dst_base,
            dx as i32,
            dy as i32,
            width as i32,
            height as i32,
        );
        let alpha_pair = self
            .alpha_bindings
            .get(&src_base)
            .copied()
            .zip(self.alpha_bindings.get(&dst_base).copied());
        if let Some((src_alpha, dst_alpha)) = alpha_pair {
            let Some(src_alpha_snapshot) = self.pages.get(&src_alpha).cloned() else {
                return;
            };
            let Some(dst_alpha_snapshot) = self.pages.get(&dst_alpha).cloned() else {
                return;
            };
            let source_alpha = read_native_plane_region(
                &src_alpha_snapshot,
                sx,
                sy,
                width,
                height,
                true,
            );
            let target_alpha = read_native_plane_region(
                &dst_alpha_snapshot,
                dx,
                dy,
                width,
                height,
                true,
            );
            write_native_plane_region(
                self.pages.get_mut(&src_alpha).unwrap(),
                sx,
                sy,
                width,
                height,
                true,
                &target_alpha,
            );
            write_native_plane_region(
                self.pages.get_mut(&dst_alpha).unwrap(),
                dx,
                dy,
                width,
                height,
                true,
                &source_alpha,
            );
            self.mark_page_dirty_rect(
                src_alpha,
                sx as i32,
                sy as i32,
                width as i32,
                height as i32,
            );
            self.mark_page_dirty_rect(
                dst_alpha,
                dx as i32,
                dy as i32,
                width as i32,
                height as i32,
            );
            self.refresh_alpha_links_rect(
                src_alpha,
                sx as i32,
                sy as i32,
                width as i32,
                height as i32,
            );
            self.refresh_alpha_links_rect(
                dst_alpha,
                dx as i32,
                dy as i32,
                width as i32,
                height as i32,
            );
        }
    }
    pub(super) fn page_set_antidata_impl(&mut self, page: u32, alpha_page: u32) {
        let page = base_page_handle(page);
        let alpha_page = base_page_handle(alpha_page);
        let Some((page_width, page_height)) = self
            .pages
            .get(&page)
            .map(|page| (page.width, page.height)) else {
            eprintln!("[GFX] page_set_antidata skipped: invalid page {}", page);
            return;
        };
        if alpha_page != 0 {
            let Some(alpha) = self.pages.get(&alpha_page) else {
                eprintln!(
                    "[GFX] page_set_antidata skipped: invalid alpha_page {}", alpha_page
                );
                return;
            };
            if alpha.indexed_samples.is_none() {
                eprintln!(
                    "[GFX] page_set_antidata skipped: alpha_page {} is not 8-bit indexed",
                    alpha_page
                );
                return;
            }
            if alpha.width != page_width || alpha.height != page_height {
                eprintln!(
                    "[GFX] page_set_antidata skipped: size mismatch page={} {}x{} alpha_page={} {}x{}",
                    page, page_width, page_height, alpha_page, alpha.width, alpha.height
                );
                return;
            }
        }
        let old_alpha = self.alpha_bindings.remove(&page);
        let old_was_owned = self.owned_alpha_bindings.remove(&page);
        if old_was_owned {
            if let Some(old_alpha) = old_alpha.filter(|old| *old != alpha_page) {
                self.pages.remove(&old_alpha);
                self.dirty_pages.remove(&old_alpha);
                self.released_pages.push(old_alpha);
            }
        }
        if alpha_page == 0 {
            self.make_page_opaque(page);
            eprintln!("[GFX] page_set_antidata page={} detached", page);
            return;
        }
        self.alpha_bindings.insert(page, alpha_page);
        self.refresh_alpha_links(alpha_page);
        eprintln!("[GFX] page_set_antidata page={} alpha_page={}", page, alpha_page);
    }
    pub(super) fn get_render_page_impl(&mut self) -> i32 {
        self.frontbuffer as i32
    }
    pub(super) fn grp_modify_copy_impl(
        &mut self,
        dst_page: u32,
        dst_x: i32,
        dst_y: i32,
        dst_w: i32,
        dst_h: i32,
        src_page: u32,
        src_x: i32,
        src_y: i32,
        src_w: i32,
        src_h: i32,
        angle_degrees: f32,
        scale_x: f32,
        scale_y: f32,
    ) {
        self.note_composite_writeback("grp_modify_copy", src_page, dst_page);
        let source_handle = src_page;
        let dst_page = base_page_handle(dst_page);
        let Some(source) = self.page_for_read(source_handle) else {
            return;
        };
        let source_has_alpha = source.alpha_masked;
        let destination_has_alpha = self.alpha_bindings.contains_key(&dst_page)
            || self.pages.get(&dst_page).is_some_and(|page| page.alpha_masked);
        let destination_indexed = self
            .pages
            .get(&dst_page)
            .is_some_and(|page| page.indexed_samples.is_some());
        let destination_dimensions =
            self.pages.get(&dst_page).map(|page| (page.width, page.height));
        let angle = f64::from(angle_degrees);
        let axis_aligned = angle.rem_euclid(360.0) == 0.0;
        let unit_copy = axis_aligned
            && scale_x == 1.0
            && scale_y == 1.0
            && src_w == dst_w
            && src_h == dst_h
            && source.indexed_samples.is_none()
            && !destination_indexed;
        let double_copy = axis_aligned
            && scale_x == 2.0
            && scale_y == 2.0
            && src_x == 0
            && src_y == 0
            && dst_x == 0
            && dst_y == 0
            && src_w > 0
            && src_h > 0
            && src_w == source.width as i32
            && src_h == source.height as i32
            && i64::from(dst_w) == i64::from(src_w) * 2
            && i64::from(dst_h) == i64::from(src_h) * 2
            && destination_dimensions
                .is_some_and(|(width, height)| {
                    width == dst_w as u32 && height == dst_h as u32
                })
            && source.indexed_samples.is_none()
            && !destination_indexed;
        let Some(destination) = self.pages.get_mut(&dst_page) else {
            return;
        };
        let changed = if unit_copy {
            scale_copy_page_region_channels(
                &source,
                destination,
                src_x,
                src_y,
                src_w,
                src_h,
                dst_x,
                dst_y,
                src_w,
                src_h,
                true,
                false,
            )
        } else if double_copy {
            scale_copy_page_region_channels(
                &source,
                destination,
                0,
                0,
                src_w,
                src_h,
                0,
                0,
                dst_w,
                dst_h,
                true,
                false,
            )
        } else {
            transform_copy_page_region(
                &source,
                destination,
                src_x,
                src_y,
                src_w,
                src_h,
                dst_x,
                dst_y,
                dst_w,
                dst_h,
                angle_degrees,
                scale_x,
                scale_y,
                source_has_alpha,
                destination_has_alpha,
            )
        };
        if !changed {
            return;
        }
        self.mark_page_dirty(dst_page);
        if self.alpha_bindings.contains_key(&dst_page) {
            let _ = self
                .sync_bound_alpha_from_color_rect(dst_page, dst_x, dst_y, dst_w, dst_h);
        }
        self.refresh_alpha_links_rect(dst_page, dst_x, dst_y, dst_w, dst_h);
        if dst_page == base_page_handle(self.frontbuffer) {
            self.display_page = Some(dst_page);
            self.display_epoch = self.display_epoch.wrapping_add(1);
            self.render_dirty = true;
        }
    }
    pub(super) fn grp_make_mosaic_impl(
        &mut self,
        src_page: u32,
        src_x: i32,
        src_y: i32,
        width: i32,
        height: i32,
        dst_page: u32,
        dst_x: i32,
        dst_y: i32,
        block_size: i32,
        mut rng_state: u32,
    ) -> u32 {
        self.note_composite_writeback("grp_make_mosaic", src_page, dst_page);
        let source_handle = src_page;
        let dst_page = base_page_handle(dst_page);
        let Some(source) = self.page_for_read(source_handle) else {
            return rng_state;
        };
        if source.indexed_samples.is_some()
            || self
                .pages
                .get(&dst_page)
                .is_some_and(|page| page.indexed_samples.is_some())
        {
            return rng_state;
        }
        let Some(destination) = self.pages.get_mut(&dst_page) else {
            return rng_state;
        };
        if mosaic_page_region(
            &source,
            destination,
            src_x,
            src_y,
            width,
            height,
            dst_x,
            dst_y,
            block_size,
            &mut rng_state,
        ) {
            self.mark_page_dirty(dst_page);
            if dst_page == base_page_handle(self.frontbuffer) {
                self.display_page = Some(dst_page);
                self.display_epoch = self.display_epoch.wrapping_add(1);
                self.render_dirty = true;
            }
        }
        rng_state
    }
    pub(super) fn grp_modcopy_impl(
        &mut self,
        dst_page: u32,
        dst_x: i32,
        dst_y: i32,
        dst_w: i32,
        dst_h: i32,
        src_page: u32,
        src_x: i32,
        src_y: i32,
        src_w: i32,
        src_h: i32,
    ) {
        self.note_composite_writeback("grp_modcopy", src_page, dst_page);
        let source_handle = src_page;
        let src_page = base_page_handle(src_page);
        let dst_page = base_page_handle(dst_page);
        let Some(source) = self.page_for_read(source_handle) else {
            eprintln!("[GFX] grp_modcopy skipped: unknown source page {src_page}");
            return;
        };
        let source_has_alpha = source.alpha_masked;
        let destination_has_alpha = self.alpha_bindings.contains_key(&dst_page)
            || self.pages.get(&dst_page).is_some_and(|page| page.alpha_masked);
        let Some(destination) = self.pages.get_mut(&dst_page) else {
            eprintln!("[GFX] grp_modcopy skipped: unknown destination page {dst_page}");
            return;
        };
        if !scale_copy_page_region_channels(
            &source,
            destination,
            src_x,
            src_y,
            src_w,
            src_h,
            dst_x,
            dst_y,
            dst_w,
            dst_h,
            source_has_alpha && destination_has_alpha,
            destination_has_alpha,
        ) {
            return;
        }
        self.mark_page_dirty(dst_page);
        if self.alpha_bindings.contains_key(&dst_page) {
            let _ = self
                .sync_bound_alpha_from_color_rect(dst_page, dst_x, dst_y, dst_w, dst_h);
        }
        if dst_page == base_page_handle(self.frontbuffer) {
            self.display_page = Some(dst_page);
            self.display_epoch = self.display_epoch.wrapping_add(1);
            self.render_dirty = true;
        }
        eprintln!(
            "[GFX] grp_modcopy page{}({},{}) {}x{} → page{}({},{}) {}x{}", src_page,
            src_x, src_y, src_w, src_h, dst_page, dst_x, dst_y, dst_w, dst_h
        );
    }
    pub(super) fn make_alfa_table_impl(
        &mut self,
        source_page: u32,
        destination_page: u32,
        table: &[u8; 256],
    ) {
        self.note_composite_writeback("make_alfa_table", source_page, destination_page);
        let destination_base = base_page_handle(destination_page);
        let Some(source) = self.page_for_read(source_page) else {
            return;
        };
        let Some(source_samples) = source.indexed_samples.clone() else {
            return;
        };
        let source_width = source.width as usize;
        let width = self
            .pages
            .get(&destination_base)
            .map(|destination| source.width.min(destination.width) as usize)
            .unwrap_or(0);
        let height = self
            .pages
            .get(&destination_base)
            .map(|destination| source.height.min(destination.height) as usize)
            .unwrap_or(0);
        let Some(destination) = self.pages.get_mut(&destination_base) else {
            return;
        };
        if destination.indexed_samples.is_none() {
            return;
        }
        let mut mapped = destination
            .indexed_samples
            .as_ref()
            .map(|samples| samples.as_ref().clone())
            .unwrap_or_else(|| {
                vec![0; destination.width as usize * destination.height as usize]
            });
        let pixels = Arc::make_mut(&mut destination.pixels);
        for y in 0..height {
            for x in 0..width {
                let value = table[source_samples[y * source_width + x] as usize];
                let destination_index = y * destination.width as usize + x;
                mapped[destination_index] = value;
                let offset = destination_index * 4;
                pixels[offset..offset + 3].fill(value);
                pixels[offset + 3] = 255;
            }
        }
        destination.indexed_samples = Some(Arc::new(mapped));
        self.mark_page_dirty_rect(destination_base, 0, 0, width as i32, height as i32);
        self.refresh_alpha_links_rect(
            destination_base,
            0,
            0,
            width as i32,
            height as i32,
        );
        self.push_frame_mark(
            "make_alfa_table",
            format!("src=page{source_page} dst=page{destination_page} {width}x{height}"),
        );
    }
    pub(super) fn grp_fuchidori_copy_impl(
        &mut self,
        source_page: u32,
        dest_page: u32,
        control_page: u32,
        dx: i32,
        dy: i32,
        table: &[u32; 256],
    ) {
        self.note_composite_writeback("fuchidori", source_page, dest_page);
        let src_base = base_page_handle(source_page);
        let dst_base = base_page_handle(dest_page);
        let control_base = base_page_handle(control_page);
        let Some(control) = self.pages.get(&control_base).cloned() else {
            eprintln!(
                "[GFX] fuchidori skipped: unknown control page {}", control_page
            );
            return;
        };
        let Some(control_samples) = control
            .indexed_samples
            .as_ref()
            .map(|samples| samples.as_ref().clone()) else {
            eprintln!(
                "[GFX] fuchidori rejected: control page {} is not depth 8", control_page
            );
            return;
        };
        let Some((dst_width, dst_height, dst_indexed)) = self
            .pages
            .get(&dst_base)
            .map(|page| (page.width, page.height, page.indexed_samples.is_some()))
        else {
            eprintln!("[GFX] fuchidori skipped: unknown destination page {}", dest_page);
            return;
        };
        if dst_indexed {
            eprintln!(
                "[GFX] fuchidori rejected: destination page {} is not depth 32", dest_page
            );
            return;
        }
        let same_page = src_base == dst_base;
        let source = if same_page {
            None
        } else {
            let Some(source) = self.page_for_read(source_page) else {
                eprintln!("[GFX] fuchidori skipped: unknown source page {}", source_page);
                return;
            };
            if source.indexed_samples.is_some() {
                eprintln!(
                    "[GFX] fuchidori rejected: source page {} is not depth 32", source_page
                );
                return;
            }
            Some(source)
        };
        let (source_width, source_height) = source
            .as_ref()
            .map(|page| (page.width as usize, page.height as usize))
            .unwrap_or((dst_width as usize, dst_height as usize));
        let src_alpha = self.alpha_bindings.get(&src_base).copied();
        let dst_alpha = self.alpha_bindings.get(&dst_base).copied();
        let source_mask = src_alpha.and_then(|handle| {
            self.pages.get(&handle).and_then(|page| {
                page.indexed_samples.as_ref().map(|samples| {
                    (samples.as_ref().clone(), page.width as usize, page.height as usize)
                })
            })
        });
        let destination_mask_ready = dst_alpha
            .and_then(|handle| self.pages.get(&handle))
            .is_some_and(|page| page.indexed_samples.is_some());
        let alpha = source_mask.is_some() && destination_mask_ready;
        let mut dst_mask_page = if alpha {
            dst_alpha.and_then(|handle| self.pages.remove(&handle))
        } else {
            None
        };
        let Some(mut destination) = self.pages.remove(&dst_base) else {
            if let (Some(handle), Some(page)) = (dst_alpha, dst_mask_page.take()) {
                self.pages.insert(handle, page);
            }
            return;
        };
        let rect = {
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
            pixel_ops::fuchidori_region(
                source.as_ref().map(|page| page.pixels.as_slice()),
                source_width,
                source_height,
                destination_pixels,
                dst_width as usize,
                dst_height as usize,
                &control_samples,
                control.width as usize,
                control.height as usize,
                table,
                i64::from(dx),
                i64::from(dy),
                source_mask
                    .as_ref()
                    .map(|(samples, width, height)| (samples.as_slice(), *width, *height)),
                dst_mask_arg.take(),
            )
        };
        self.pages.insert(dst_base, destination);
        if let Some(page) = dst_mask_page {
            if let Some(handle) = dst_alpha {
                self.pages.insert(handle, page);
            }
        }
        let Some(rect) = rect else {
            return;
        };
        self.mark_page_dirty_rect(dst_base, rect[0], rect[1], rect[2], rect[3]);
        if alpha {
            if let Some(handle) = dst_alpha {
                self.mark_page_dirty_rect(handle, rect[0], rect[1], rect[2], rect[3]);
                self.refresh_alpha_links_rect(handle, rect[0], rect[1], rect[2], rect[3]);
            }
        } else if let Some(handle) = dst_alpha {
            self.refresh_alpha_links_rect(handle, rect[0], rect[1], rect[2], rect[3]);
        }
    }
    pub(super) fn grp_alfa_tabled_copy_impl(
        &mut self,
        source_page: u32,
        sx: i32,
        sy: i32,
        w: i32,
        h: i32,
        dest_page: u32,
        dx: i32,
        dy: i32,
        control_page: u32,
        table: &[u8; 256],
    ) {
        self.grp_table_copy_impl(
            "tablecopy",
            source_page,
            sx,
            sy,
            w,
            h,
            dest_page,
            dx,
            dy,
            control_page,
            table,
        );
    }
    pub(super) fn grp_fade_table_copy_impl(
        &mut self,
        source_page: u32,
        sx: i32,
        sy: i32,
        w: i32,
        h: i32,
        dest_page: u32,
        dx: i32,
        dy: i32,
        control_page: u32,
        frame: i32,
        duration: i32,
        hard: i32,
        invert: i32,
    ) {
        let Some(table) = pixel_ops::fade_table(frame, duration, hard, invert) else {
            eprintln!(
                "[GFX] fadetablecopy rejected: frame={} duration={} hard={} invert={}",
                frame, duration, hard, invert
            );
            return;
        };
        self.grp_table_copy_impl(
            "fadetablecopy",
            source_page,
            sx,
            sy,
            w,
            h,
            dest_page,
            dx,
            dy,
            control_page,
            &table,
        );
    }
    #[allow(clippy::too_many_arguments)]
    fn grp_table_copy_impl(
        &mut self,
        op: &'static str,
        source_page: u32,
        sx: i32,
        sy: i32,
        w: i32,
        h: i32,
        dest_page: u32,
        dx: i32,
        dy: i32,
        control_page: u32,
        table: &[u8; 256],
    ) {
        self.note_composite_writeback(op, source_page, dest_page);
        let src_base = base_page_handle(source_page);
        let dst_base = base_page_handle(dest_page);
        let control_base = base_page_handle(control_page);
        let Some(control) = self.pages.get(&control_base).cloned() else {
            eprintln!("[GFX] {} skipped: unknown control page {}", op, control_page);
            return;
        };
        let Some(control_samples) = control
            .indexed_samples
            .as_ref()
            .map(|samples| samples.as_ref().clone()) else {
            eprintln!(
                "[GFX] {} rejected: control page {} is not depth 8", op, control_page
            );
            return;
        };
        let Some((dst_width, dst_height, dst_indexed)) = self
            .pages
            .get(&dst_base)
            .map(|page| (page.width, page.height, page.indexed_samples.is_some()))
        else {
            eprintln!("[GFX] {} skipped: unknown destination page {}", op, dest_page);
            return;
        };
        if dst_indexed {
            eprintln!(
                "[GFX] {} rejected: destination page {} is not depth 32", op, dest_page
            );
            return;
        }
        let same_page = src_base == dst_base;
        let source = if same_page {
            None
        } else {
            let Some(source) = self.page_for_read(source_page) else {
                eprintln!("[GFX] {} skipped: unknown source page {}", op, source_page);
                return;
            };
            if source.indexed_samples.is_some() {
                eprintln!(
                    "[GFX] {} rejected: source page {} is not depth 32", op, source_page
                );
                return;
            }
            Some(source)
        };
        let (source_width, source_height) = source
            .as_ref()
            .map(|page| (page.width as usize, page.height as usize))
            .unwrap_or((dst_width as usize, dst_height as usize));
        if control.width as usize != source_width
            || control.height as usize != source_height
        {
            eprintln!(
                "[GFX] {} rejected: mask size {}x{} != source {}x{}", op, control.width,
                control.height, source_width, source_height
            );
            return;
        }
        if w <= 0 || h <= 0 {
            return;
        }
        let dst_alpha = self.alpha_bindings.get(&dst_base).copied();
        let mut dst_mask_page = dst_alpha.and_then(|handle| self.pages.remove(&handle));
        let Some(mut destination) = self.pages.remove(&dst_base) else {
            if let (Some(handle), Some(page)) = (dst_alpha, dst_mask_page.take()) {
                self.pages.insert(handle, page);
            }
            return;
        };
        let rect = {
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
            if let Some(source) = &source {
                pixel_ops::table_copy_region(
                    &source.pixels,
                    source_width,
                    source_height,
                    destination_pixels,
                    dst_width as usize,
                    dst_height as usize,
                    &control_samples,
                    table,
                    i64::from(sx),
                    i64::from(sy),
                    i64::from(w),
                    i64::from(h),
                    i64::from(dx),
                    i64::from(dy),
                    dst_mask_arg.take(),
                )
            } else {
                pixel_ops::table_copy_region_in_place(
                    destination_pixels,
                    dst_width as usize,
                    dst_height as usize,
                    &control_samples,
                    table,
                    i64::from(sx),
                    i64::from(sy),
                    i64::from(w),
                    i64::from(h),
                    i64::from(dx),
                    i64::from(dy),
                    dst_mask_arg.take(),
                )
            }
        };
        self.pages.insert(dst_base, destination);
        if let Some(page) = dst_mask_page {
            if let Some(handle) = dst_alpha {
                self.pages.insert(handle, page);
            }
        }
        let Some(rect) = rect else {
            return;
        };
        self.mark_page_dirty_rect(dst_base, rect[0], rect[1], rect[2], rect[3]);
        if let Some(handle) = dst_alpha {
            self.mark_page_dirty_rect(handle, rect[0], rect[1], rect[2], rect[3]);
            self.refresh_alpha_links_rect(handle, rect[0], rect[1], rect[2], rect[3]);
        }
    }
}
fn read_native_plane_region(
    page: &Page,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    indexed: bool,
) -> Vec<u8> {
    let channels = if indexed { 1 } else { 3 };
    let mut values = Vec::with_capacity(width * height * channels);
    for row in 0..height {
        for column in 0..width {
            if indexed {
                values.push(native_8bit_sample(page, x + column, y + row));
            } else {
                let offset = ((y + row) * page.width as usize + x + column) * 4;
                values.extend_from_slice(&page.pixels[offset..offset + 3]);
            }
        }
    }
    values
}
fn write_native_plane_region(
    page: &mut Page,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    indexed: bool,
    values: &[u8],
) {
    if indexed {
        let samples = Arc::make_mut(
            page
                .indexed_samples
                .as_mut()
                .expect("native indexed swap requires an 8-bit page"),
        );
        for row in 0..height {
            let source = row * width;
            let destination = (y + row) * page.width as usize + x;
            samples[destination..destination + width]
                .copy_from_slice(&values[source..source + width]);
        }
        return;
    }
    let pixels = Arc::make_mut(&mut page.pixels);
    for (index, value) in values.chunks_exact(3).enumerate() {
        let row = index / width;
        let column = index % width;
        let offset = ((y + row) * page.width as usize + x + column) * 4;
        pixels[offset..offset + 3].copy_from_slice(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vfs::Vfs;

    fn test_host() -> EngineHost {
        let vfs = Vfs::from_memory(Vec::new()).expect("memory vfs");
        EngineHost::new(vfs)
    }
    fn set_pixel(host: &mut EngineHost, handle: u32, x: u32, y: u32, rgba: [u8; 4]) {
        let page = host.pages.get_mut(&handle).expect("page");
        let stride = page.width as usize * 4;
        let offset = y as usize * stride + x as usize * 4;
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
    fn set_indexed_sample(
        host: &mut EngineHost,
        handle: u32,
        x: u32,
        y: u32,
        value: u8,
    ) {
        let page = host.pages.get_mut(&handle).expect("page");
        let stride = page.width as usize;
        let samples = Arc::make_mut(page.indexed_samples.as_mut().expect("indexed"));
        samples[y as usize * stride + x as usize] = value;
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

    #[test]
    fn sepia_applies_only_to_depth_32_pages() {
        let mut host = test_host();
        let page = host.page_create_impl(2, 1, false);
        set_pixel(&mut host, page, 0, 0, [10, 20, 30, 255]);
        set_pixel(&mut host, page, 1, 0, [100, 150, 200, 255]);
        let dark_color = 0x0010_2030u32;
        let light_color = 0x0040_5060u32;
        host.grp_sepia_impl(
            page,
            0,
            0,
            2,
            1,
            dark_color,
            light_color,
            None,
        );
        let dark = [
            (dark_color & 0xFF) as i32,
            ((dark_color >> 8) & 0xFF) as i32,
            ((dark_color >> 16) & 0xFF) as i32,
        ];
        let light = [
            (light_color & 0xFF) as i32,
            ((light_color >> 8) & 0xFF) as i32,
            ((light_color >> 16) & 0xFF) as i32,
        ];
        for (x, original) in [[10i32, 20, 30], [100, 150, 200]].iter().enumerate() {
            let luma = 2 * original[0] + 4 * original[1] + original[2] + 1;
            let light_weight = luma;
            let dark_weight = 2049 - luma;
            let mut expected = [0u8; 3];
            for channel in 0..3 {
                expected[channel] = ((dark[channel] * dark_weight
                    + light[channel] * light_weight)
                    / 2048) as u8;
            }
            assert_eq!(&get_pixel(&host, page, x as u32, 0)[..3], &expected);
        }
        let mixed = host.page_create_impl(1, 1, false);
        set_pixel(&mut host, mixed, 0, 0, [10, 20, 30, 255]);
        host.grp_sepia_impl(mixed, 0, 0, 1, 1, dark_color, light_color, Some(96));
        let luma = 2 * 10 + 4 * 20 + 30 + 1;
        let mut expected = [0u8; 3];
        for channel in 0..3 {
            let sepia = (dark[channel] * (2049 - luma) + light[channel] * luma) / 2048;
            expected[channel] =
                ((97 * [10, 20, 30][channel] + 160 * sepia) / 256) as u8;
        }
        assert_eq!(&get_pixel(&host, mixed, 0, 0)[..3], &expected);
        let indexed = host.page_create_impl(2, 1, true);
        let before_pixels = host.pages.get(&indexed).unwrap().pixels.clone();
        let before_samples =
            host.pages.get(&indexed).unwrap().indexed_samples.clone();
        let before_palette =
            host.pages.get(&indexed).unwrap().indexed_palette.clone();
        host.grp_sepia_impl(indexed, 0, 0, 2, 1, dark_color, light_color, None);
        let after = host.pages.get(&indexed).unwrap();
        assert_eq!(after.pixels, before_pixels);
        assert_eq!(after.indexed_samples, before_samples);
        assert_eq!(after.indexed_palette, before_palette);
    }

    #[test]
    fn modify_uses_nearest_sampling_and_matches_composite_formula() {
        let mut host = test_host();
        let colors = [
            [10u8, 0, 0],
            [20, 0, 0],
            [30, 0, 0],
            [40, 0, 0],
            [50, 0, 0],
            [60, 0, 0],
        ];
        let source = host.page_create_impl(3, 2, false);
        for (index, color) in colors.iter().enumerate() {
            set_pixel(
                &mut host,
                source,
                (index % 3) as u32,
                (index / 3) as u32,
                [color[0], color[1], color[2], 255],
            );
        }
        let destination = host.page_create_impl(5, 4, false);
        fill_pixels(&mut host, destination, [0, 0, 0, 255]);
        let scale_x = 5.0f32 / 3.0;
        let scale_y = 2.0f32;
        host.grp_modify_copy_impl(
            destination,
            0,
            0,
            5,
            4,
            source,
            0,
            0,
            3,
            2,
            0.0,
            scale_x,
            scale_y,
        );
        let xs = f64::from(scale_x);
        let ys = f64::from(scale_y);
        for y in 0..4 {
            for x in 0..5 {
                let rx = f64::from(x) + 0.5 - 2.5;
                let ry = f64::from(y) + 0.5 - 2.0;
                let u = rx / xs + 1.5;
                let v = ry / ys + 1.0;
                let expected = if (0.0..3.0).contains(&u) && (0.0..2.0).contains(&v) {
                    colors[v.floor() as usize * 3 + u.floor() as usize][0]
                } else {
                    0
                };
                assert_eq!(
                    get_pixel(&host, destination, x as u32, y as u32)[0],
                    expected,
                    "pixel ({x},{y})"
                );
            }
        }
        // Nearest also duplicates 2x instead of bilinear interpolation.
        let pair = host.page_create_impl(2, 1, false);
        set_pixel(&mut host, pair, 0, 0, [0, 0, 0, 255]);
        set_pixel(&mut host, pair, 1, 0, [200, 200, 200, 255]);
        let doubled = host.page_create_impl(4, 1, false);
        host.grp_modify_copy_impl(doubled, 0, 0, 4, 1, pair, 0, 0, 2, 1, 0.0, 2.0, 2.0);
        let reds: Vec<u8> = (0..4)
            .map(|x| get_pixel(&host, doubled, x, 0)[0])
            .collect();
        assert_eq!(reds, vec![0, 0, 200, 200]);
        // Odd width differences use the emulator center formula, not (diff+1)/2.
        let wide = host.page_create_impl(4, 1, false);
        for x in 0..4 {
            set_pixel(&mut host, wide, x, 0, [10 + 10 * x as u8, 0, 0, 255]);
        }
        let wider = host.page_create_impl(5, 1, false);
        fill_pixels(&mut host, wider, [7, 7, 7, 255]);
        host.grp_modify_copy_impl(wider, 0, 0, 5, 1, wide, 0, 0, 4, 1, 0.0, 1.0, 1.0);
        let reds: Vec<u8> = (0..5)
            .map(|x| get_pixel(&host, wider, x, 0)[0])
            .collect();
        assert_eq!(reds, vec![10, 20, 30, 40, 7]);
        let five = host.page_create_impl(5, 1, false);
        for x in 0..5 {
            set_pixel(&mut host, five, x, 0, [10 + 10 * x as u8, 0, 0, 255]);
        }
        let narrower = host.page_create_impl(4, 1, false);
        fill_pixels(&mut host, narrower, [7, 7, 7, 255]);
        host.grp_modify_copy_impl(
            narrower,
            0,
            0,
            4,
            1,
            five,
            0,
            0,
            5,
            1,
            0.0,
            1.0,
            1.0,
        );
        let reds: Vec<u8> = (0..4)
            .map(|x| get_pixel(&host, narrower, x, 0)[0])
            .collect();
        assert_eq!(reds, vec![20, 30, 40, 50]);
        // Negative scale mirrors around the destination center.
        let pair = host.page_create_impl(2, 1, false);
        set_pixel(&mut host, pair, 0, 0, [11, 0, 0, 255]);
        set_pixel(&mut host, pair, 1, 0, [22, 0, 0, 255]);
        let mirrored = host.page_create_impl(2, 1, false);
        host.grp_modify_copy_impl(mirrored, 0, 0, 2, 1, pair, 0, 0, 2, 1, 0.0, -1.0, 1.0);
        assert_eq!(get_pixel(&host, mirrored, 0, 0)[0], 22);
        assert_eq!(get_pixel(&host, mirrored, 1, 0)[0], 11);
    }

    #[test]
    fn modify_double_copy_updates_mask_and_color_alpha() {
        let mut host = test_host();
        let source = host.page_create_with_antidata_impl(2, 2, false);
        let source_alpha = *host.alpha_bindings.get(&source).expect("source alpha");
        let colors = [
            [10u8, 20, 30],
            [40, 50, 60],
            [70, 80, 90],
            [100, 110, 120],
        ];
        for (index, color) in colors.iter().enumerate() {
            set_pixel(
                &mut host,
                source,
                (index % 2) as u32,
                (index / 2) as u32,
                [color[0], color[1], color[2], 255],
            );
        }
        let masks = [0u8, 64, 128, 255];
        set_alpha_mask(&mut host, source, source_alpha, &masks);
        let destination = host.page_create_with_antidata_impl(4, 4, false);
        let destination_alpha = *host
            .alpha_bindings
            .get(&destination)
            .expect("destination alpha");
        fill_pixels(&mut host, destination, [0, 0, 0, 255]);
        set_alpha_mask(&mut host, destination, destination_alpha, &[0u8; 16]);
        host.grp_modify_copy_impl(
            destination,
            0,
            0,
            4,
            4,
            source,
            0,
            0,
            2,
            2,
            0.0,
            2.0,
            2.0,
        );
        let alpha_samples = host
            .pages
            .get(&destination_alpha)
            .unwrap()
            .indexed_samples
            .as_deref()
            .unwrap()
            .to_vec();
        for y in 0..4u32 {
            for x in 0..4u32 {
                let source_index = (y as usize / 2) * 2 + x as usize / 2;
                let color = colors[source_index];
                assert_eq!(get_pixel(&host, destination, x, y), [
                    color[0],
                    color[1],
                    color[2],
                    (255 - masks[source_index]) as u8
                ]);
                assert_eq!(
                    alpha_samples[y as usize * 4 + x as usize],
                    masks[source_index]
                );
            }
        }
        // Unmasked source into a masked destination clears the destination mask.
        let plain_source = host.page_create_impl(2, 2, false);
        fill_pixels(&mut host, plain_source, [1, 2, 3, 255]);
        let masked_destination = host.page_create_with_antidata_impl(4, 4, false);
        let masked_alpha = *host
            .alpha_bindings
            .get(&masked_destination)
            .expect("masked alpha");
        fill_pixels(&mut host, masked_destination, [0, 0, 0, 255]);
        set_alpha_mask(&mut host, masked_destination, masked_alpha, &[200u8; 16]);
        host.grp_modify_copy_impl(
            masked_destination,
            0,
            0,
            4,
            4,
            plain_source,
            0,
            0,
            2,
            2,
            0.0,
            2.0,
            2.0,
        );
        let mask_after = host
            .pages
            .get(&masked_alpha)
            .unwrap()
            .indexed_samples
            .as_deref()
            .unwrap();
        assert!(mask_after.iter().all(|value| *value == 0));
        assert!(host
            .pages
            .get(&masked_destination)
            .unwrap()
            .pixels
            .chunks_exact(4)
            .all(|pixel| pixel[3] == 255));
    }

    #[test]
    fn copy_32bit_to_indexed_takes_red_channel_and_expands_palette() {
        let mut host = test_host();
        let source = host.page_create_impl(2, 1, false);
        set_pixel(&mut host, source, 0, 0, [10, 20, 30, 255]);
        set_pixel(&mut host, source, 1, 0, [200, 50, 60, 255]);
        let destination = host.page_create_impl(2, 1, true);
        {
            let page = host.pages.get_mut(&destination).unwrap();
            let palette = Arc::make_mut(page.indexed_palette.as_mut().unwrap());
            palette[10] = [1, 2, 3, 255];
            palette[200] = [7, 8, 9, 255];
        }
        host.grp_copy_impl(source, 0, 0, 2, 1, destination, 0, 0);
        let page = host.pages.get(&destination).unwrap();
        assert_eq!(page.indexed_samples.as_deref().unwrap(), &[10, 200]);
        assert_eq!(&page.pixels[0..3], &[1, 2, 3]);
        assert_eq!(&page.pixels[4..7], &[7, 8, 9]);
        // Indexed source expands through its palette into a 32-bit destination.
        let indexed_source = host.page_create_impl(1, 1, true);
        {
            let page = host.pages.get_mut(&indexed_source).unwrap();
            Arc::make_mut(page.indexed_samples.as_mut().unwrap())[0] = 5;
            Arc::make_mut(page.indexed_palette.as_mut().unwrap())[5] = [12, 34, 56, 255];
        }
        let rgba_destination = host.page_create_impl(1, 1, false);
        set_pixel(&mut host, rgba_destination, 0, 0, [1, 2, 3, 77]);
        host.grp_copy_impl(indexed_source, 0, 0, 1, 1, rgba_destination, 0, 0);
        assert_eq!(get_pixel(&host, rgba_destination, 0, 0), [12, 34, 56, 77]);
    }

    #[test]
    fn extcopy_palette_blend_and_indexed_profile_flag() {
        let mut host = test_host();
        let indexed_source = host.page_create_impl(1, 1, true);
        {
            let page = host.pages.get_mut(&indexed_source).unwrap();
            Arc::make_mut(page.indexed_samples.as_mut().unwrap())[0] = 5;
            Arc::make_mut(page.indexed_palette.as_mut().unwrap())[5] = [200, 100, 50, 255];
        }
        let destination = host.page_create_impl(1, 1, false);
        set_pixel(&mut host, destination, 0, 0, [10, 20, 30, 44]);
        host.grp_extcopy_impl(indexed_source, 0, 0, 1, 1, destination, 0, 0, 128);
        let expected = [
            (((10u32 * 129) >> 8) + ((200u32 * 128) >> 8)) as u8,
            (((20u32 * 129) >> 8) + ((100u32 * 128) >> 8)) as u8,
            (((30u32 * 129) >> 8) + ((50u32 * 128) >> 8)) as u8,
        ];
        assert_eq!(&get_pixel(&host, destination, 0, 0)[..3], &expected);
        assert_eq!(get_pixel(&host, destination, 0, 0)[3], 44);
        let zero = host.page_create_impl(1, 1, false);
        set_pixel(&mut host, zero, 0, 0, [10, 20, 30, 44]);
        host.grp_extcopy_impl(indexed_source, 0, 0, 1, 1, zero, 0, 0, 0);
        assert_eq!(&get_pixel(&host, zero, 0, 0)[..3], &[200, 100, 50]);
        let full = host.page_create_impl(1, 1, false);
        set_pixel(&mut host, full, 0, 0, [10, 20, 30, 44]);
        host.grp_extcopy_impl(indexed_source, 0, 0, 1, 1, full, 0, 0, 255);
        assert_eq!(&get_pixel(&host, full, 0, 0)[..3], &[10, 20, 30]);
        // indexed_extcopy=false disables extcopy into an indexed page.
        let indexed_destination = host.page_create_impl(1, 1, true);
        {
            let page = host.pages.get_mut(&indexed_destination).unwrap();
            Arc::make_mut(page.indexed_samples.as_mut().unwrap())[0] = 20;
        }
        host.grp_extcopy_impl_with_profile(
            indexed_source,
            0,
            0,
            1,
            1,
            indexed_destination,
            0,
            0,
            0,
            ExtCopyProfile::without_indexed_extcopy(),
        );
        assert_eq!(
            host.pages
                .get(&indexed_destination)
                .unwrap()
                .indexed_samples
                .as_deref()
                .unwrap(),
            &[20]
        );
        host.grp_extcopy_impl(indexed_source, 0, 0, 1, 1, indexed_destination, 0, 0, 0);
        assert_eq!(
            host.pages
                .get(&indexed_destination)
                .unwrap()
                .indexed_samples
                .as_deref()
                .unwrap(),
            &[5]
        );
    }

    #[test]
    fn extcopy_rgb24_profile_wiring_skips_254_transparency() {
        let mut host = test_host();
        let source = host.page_create_impl(1, 1, false);
        set_pixel(&mut host, source, 0, 0, [255, 255, 255, 1]);
        host.pages.get_mut(&source).unwrap().alpha_masked = true;
        let destination = host.page_create_impl(1, 1, false);
        set_pixel(&mut host, destination, 0, 0, [0, 0, 0, 255]);
        host.grp_extcopy_impl_with_profile(
            source,
            0,
            0,
            1,
            1,
            destination,
            0,
            0,
            0,
            ExtCopyProfile::rgb24(),
        );
        assert_eq!(get_pixel(&host, destination, 0, 0), [0, 0, 0, 255]);
        let default_destination = host.page_create_impl(1, 1, false);
        set_pixel(&mut host, default_destination, 0, 0, [0, 0, 0, 255]);
        host.grp_extcopy_impl(source, 0, 0, 1, 1, default_destination, 0, 0, 0);
        assert_eq!(
            &get_pixel(&host, default_destination, 0, 0)[..3],
            &[1, 1, 1]
        );
    }

    #[test]
    fn fuchidori_copy_applies_table_modes_and_propagates_antidata() {
        let mut host = test_host();
        let source = host.page_create_with_antidata_impl(4, 1, false);
        let source_alpha = *host.alpha_bindings.get(&source).expect("source alpha");
        let destination = host.page_create_with_antidata_impl(4, 1, false);
        let dest_alpha = *host
            .alpha_bindings
            .get(&destination)
            .expect("destination alpha");
        let source_pixels = [
            [10u8, 20, 30, 200],
            [100, 110, 120, 210],
            [200, 210, 220, 220],
            [250, 10, 5, 230],
        ];
        let destination_pixels = [
            [1u8, 2, 3, 40],
            [5, 6, 7, 40],
            [8, 9, 10, 40],
            [11, 12, 13, 40],
        ];
        for x in 0..4 {
            set_pixel(&mut host, source, x as u32, 0, source_pixels[x]);
            set_pixel(&mut host, destination, x as u32, 0, destination_pixels[x]);
        }
        let source_mask = [40u8, 60, 200, 10];
        let dest_mask = [128u8, 128, 100, 50];
        set_alpha_mask(&mut host, source, source_alpha, &source_mask);
        set_alpha_mask(&mut host, destination, dest_alpha, &dest_mask);
        let control = host.page_create_impl(4, 1, true);
        for x in 0..4 {
            set_indexed_sample(&mut host, control, x, 0, x as u8);
        }
        let mut table = [0u32; 256];
        table[1] = 0x8012_3456;
        table[2] = 0x81AB_CDEF;
        table[3] = 0x100A_0B0C;
        host.grp_fuchidori_copy_impl(
            source,
            destination,
            control,
            0,
            0,
            &table,
        );
        assert_eq!(get_pixel(&host, destination, 0, 0), [10, 20, 30, 215]);
        assert_eq!(get_pixel(&host, destination, 1, 0), [0x12, 0x34, 0x56, 225]);
        assert_eq!(get_pixel(&host, destination, 2, 0), [0xAB, 0xCD, 0xEF, 238]);
        assert_eq!(get_pixel(&host, destination, 3, 0), [255, 21, 17, 245]);
        assert_eq!(get_indexed_sample(&host, dest_alpha, 0, 0), 40);
        assert_eq!(get_indexed_sample(&host, dest_alpha, 1, 0), 30);
        assert_eq!(get_indexed_sample(&host, dest_alpha, 2, 0), 17);
        assert_eq!(get_indexed_sample(&host, dest_alpha, 3, 0), 10);
        for x in 0..4 {
            assert_eq!(
                &get_pixel(&host, source, x as u32, 0)[..3],
                &source_pixels[x][..3]
            );
            assert_eq!(
                get_indexed_sample(&host, source_alpha, x as u32, 0),
                source_mask[x]
            );
        }
    }

    #[test]
    fn fuchidori_copy_clips_and_preserves_destination_alpha_without_masks() {
        let mut host = test_host();
        let source = host.page_create_impl(3, 1, false);
        for (x, red) in [10u8, 40, 70].into_iter().enumerate() {
            set_pixel(&mut host, source, x as u32, 0, [red, red + 1, red + 2, 255]);
        }
        let destination = host.page_create_impl(2, 1, false);
        set_pixel(&mut host, destination, 0, 0, [1, 2, 3, 40]);
        set_pixel(&mut host, destination, 1, 0, [5, 6, 7, 50]);
        let control = host.page_create_impl(3, 1, true);
        for x in 0..3 {
            set_indexed_sample(&mut host, control, x, 0, x as u8);
        }
        let mut table = [0u32; 256];
        table[2] = 0x6001_0203;
        host.grp_fuchidori_copy_impl(source, destination, control, -1, 0, &table);
        assert_eq!(get_pixel(&host, destination, 0, 0), [40, 41, 42, 255]);
        assert_eq!(get_pixel(&host, destination, 1, 0), [4, 4, 4, 50]);
    }

    #[test]
    fn fuchidori_copy_rejects_non_depth_pages() {
        let mut host = test_host();
        let source = host.page_create_impl(2, 1, false);
        let destination = host.page_create_impl(2, 1, false);
        set_pixel(&mut host, source, 0, 0, [10, 20, 30, 40]);
        set_pixel(&mut host, destination, 0, 0, [50, 60, 70, 80]);
        let before_dest = host.pages.get(&destination).unwrap().pixels.clone();
        let before_source = host.pages.get(&source).unwrap().pixels.clone();
        let control_indexed = host.page_create_impl(2, 1, true);
        let control_color = host.page_create_impl(2, 1, false);
        let table = [0u32; 256];
        host.grp_fuchidori_copy_impl(source, destination, control_color, 0, 0, &table);
        assert_eq!(host.pages.get(&destination).unwrap().pixels, before_dest);
        let indexed_destination = host.page_create_impl(2, 1, true);
        let indexed_before = host.pages.get(&indexed_destination).unwrap().pixels.clone();
        host.grp_fuchidori_copy_impl(
            source,
            indexed_destination,
            control_indexed,
            0,
            0,
            &table,
        );
        assert_eq!(
            host.pages.get(&indexed_destination).unwrap().pixels,
            indexed_before
        );
        let indexed_source = host.page_create_impl(2, 1, true);
        host.grp_fuchidori_copy_impl(indexed_source, destination, control_indexed, 0, 0, &table);
        assert_eq!(host.pages.get(&destination).unwrap().pixels, before_dest);
        assert_eq!(host.pages.get(&source).unwrap().pixels, before_source);
        host.grp_fuchidori_copy_impl(source, destination, 9999, 0, 0, &table);
        assert_eq!(host.pages.get(&destination).unwrap().pixels, before_dest);
    }

    #[test]
    fn alfa_tabled_copy_blends_and_updates_destination_mask() {
        let mut host = test_host();
        let source = host.page_create_impl(3, 1, false);
        let source_pixels = [
            [10u8, 20, 30, 40],
            [100, 150, 200, 250],
            [7, 8, 9, 10],
        ];
        for x in 0..3 {
            set_pixel(&mut host, source, x as u32, 0, source_pixels[x]);
        }
        let destination = host.page_create_with_antidata_impl(3, 1, false);
        let dest_alpha = *host
            .alpha_bindings
            .get(&destination)
            .expect("destination alpha");
        for x in 0..3 {
            set_pixel(&mut host, destination, x as u32, 0, [50, 60, 70, 80]);
        }
        set_alpha_mask(&mut host, destination, dest_alpha, &[200, 200, 200]);
        let control = host.page_create_impl(3, 1, true);
        for x in 0..3 {
            set_indexed_sample(&mut host, control, x, 0, x as u8);
        }
        let mut table = [255u8; 256];
        table[0] = 0;
        table[1] = 128;
        host.grp_alfa_tabled_copy_impl(
            source,
            0,
            0,
            3,
            1,
            destination,
            0,
            0,
            control,
            &table,
        );
        assert_eq!(get_pixel(&host, destination, 0, 0), [10, 20, 30, 255]);
        assert_eq!(get_pixel(&host, destination, 1, 0), [75, 105, 135, 155]);
        assert_eq!(get_pixel(&host, destination, 2, 0), [50, 60, 70, 55]);
        assert_eq!(get_indexed_sample(&host, dest_alpha, 0, 0), 0);
        assert_eq!(get_indexed_sample(&host, dest_alpha, 1, 0), 100);
        assert_eq!(get_indexed_sample(&host, dest_alpha, 2, 0), 200);
        for x in 0..3 {
            assert_eq!(
                get_pixel(&host, source, x as u32, 0),
                source_pixels[x]
            );
        }
    }

    #[test]
    fn alfa_tabled_copy_rejects_mask_size_and_depth_mismatches() {
        let mut host = test_host();
        let source = host.page_create_impl(2, 1, false);
        set_pixel(&mut host, source, 0, 0, [10, 20, 30, 40]);
        set_pixel(&mut host, source, 1, 0, [50, 60, 70, 80]);
        let destination = host.page_create_impl(2, 1, false);
        set_pixel(&mut host, destination, 0, 0, [1, 2, 3, 4]);
        set_pixel(&mut host, destination, 1, 0, [5, 6, 7, 8]);
        let before = host.pages.get(&destination).unwrap().pixels.clone();
        let control_mismatch = host.page_create_impl(3, 1, true);
        let control_ok = host.page_create_impl(2, 1, true);
        let control_color = host.page_create_impl(2, 1, false);
        let table = [0u8; 256];
        host.grp_alfa_tabled_copy_impl(
            source,
            0,
            0,
            2,
            1,
            destination,
            0,
            0,
            control_mismatch,
            &table,
        );
        assert_eq!(host.pages.get(&destination).unwrap().pixels, before);
        host.grp_alfa_tabled_copy_impl(
            source,
            0,
            0,
            2,
            1,
            destination,
            0,
            0,
            control_color,
            &table,
        );
        assert_eq!(host.pages.get(&destination).unwrap().pixels, before);
        let indexed_dest = host.page_create_impl(2, 1, true);
        let indexed_before = host.pages.get(&indexed_dest).unwrap().pixels.clone();
        host.grp_alfa_tabled_copy_impl(
            source,
            0,
            0,
            2,
            1,
            indexed_dest,
            0,
            0,
            control_ok,
            &table,
        );
        assert_eq!(host.pages.get(&indexed_dest).unwrap().pixels, indexed_before);
        let indexed_source = host.page_create_impl(2, 1, true);
        host.grp_alfa_tabled_copy_impl(
            indexed_source,
            0,
            0,
            2,
            1,
            destination,
            0,
            0,
            control_ok,
            &table,
        );
        assert_eq!(host.pages.get(&destination).unwrap().pixels, before);
        host.grp_fade_table_copy_impl(
            source,
            0,
            0,
            2,
            1,
            destination,
            0,
            0,
            control_ok,
            0,
            0,
            0,
            0,
        );
        assert_eq!(host.pages.get(&destination).unwrap().pixels, before);
    }

    #[test]
    fn table_copy_clips_offsets_and_keeps_same_page_traversal_live() {
        let mut host = test_host();
        let source = host.page_create_impl(2, 2, false);
        for y in 0..2 {
            for x in 0..2 {
                let value = (10 + x * 20 + y * 5) as u8;
                set_pixel(&mut host, source, x, y, [value, 0, 0, 255]);
            }
        }
        let destination = host.page_create_impl(2, 2, false);
        for y in 0..2 {
            for x in 0..2 {
                set_pixel(&mut host, destination, x, y, [9, 9, 9, 255]);
            }
        }
        let control = host.page_create_impl(2, 2, true);
        let table = [0u8; 256];
        host.grp_alfa_tabled_copy_impl(
            source,
            -1,
            -1,
            2,
            2,
            destination,
            -1,
            -1,
            control,
            &table,
        );
        assert_eq!(get_pixel(&host, destination, 0, 0), [10, 0, 0, 255]);
        assert_eq!(get_pixel(&host, destination, 1, 0), [9, 9, 9, 255]);
        assert_eq!(get_pixel(&host, destination, 0, 1), [9, 9, 9, 255]);
        assert_eq!(get_pixel(&host, destination, 1, 1), [9, 9, 9, 255]);

        let in_place = host.page_create_impl(3, 1, false);
        set_pixel(&mut host, in_place, 0, 0, [11, 0, 0, 255]);
        set_pixel(&mut host, in_place, 1, 0, [22, 0, 0, 255]);
        set_pixel(&mut host, in_place, 2, 0, [33, 0, 0, 255]);
        let control = host.page_create_impl(3, 1, true);
        host.grp_alfa_tabled_copy_impl(
            in_place,
            0,
            0,
            2,
            1,
            in_place,
            1,
            0,
            control,
            &table,
        );
        assert_eq!(get_pixel(&host, in_place, 0, 0)[0], 11);
        assert_eq!(get_pixel(&host, in_place, 1, 0)[0], 11);
        assert_eq!(get_pixel(&host, in_place, 2, 0)[0], 11);
    }

    #[test]
    fn movie_texture_page_updates_and_resizes() {
        let mut host = test_host();
        let page = host.movie_texture_page_create_impl(1, 1, "movie://texture");
        assert_eq!(host.page_get_width_impl(page), 1);
        assert_eq!(host.page_get_height_impl(page), 1);
        host.movie_texture_page_update_impl(
            page,
            2,
            1,
            vec![1, 2, 3, 4, 5, 6, 7, 8],
            "movie://texture",
        );
        assert_eq!(host.page_get_width_impl(page), 2);
        assert_eq!(get_pixel(&host, page, 1, 0), [5, 6, 7, 8]);
        host.movie_texture_page_update_impl(
            page,
            2,
            1,
            vec![9, 8, 7, 6, 5, 4, 3, 2],
            "movie://texture",
        );
        assert_eq!(get_pixel(&host, page, 0, 0), [9, 8, 7, 6]);
        assert_eq!(get_pixel(&host, page, 1, 0), [5, 4, 3, 2]);
        host.release_unowned_page(page);
        assert!(!host.pages.contains_key(&page));
    }

    #[test]
    fn fade_table_copy_uses_generated_fade_table() {
        let mut host = test_host();
        let source = host.page_create_impl(2, 1, false);
        set_pixel(&mut host, source, 0, 0, [255, 0, 0, 255]);
        set_pixel(&mut host, source, 1, 0, [200, 100, 50, 255]);
        let destination = host.page_create_impl(2, 1, false);
        set_pixel(&mut host, destination, 0, 0, [0, 0, 0, 255]);
        set_pixel(&mut host, destination, 1, 0, [0, 0, 0, 255]);
        let control = host.page_create_impl(2, 1, true);
        set_indexed_sample(&mut host, control, 0, 0, 0);
        set_indexed_sample(&mut host, control, 1, 0, 255);
        host.grp_fade_table_copy_impl(
            source,
            0,
            0,
            2,
            1,
            destination,
            0,
            0,
            control,
            4,
            8,
            0,
            0,
        );
        let table = pixel_ops::fade_table(4, 8, 0, 0).expect("fade table");
        assert_eq!(table[0], 0);
        assert_eq!(table[255], 254);
        assert_eq!(get_pixel(&host, destination, 0, 0), [255, 0, 0, 255]);
        let anti = u32::from(table[255]);
        let expected = [
            ((200 * (256 - anti)) >> 8) as u8,
            ((100 * (256 - anti)) >> 8) as u8,
            ((50 * (256 - anti)) >> 8) as u8,
            ((255 * (anti + 1) + 255 * (256 - anti)) >> 8) as u8,
        ];
        assert_eq!(get_pixel(&host, destination, 1, 0), expected);
    }

}