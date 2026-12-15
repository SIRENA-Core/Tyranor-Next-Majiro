use super::{native_8bit_sample, Page, Sprite};
use std::collections::HashMap;
use std::sync::Arc;
/// Per-game extcopy storage profile (`majiro_pixels.cpp:1226-1236`).
/// Defaults reproduce the reference 32-bit RGBA path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ExtCopyProfile {
    pub(super) color_bytes: u8,
    pub(super) indexed_extcopy: bool,
}
impl ExtCopyProfile {
    pub(super) const DEFAULT: Self = Self {
        color_bytes: 4,
        indexed_extcopy: true,
    };
    #[allow(dead_code)]
    pub(super) const fn rgb24() -> Self {
        Self {
            color_bytes: 3,
            indexed_extcopy: true,
        }
    }
    #[allow(dead_code)]
    pub(super) const fn without_indexed_extcopy() -> Self {
        Self {
            color_bytes: 4,
            indexed_extcopy: false,
        }
    }
}
impl Default for ExtCopyProfile {
    fn default() -> Self {
        Self::DEFAULT
    }
}
pub(super) fn replace_red_colorkey(dst: &mut [u8], source: &[u8]) -> usize {
    debug_assert_eq!(dst.len(), source.len());
    let mut replaced = 0;
    for (target, base) in dst.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
        if target[..3] == [0xFF, 0, 0] {
            target[..3].copy_from_slice(&base[..3]);
            replaced += 1;
        }
    }
    replaced
}
pub(super) fn fill_page_rect(
    page: &mut Page,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    color: u32,
) -> bool {
    let x0 = x.max(0).min(page.width as i32);
    let y0 = y.max(0).min(page.height as i32);
    let x1 = x.saturating_add(width).max(0).min(page.width as i32);
    let y1 = y.saturating_add(height).max(0).min(page.height as i32);
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    if let Some(samples) = page.indexed_samples.as_mut() {
        let sample = color as u8;
        let samples = Arc::make_mut(samples);
        for row in y0 as usize..y1 as usize {
            let start = row * page.width as usize + x0 as usize;
            let end = row * page.width as usize + x1 as usize;
            samples[start..end].fill(sample);
        }
    }
    let rgba = if page.indexed_samples.is_some() {
        [color as u8, color as u8, color as u8, 0xFF]
    } else {
        [
            (color & 0xFF) as u8,
            ((color >> 8) & 0xFF) as u8,
            ((color >> 16) & 0xFF) as u8,
            0xFF,
        ]
    };
    let stride = page.width as usize * 4;
    let pixels = Arc::make_mut(&mut page.pixels);
    for row in y0 as usize..y1 as usize {
        let start = row * stride + x0 as usize * 4;
        let end = row * stride + x1 as usize * 4;
        for pixel in pixels[start..end].chunks_exact_mut(4) {
            pixel.copy_from_slice(&rgba);
        }
    }
    true
}
pub(super) fn fill_page_alpha_rect(
    page: &mut Page,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    alpha: u8,
) -> bool {
    let x0 = x.max(0).min(page.width as i32);
    let y0 = y.max(0).min(page.height as i32);
    let x1 = x.saturating_add(width).max(0).min(page.width as i32);
    let y1 = y.saturating_add(height).max(0).min(page.height as i32);
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    let stride = page.width as usize * 4;
    let pixels = Arc::make_mut(&mut page.pixels);
    for row in y0 as usize..y1 as usize {
        let start = row * stride + x0 as usize * 4;
        let end = row * stride + x1 as usize * 4;
        for pixel in pixels[start..end].chunks_exact_mut(4) {
            pixel[3] = 255 - alpha;
        }
    }
    true
}
pub(super) fn fill_antidata_rect(
    page: &mut Page,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    transparency: u8,
) -> bool {
    let x0 = x.max(0).min(page.width as i32);
    let y0 = y.max(0).min(page.height as i32);
    let x1 = x.saturating_add(width).max(0).min(page.width as i32);
    let y1 = y.saturating_add(height).max(0).min(page.height as i32);
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    if let Some(samples) = page.indexed_samples.as_mut() {
        let samples = Arc::make_mut(samples);
        for row in y0 as usize..y1 as usize {
            let start = row * page.width as usize + x0 as usize;
            let end = row * page.width as usize + x1 as usize;
            samples[start..end].fill(transparency);
        }
    }
    let stride = page.width as usize * 4;
    let pixels = Arc::make_mut(&mut page.pixels);
    for row in y0 as usize..y1 as usize {
        let start = row * stride + x0 as usize * 4;
        let end = row * stride + x1 as usize * 4;
        for pixel in pixels[start..end].chunks_exact_mut(4) {
            pixel.copy_from_slice(&[transparency, transparency, transparency, 0xFF]);
        }
    }
    true
}
pub(super) fn clipped_rect(
    page: &Page,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Option<(usize, usize, usize, usize)> {
    let x0 = x.max(0).min(page.width as i32);
    let y0 = y.max(0).min(page.height as i32);
    let x1 = x.saturating_add(width).max(0).min(page.width as i32);
    let y1 = y.saturating_add(height).max(0).min(page.height as i32);
    (x1 > x0 && y1 > y0).then_some((x0 as usize, y0 as usize, x1 as usize, y1 as usize))
}
#[allow(clippy::too_many_arguments)]
pub(super) fn clipped_copy_rects(
    src: &Page,
    dst: &Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
) -> Option<(usize, usize, usize, usize, usize, usize)> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let (mut sx, mut sy, mut dx, mut dy) = (
        src_x as i64,
        src_y as i64,
        dst_x as i64,
        dst_y as i64,
    );
    let (mut w, mut h) = (width as i64, height as i64);
    if sx < 0 {
        let n = -sx;
        sx = 0;
        dx += n;
        w -= n;
    }
    if sy < 0 {
        let n = -sy;
        sy = 0;
        dy += n;
        h -= n;
    }
    if dx < 0 {
        let n = -dx;
        dx = 0;
        sx += n;
        w -= n;
    }
    if dy < 0 {
        let n = -dy;
        dy = 0;
        sy += n;
        h -= n;
    }
    w = w.min(src.width as i64 - sx).min(dst.width as i64 - dx);
    h = h.min(src.height as i64 - sy).min(dst.height as i64 - dy);
    (w > 0 && h > 0)
        .then_some((
            sx as usize,
            sy as usize,
            dx as usize,
            dy as usize,
            w as usize,
            h as usize,
        ))
}
#[allow(clippy::too_many_arguments)]
pub(super) fn copy_page_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
) -> bool {
    if width <= 0 || height <= 0 {
        return false;
    }
    let (mut sx, mut sy, mut dx, mut dy) = (
        src_x as i64,
        src_y as i64,
        dst_x as i64,
        dst_y as i64,
    );
    let (mut w, mut h) = (width as i64, height as i64);
    if sx < 0 {
        let clipped = -sx;
        sx = 0;
        dx += clipped;
        w -= clipped;
    }
    if sy < 0 {
        let clipped = -sy;
        sy = 0;
        dy += clipped;
        h -= clipped;
    }
    if dx < 0 {
        let clipped = -dx;
        dx = 0;
        sx += clipped;
        w -= clipped;
    }
    if dy < 0 {
        let clipped = -dy;
        dy = 0;
        sy += clipped;
        h -= clipped;
    }
    w = w.min(src.width as i64 - sx).min(dst.width as i64 - dx);
    h = h.min(src.height as i64 - sy).min(dst.height as i64 - dy);
    if w <= 0 || h <= 0 {
        return false;
    }
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let row_bytes = w as usize * 4;
    let src_pixels = src.pixels.clone();
    let dst_pixels = Arc::make_mut(&mut dst.pixels);
    for row in 0..h as usize {
        let src_start = (sy as usize + row) * src_stride + sx as usize * 4;
        let dst_start = (dy as usize + row) * dst_stride + dx as usize * 4;
        dst_pixels[dst_start..dst_start + row_bytes]
            .copy_from_slice(&src_pixels[src_start..src_start + row_bytes]);
    }
    if let (Some(src_samples), Some(dst_samples)) = (
        src.indexed_samples.as_ref(),
        dst.indexed_samples.as_mut(),
    ) {
        let src_samples = src_samples.clone();
        let dst_samples = Arc::make_mut(dst_samples);
        for row in 0..h as usize {
            let src_start = (sy as usize + row) * src.width as usize + sx as usize;
            let dst_start = (dy as usize + row) * dst.width as usize + dx as usize;
            dst_samples[dst_start..dst_start + w as usize]
                .copy_from_slice(&src_samples[src_start..src_start + w as usize]);
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn copy_page_color_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
) -> bool {
    let Some((sx, sy, dx, dy, width, height)) = clipped_copy_rects(
        src,
        dst,
        src_x,
        src_y,
        width,
        height,
        dst_x,
        dst_y,
    ) else {
        return false;
    };
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let source_pixels = src.pixels.clone();
    let src_indexed = src.indexed_samples.is_some();
    let dst_indexed = dst.indexed_samples.is_some();
    let destination_pixels = Arc::make_mut(&mut dst.pixels);
    if !src_indexed && dst_indexed {
        // 0x47D970 takes the red channel when copying RGB to an 8-bit page.
        let mut destination_samples = dst
            .indexed_samples
            .as_deref()
            .map(|samples| samples.to_vec())
            .expect("indexed destination");
        let dst_sample_stride = dst.width as usize;
        for row in 0..height {
            for column in 0..width {
                let source = (sy + row) * src_stride + (sx + column) * 4;
                let red = source_pixels[source];
                let destination = (dy + row) * dst_stride + (dx + column) * 4;
                destination_pixels[destination..destination + 3].fill(red);
                destination_samples
                    [(dy + row) * dst_sample_stride + dx + column] = red;
            }
        }
        dst.indexed_samples = Some(Arc::new(destination_samples));
        return true;
    }
    if src_indexed && !dst_indexed {
        // 0x47DB50 expands indexed pixels through their palette.
        let source_palette = src.indexed_palette.as_deref();
        for row in 0..height {
            for column in 0..width {
                let sample = native_8bit_sample(src, sx + column, sy + row);
                let source = (sy + row) * src_stride + (sx + column) * 4;
                let color = source_palette.map_or(
                    [
                        source_pixels[source],
                        source_pixels[source + 1],
                        source_pixels[source + 2],
                    ],
                    |palette| {
                        let entry = palette[sample as usize];
                        [entry[0], entry[1], entry[2]]
                    },
                );
                let destination = (dy + row) * dst_stride + (dx + column) * 4;
                destination_pixels[destination..destination + 3].copy_from_slice(&color);
            }
        }
        return true;
    }
    for row in 0..height {
        for column in 0..width {
            let source = (sy + row) * src_stride + (sx + column) * 4;
            let destination = (dy + row) * dst_stride + (dx + column) * 4;
            destination_pixels[destination..destination + 3]
                .copy_from_slice(&source_pixels[source..source + 3]);
        }
    }
    if let (Some(source_samples), Some(destination_samples)) = (
        src.indexed_samples.as_ref(),
        dst.indexed_samples.as_mut(),
    ) {
        let source_samples = source_samples.clone();
        let destination_samples = Arc::make_mut(destination_samples);
        for row in 0..height {
            let source = (sy + row) * src.width as usize + sx;
            let destination = (dy + row) * dst.width as usize + dx;
            destination_samples[destination..destination + width]
                .copy_from_slice(&source_samples[source..source + width]);
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn copy_page_region_within(
    page: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
) -> bool {
    let Some((sx, sy, dx, dy, width, height)) = clipped_copy_rects(
        page,
        page,
        src_x,
        src_y,
        width,
        height,
        dst_x,
        dst_y,
    ) else {
        return false;
    };
    let stride = page.width as usize * 4;
    let row_bytes = width * 4;
    let pixels = Arc::make_mut(&mut page.pixels);
    if dy > sy {
        for row in (0..height).rev() {
            let source = (sy + row) * stride + sx * 4;
            let destination = (dy + row) * stride + dx * 4;
            pixels.copy_within(source..source + row_bytes, destination);
        }
    } else {
        for row in 0..height {
            let source = (sy + row) * stride + sx * 4;
            let destination = (dy + row) * stride + dx * 4;
            pixels.copy_within(source..source + row_bytes, destination);
        }
    }
    if let Some(samples) = page.indexed_samples.as_mut() {
        let stride = page.width as usize;
        let samples = Arc::make_mut(samples);
        if dy > sy {
            for row in (0..height).rev() {
                let source = (sy + row) * stride + sx;
                let destination = (dy + row) * stride + dx;
                samples.copy_within(source..source + width, destination);
            }
        } else {
            for row in 0..height {
                let source = (sy + row) * stride + sx;
                let destination = (dy + row) * stride + dx;
                samples.copy_within(source..source + width, destination);
            }
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn copy_antidata_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
) -> bool {
    let Some((sx, sy, dx, dy, width, height)) = clipped_copy_rects(
        src,
        dst,
        src_x,
        src_y,
        width,
        height,
        dst_x,
        dst_y,
    ) else {
        return false;
    };
    let dst_stride = dst.width as usize * 4;
    let dst_sample_stride = dst.width as usize;
    let mut copied_samples = dst
        .indexed_samples
        .as_ref()
        .map(|samples| samples.as_ref().clone());
    let dst_pixels = Arc::make_mut(&mut dst.pixels);
    for row in 0..height {
        for column in 0..width {
            let sample = native_8bit_sample(src, sx + column, sy + row);
            if let Some(samples) = copied_samples.as_mut() {
                samples[(dy + row) * dst_sample_stride + dx + column] = sample;
            }
            let target = (dy + row) * dst_stride + (dx + column) * 4;
            dst_pixels[target..target + 3].fill(sample);
            dst_pixels[target + 3] = 0xFF;
        }
    }
    if let Some(samples) = copied_samples {
        dst.indexed_samples = Some(Arc::new(samples));
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn blend_indexed_page_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    transparency: u8,
) -> bool {
    let Some((sx, sy, dx, dy, width, height)) = clipped_copy_rects(
        src,
        dst,
        src_x,
        src_y,
        width,
        height,
        dst_x,
        dst_y,
    ) else {
        return false;
    };
    let Some(dst_samples) = dst.indexed_samples.as_mut() else {
        return false;
    };
    let source_weight = 256 - u16::from(transparency);
    let destination_weight = u16::from(transparency) + 1;
    let destination_stride = dst.width as usize;
    let samples = Arc::make_mut(dst_samples);
    for row in 0..height {
        for column in 0..width {
            let source = native_8bit_sample(src, sx + column, sy + row);
            let destination = &mut samples[(dy + row) * destination_stride + dx
                + column];
            *destination = ((source_weight * u16::from(source)
                + destination_weight * u16::from(*destination)) >> 8) as u8;
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn scale_copy_page_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    src_width: i32,
    src_height: i32,
    dst_x: i32,
    dst_y: i32,
    dst_width: i32,
    dst_height: i32,
) -> bool {
    scale_copy_page_region_channels(
        src,
        dst,
        src_x,
        src_y,
        src_width,
        src_height,
        dst_x,
        dst_y,
        dst_width,
        dst_height,
        true,
        false,
    )
}
#[allow(clippy::too_many_arguments)]
pub(super) fn scale_copy_page_region_channels(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    src_width: i32,
    src_height: i32,
    dst_x: i32,
    dst_y: i32,
    dst_width: i32,
    dst_height: i32,
    copy_alpha: bool,
    preserve_destination_alpha: bool,
) -> bool {
    if src_width <= 0 || src_height <= 0 || dst_width <= 0 || dst_height <= 0 {
        return false;
    }
    if src_width == dst_width && src_height == dst_height && copy_alpha {
        return copy_page_region(
            src,
            dst,
            src_x,
            src_y,
            src_width,
            src_height,
            dst_x,
            dst_y,
        );
    }
    let x0 = dst_x.max(0).min(dst.width as i32);
    let y0 = dst_y.max(0).min(dst.height as i32);
    let x1 = dst_x.saturating_add(dst_width).max(0).min(dst.width as i32);
    let y1 = dst_y.saturating_add(dst_height).max(0).min(dst.height as i32);
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    let source_pixels = &src.pixels;
    let destination_pixels = Arc::make_mut(&mut dst.pixels);
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let mut changed = false;
    let x_samples = native_scale_samples(src_width as usize, dst_width as usize);
    let y_samples = native_scale_samples(src_height as usize, dst_height as usize);
    for y in y0..y1 {
        let sy = i64::from(src_y) + y_samples[(y - dst_y) as usize] as i64;
        if sy < 0 || sy >= i64::from(src.height) {
            continue;
        }
        for x in x0..x1 {
            let sx = i64::from(src_x) + x_samples[(x - dst_x) as usize] as i64;
            if sx < 0 || sx >= i64::from(src.width) {
                continue;
            }
            let source = sy as usize * src_stride + sx as usize * 4;
            let destination = y as usize * dst_stride + x as usize * 4;
            destination_pixels[destination..destination + 3]
                .copy_from_slice(&source_pixels[source..source + 3]);
            if copy_alpha {
                destination_pixels[destination + 3] = source_pixels[source + 3];
            } else if !preserve_destination_alpha {
                destination_pixels[destination + 3] = 255;
            }
            changed = true;
        }
    }
    changed
}
#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub(super) fn hq_scale_copy_page_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    src_width: i32,
    src_height: i32,
    dst_x: i32,
    dst_y: i32,
    dst_width: i32,
    dst_height: i32,
    scale_x: f32,
    scale_y: f32,
) -> bool {
    const ONE: i64 = 0x4000;
    const HALF: i64 = 0x2000;
    if src_width <= 0 || src_height <= 0 || dst_width <= 0 || dst_height <= 0
        || scale_x <= 0.0 || scale_y <= 0.0
        || src.indexed_samples.is_some() != dst.indexed_samples.is_some()
    {
        return false;
    }
    let source_left = i64::from(src_x).max(0);
    let source_top = i64::from(src_y).max(0);
    let source_right = i64::from(src_x)
        .saturating_add(i64::from(src_width))
        .min(i64::from(src.width));
    let source_bottom = i64::from(src_y)
        .saturating_add(i64::from(src_height))
        .min(i64::from(src.height));
    let mut destination_left = i64::from(dst_x).max(0);
    let mut destination_top = i64::from(dst_y).max(0);
    let destination_right = i64::from(dst_x)
        .saturating_add(i64::from(dst_width))
        .min(i64::from(dst.width));
    let destination_bottom = i64::from(dst_y)
        .saturating_add(i64::from(dst_height))
        .min(i64::from(dst.height));
    if source_right <= source_left || source_bottom <= source_top
        || destination_right <= destination_left || destination_bottom <= destination_top
    {
        return false;
    }
    let source_centre_x = i64::from(src_x.wrapping_add(src_width / 2));
    let source_centre_y = i64::from(src_y.wrapping_add(src_height / 2));
    let destination_centre_x = i64::from(dst_x.wrapping_add(dst_width / 2));
    let destination_centre_y = i64::from(dst_y.wrapping_add(dst_height / 2));
    let step_x = (16384.0 / f64::from(scale_x)).trunc() as i64;
    let step_y = (16384.0 / f64::from(scale_y)).trunc() as i64;
    let mut source_fixed_x = source_centre_x * ONE
        - step_x * (destination_centre_x - destination_left) + step_x / 2 - HALF;
    let mut source_fixed_y = source_centre_y * ONE
        - step_y * (destination_centre_y - destination_top) + step_y / 2 - HALF;
    let mut output_width = destination_right - destination_left;
    let mut output_height = destination_bottom - destination_top;
    while output_width > 0 && source_fixed_x < source_left * ONE {
        destination_left += 1;
        output_width -= 1;
        source_fixed_x += step_x;
    }
    let source_x_limit = source_right * ONE - ONE;
    while output_width > 0
        && source_fixed_x + step_x * (output_width - 1) >= source_x_limit
    {
        output_width -= 1;
    }
    while output_height > 0 && source_fixed_y < source_top * ONE {
        destination_top += 1;
        output_height -= 1;
        source_fixed_y += step_y;
    }
    let source_y_limit = source_bottom * ONE - ONE;
    while output_height > 0
        && source_fixed_y + step_y * (output_height - 1) >= source_y_limit
    {
        output_height -= 1;
    }
    if output_width <= 0 || output_height <= 0 {
        return false;
    }
    #[inline]
    fn horizontal(left: u8, right: u8, fixed: i64, unit_step: bool) -> u8 {
        if unit_step {
            return left;
        }
        let fraction = (fixed & 0x3fff) as u32;
        (((0x4000 - fraction) * u32::from(left) + fraction * u32::from(right)) >> 14)
            as u8
    }
    #[inline]
    fn vertical(top: u8, bottom: u8, fixed: i64) -> u8 {
        let weight = ((fixed >> 6) & 0xff) as u32;
        (((256 - weight) * u32::from(top) + (weight + 1) * u32::from(bottom)) >> 8) as u8
    }
    let unit_x = step_x == ONE;
    if src.indexed_samples.is_some() {
        let mut output = Vec::with_capacity((output_width * output_height) as usize);
        let mut fixed_y = source_fixed_y;
        for row in 0..output_height {
            let top_y = (fixed_y / ONE) as usize;
            let bottom_y = top_y + 1;
            let mut fixed_x = source_fixed_x;
            for column in 0..output_width {
                let left_x = (fixed_x / ONE) as usize;
                let right_x = left_x + 1;
                let top = horizontal(
                    native_8bit_sample(src, left_x, top_y),
                    native_8bit_sample(src, right_x, top_y),
                    fixed_x,
                    unit_x,
                );
                let bottom = horizontal(
                    native_8bit_sample(src, left_x, bottom_y),
                    native_8bit_sample(src, right_x, bottom_y),
                    fixed_x,
                    unit_x,
                );
                output
                    .push((
                        (destination_top + row) as usize * dst.width as usize
                            + (destination_left + column) as usize,
                        vertical(top, bottom, fixed_y),
                    ));
                fixed_x += step_x;
            }
            fixed_y += step_y;
        }
        let palette = dst.indexed_palette.clone();
        let samples = Arc::make_mut(
            dst.indexed_samples.as_mut().expect("indexed destination"),
        );
        let pixels = Arc::make_mut(&mut dst.pixels);
        for (index, sample) in output {
            samples[index] = sample;
            let rgba = palette
                .as_deref()
                .map_or(
                    [sample, sample, sample, 0xff],
                    |entries| { entries[sample as usize] },
                );
            pixels[index * 4..index * 4 + 4].copy_from_slice(&rgba);
        }
        return true;
    }
    let source_stride = src.width as usize * 4;
    let destination_stride = dst.width as usize * 4;
    let preserve_alpha = dst.alpha_masked;
    let pixels = Arc::make_mut(&mut dst.pixels);
    let mut fixed_y = source_fixed_y;
    for row in 0..output_height {
        let top_y = (fixed_y / ONE) as usize;
        let bottom_y = top_y + 1;
        let mut fixed_x = source_fixed_x;
        for column in 0..output_width {
            let left_x = (fixed_x / ONE) as usize;
            let right_x = left_x + 1;
            let target = (destination_top + row) as usize * destination_stride
                + (destination_left + column) as usize * 4;
            for channel in 0..3 {
                let top_left = src.pixels[top_y * source_stride + left_x * 4 + channel];
                let top_right = src
                    .pixels[top_y * source_stride + right_x * 4 + channel];
                let bottom_left = src
                    .pixels[bottom_y * source_stride + left_x * 4 + channel];
                let bottom_right = src
                    .pixels[bottom_y * source_stride + right_x * 4 + channel];
                let top = horizontal(top_left, top_right, fixed_x, unit_x);
                let bottom = horizontal(bottom_left, bottom_right, fixed_x, unit_x);
                pixels[target + channel] = vertical(top, bottom, fixed_y);
            }
            if !preserve_alpha {
                pixels[target + 3] = 0xff;
            }
            fixed_x += step_x;
        }
        fixed_y += step_y;
    }
    true
}
struct NearestSampler {
    source_x: i64,
    source_y: i64,
    source_width: f64,
    source_height: f64,
    scale_x: f64,
    scale_y: f64,
    center_x: f64,
    center_y: f64,
    origin_x: f64,
    origin_y: f64,
    sin: f64,
    cos: f64,
}
impl NearestSampler {
    #[inline]
    fn sample(
        &self,
        x: i32,
        y: i32,
        page_width: u32,
        page_height: u32,
    ) -> Option<(usize, usize)> {
        let rx = f64::from(x) + 0.5 - self.center_x;
        let ry = f64::from(y) + 0.5 - self.center_y;
        let u = (self.cos * rx + self.sin * ry) / self.scale_x + self.origin_x;
        let v = (-self.sin * rx + self.cos * ry) / self.scale_y + self.origin_y;
        if u < 0.0 || v < 0.0 || u >= self.source_width
            || v >= self.source_height
        {
            return None;
        }
        let px = self.source_x + u.floor() as i64;
        let py = self.source_y + v.floor() as i64;
        if px < 0 || py < 0 || px >= i64::from(page_width)
            || py >= i64::from(page_height)
        {
            return None;
        }
        Some((px as usize, py as usize))
    }
}
#[allow(clippy::too_many_arguments)]
pub(super) fn transform_copy_page_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    src_width: i32,
    src_height: i32,
    dst_x: i32,
    dst_y: i32,
    dst_width: i32,
    dst_height: i32,
    angle_degrees: f32,
    scale_x: f32,
    scale_y: f32,
    source_has_alpha: bool,
    destination_has_alpha: bool,
) -> bool {
    if src_width <= 0 || src_height <= 0 || dst_width <= 0 || dst_height <= 0
        || !angle_degrees.is_finite() || !scale_x.is_finite() || !scale_y.is_finite()
        || scale_x == 0.0 || scale_y == 0.0
    {
        return false;
    }
    let destination_left = dst_x.max(0);
    let destination_top = dst_y.max(0);
    let destination_right = dst_x
        .saturating_add(dst_width)
        .min(dst.width as i32)
        .max(destination_left);
    let destination_bottom = dst_y
        .saturating_add(dst_height)
        .min(dst.height as i32)
        .max(destination_top);
    if destination_right <= destination_left
        || destination_bottom <= destination_top
    {
        return false;
    }
    let angle = f64::from(angle_degrees);
    let (sin, cos) = if angle.rem_euclid(360.0) == 0.0 {
        (0.0, 1.0)
    } else {
        let radians = angle * std::f64::consts::PI / 180.0;
        (radians.sin(), radians.cos())
    };
    let sampler = NearestSampler {
        source_x: i64::from(src_x),
        source_y: i64::from(src_y),
        source_width: f64::from(src_width),
        source_height: f64::from(src_height),
        scale_x: f64::from(scale_x),
        scale_y: f64::from(scale_y),
        center_x: f64::from(dst_x) + f64::from(dst_width) / 2.0,
        center_y: f64::from(dst_y) + f64::from(dst_height) / 2.0,
        origin_x: f64::from(src_width) / 2.0,
        origin_y: f64::from(src_height) / 2.0,
        sin,
        cos,
    };
    let src_indexed = src.indexed_samples.as_deref();
    let dst_indexed = dst.indexed_samples.is_some();
    if src_indexed.is_some() && dst_indexed {
        let palette = dst.indexed_palette.clone();
        let mut samples = dst
            .indexed_samples
            .as_deref()
            .map(|values| values.to_vec())
            .expect("indexed destination");
        let pixels = Arc::make_mut(&mut dst.pixels);
        let dst_stride = dst.width as usize;
        let mut changed = false;
        for y in destination_top..destination_bottom {
            for x in destination_left..destination_right {
                let Some((sx, sy)) = sampler.sample(x, y, src.width, src.height) else {
                    continue;
                };
                let sample =
                    native_8bit_sample(src, sx, sy);
                let target = y as usize * dst_stride + x as usize;
                samples[target] = sample;
                let rgba = palette.as_deref().map_or(
                    [sample, sample, sample, 0xff],
                    |entries| entries[sample as usize],
                );
                pixels[target * 4..target * 4 + 4].copy_from_slice(&rgba);
                changed = true;
            }
        }
        dst.indexed_samples = Some(Arc::new(samples));
        return changed;
    }
    let source_palette = src.indexed_palette.as_deref();
    let source_samples = src.indexed_samples.as_deref();
    let source_pixels = &src.pixels;
    let src_stride = src.width as usize * 4;
    let destination_palette = dst.indexed_palette.clone();
    let mut destination_samples = dst
        .indexed_samples
        .as_deref()
        .map(|values| values.to_vec());
    let destination_pixels = Arc::make_mut(&mut dst.pixels);
    let mut changed = false;
    for y in destination_top..destination_bottom {
        for x in destination_left..destination_right {
            let Some((sx, sy)) = sampler.sample(x, y, src.width, src.height) else {
                continue;
            };
            let source = sy * src_stride + sx * 4;
            let color = if let Some(samples) = source_samples {
                let sample = samples[sy * src.width as usize + sx];
                source_palette.map_or([sample, sample, sample], |palette| {
                    let entry = palette[sample as usize];
                    [entry[0], entry[1], entry[2]]
                })
            } else {
                [
                    source_pixels[source],
                    source_pixels[source + 1],
                    source_pixels[source + 2],
                ]
            };
            let source_alpha = source_pixels[source + 3];
            let target_index = y as usize * dst.width as usize + x as usize;
            let target = target_index * 4;
            if let Some(samples) = destination_samples.as_mut() {
                let sample = color[0];
                samples[target_index] = sample;
                let rgba = destination_palette
                    .as_deref()
                    .map_or([sample, sample, sample, 0xff], |palette| {
                        palette[sample as usize]
                    });
                destination_pixels[target..target + 4].copy_from_slice(&rgba);
            } else {
                destination_pixels[target..target + 3].copy_from_slice(&color);
                destination_pixels[target + 3] =
                    if source_has_alpha || !destination_has_alpha {
                        source_alpha
                    } else {
                        255
                    };
            }
            changed = true;
        }
    }
    if let Some(samples) = destination_samples {
        dst.indexed_samples = Some(Arc::new(samples));
    }
    changed
}
#[inline]
fn msvc_rand(state: &mut u32) -> i32 {
    *state = state.wrapping_mul(214_013).wrapping_add(2_531_011);
    ((*state >> 16) & 0x7fff) as i32
}
#[allow(clippy::too_many_arguments)]
pub(super) fn mosaic_page_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    block_size: i32,
    rng_state: &mut u32,
) -> bool {
    if block_size <= 0 || src.indexed_samples.is_some() || dst.indexed_samples.is_some()
    {
        return false;
    }
    let Some((sx, sy, dx, dy, width, height)) = clipped_copy_rects(
        src,
        dst,
        src_x,
        src_y,
        width.max(1),
        height.max(1),
        dst_x,
        dst_y,
    ) else {
        return false;
    };
    let (sx, sy, dx, dy, width, height) = (
        sx as i32,
        sy as i32,
        dx as i32,
        dy as i32,
        width as i32,
        height as i32,
    );
    let source_pixels = &src.pixels;
    let preserve_materialized_alpha = dst.alpha_masked;
    let destination_pixels = Arc::make_mut(&mut dst.pixels);
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let mut block_x = dx + (width % block_size) / 2 - block_size;
    let mut changed = false;
    while block_x < dx + width {
        let mut block_y = dy + (height % block_size) / 2 - block_size;
        while block_y < dy + height {
            let clipped_x = block_x.max(dx);
            let clipped_y = block_y.max(dy);
            let clipped_w = block_x
                .wrapping_add(block_size)
                .min(dx + width)
                .wrapping_sub(clipped_x);
            let clipped_h = block_y
                .wrapping_add(block_size)
                .min(dy + height)
                .wrapping_sub(clipped_y);
            if clipped_w > 0 && clipped_h > 0 {
                let sample_base_x = sx + clipped_x - dx;
                let sample_base_y = sy + clipped_y - dy;
                let mut sums = [0_u32; 3];
                for _ in 0..3 {
                    let sample_y = sample_base_y + msvc_rand(rng_state) % clipped_h;
                    let sample_x = sample_base_x + msvc_rand(rng_state) % clipped_w;
                    let index = sample_y as usize * src_stride + sample_x as usize * 4;
                    sums[0] += u32::from(source_pixels[index]);
                    sums[1] += u32::from(source_pixels[index + 1]);
                    sums[2] += u32::from(source_pixels[index + 2]);
                }
                let colour = [
                    (sums[0] / 3) as u8,
                    (sums[1] / 3) as u8,
                    (sums[2] / 3) as u8,
                ];
                for y in clipped_y..clipped_y + clipped_h {
                    let start = y as usize * dst_stride + clipped_x as usize * 4;
                    let end = start + clipped_w as usize * 4;
                    if preserve_materialized_alpha {
                        for pixel in destination_pixels[start..end].chunks_exact_mut(4) {
                            pixel[..3].copy_from_slice(&colour);
                        }
                    } else {
                        let rgba = [colour[0], colour[1], colour[2], 0xFF];
                        for pixel in destination_pixels[start..end].chunks_exact_mut(4) {
                            pixel.copy_from_slice(&rgba);
                        }
                    }
                }
                changed = true;
            }
            block_y = block_y.wrapping_add(block_size);
        }
        block_x = block_x.wrapping_add(block_size);
    }
    changed
}
fn native_scale_samples(source: usize, destination: usize) -> Vec<usize> {
    debug_assert!(source > 0 && destination > 0);
    if source == destination {
        return (0..source).collect();
    }
    let mut samples = Vec::with_capacity(destination);
    if destination < source {
        let mut source_index = -1_i64;
        let mut error = (source / 2) as i64;
        for _ in 0..destination {
            loop {
                source_index += 1;
                error -= destination as i64;
                if error < 0 {
                    break;
                }
            }
            samples.push(source_index as usize);
            error += source as i64;
        }
    } else {
        let mut source_index = 0_usize;
        let mut error = destination as i64 - 1;
        samples.push(source_index);
        for _ in 1..destination {
            error -= source as i64;
            if error < 0 {
                error += destination as i64;
                source_index += 1;
            }
            samples.push(source_index.min(source - 1));
        }
    }
    samples
}

pub(super) fn blit_decoded_page(
    src: &Page,
    dst: &mut Page,
    dst_x: i32,
    dst_y: i32,
) -> bool {
    let changed = if src.alpha_masked {
        blend_page_region_over(
            src,
            dst,
            0,
            0,
            src.width as i32,
            src.height as i32,
            dst_x,
            dst_y,
            255,
            true,
            dst.alpha_masked,
        )
    } else {
        copy_page_region(
            src,
            dst,
            0,
            0,
            src.width as i32,
            src.height as i32,
            dst_x,
            dst_y,
        )
    };
    if !changed {
        return false;
    }
    if !src.alpha_masked && dst.indexed_samples.is_some() {
        if let (Some(source_samples), Some((sx, sy, dx, dy, width, height))) = (
            src.indexed_samples.as_deref(),
            clipped_copy_rects(
                src,
                dst,
                0,
                0,
                src.width as i32,
                src.height as i32,
                dst_x,
                dst_y,
            ),
        ) {
            let mut destination_samples = dst
                .indexed_samples
                .as_deref()
                .cloned()
                .unwrap();
            for row in 0..height {
                let source_start = (sy + row) * src.width as usize + sx;
                let destination_start = (dy + row) * dst.width as usize + dx;
                destination_samples[destination_start..destination_start + width]
                    .copy_from_slice(
                        &source_samples[source_start..source_start + width],
                    );
            }
            dst.indexed_samples = Some(Arc::new(destination_samples));
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn blend_page_region_over(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    opacity: u8,
    use_source_alpha: bool,
    destination_has_alpha: bool,
) -> bool {
    if width <= 0 || height <= 0 {
        return false;
    }
    let (mut sx, mut sy, mut dx, mut dy) = (
        src_x as i64,
        src_y as i64,
        dst_x as i64,
        dst_y as i64,
    );
    let (mut w, mut h) = (width as i64, height as i64);
    if sx < 0 {
        let clipped = -sx;
        sx = 0;
        dx += clipped;
        w -= clipped;
    }
    if sy < 0 {
        let clipped = -sy;
        sy = 0;
        dy += clipped;
        h -= clipped;
    }
    if dx < 0 {
        let clipped = -dx;
        dx = 0;
        sx += clipped;
        w -= clipped;
    }
    if dy < 0 {
        let clipped = -dy;
        dy = 0;
        sy += clipped;
        h -= clipped;
    }
    w = w.min(src.width as i64 - sx).min(dst.width as i64 - dx);
    h = h.min(src.height as i64 - sy).min(dst.height as i64 - dy);
    if w <= 0 || h <= 0 {
        return false;
    }
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let dst_pixels = Arc::make_mut(&mut dst.pixels);
    let global_anti = 255_u16 - u16::from(opacity);
    let mut changed = false;
    for row in 0..h as usize {
        for column in 0..w as usize {
            let source = (sy as usize + row) * src_stride + (sx as usize + column) * 4;
            let target = (dy as usize + row) * dst_stride + (dx as usize + column) * 4;
            let source_anti = 255_u16 - u16::from(src.pixels[source + 3]);
            let transparency = if use_source_alpha {
                global_anti + source_anti
            } else {
                global_anti
            };
            if transparency >= 255
                || (use_source_alpha && global_anti != 0 && transparency >= 254)
            {
                continue;
            }
            if transparency == 0 {
                dst_pixels[target..target + 3]
                    .copy_from_slice(&src.pixels[source..source + 3]);
            } else {
                let destination_weight = transparency + 1;
                let source_weight = 256 - transparency;
                for channel in 0..3 {
                    dst_pixels[target + channel] = ((destination_weight
                        * u16::from(dst_pixels[target + channel])
                        + source_weight * u16::from(src.pixels[source + channel]))
                        >> 8) as u8;
                }
            }
            if destination_has_alpha {
                let destination_anti = 255_u16 - u16::from(dst_pixels[target + 3]);
                let output_anti = if use_source_alpha {
                    (destination_anti * (source_anti + 1)) >> 8
                } else if global_anti == 0 {
                    0
                } else {
                    (destination_anti * global_anti) >> 8
                };
                dst_pixels[target + 3] = (255 - output_anti) as u8;
            } else {
                dst_pixels[target + 3] = 255;
            }
            changed = true;
        }
    }
    changed
}
#[allow(clippy::too_many_arguments)]
pub(super) fn blend_indexed_source_page_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    transparency: u8,
) -> bool {
    let Some((sx, sy, dx, dy, width, height)) = clipped_copy_rects(
        src,
        dst,
        src_x,
        src_y,
        width,
        height,
        dst_x,
        dst_y,
    ) else {
        return false;
    };
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let source_palette = src.indexed_palette.as_deref();
    let dst_pixels = Arc::make_mut(&mut dst.pixels);
    let destination_weight = u32::from(transparency) + 1;
    let source_weight = 256 - u32::from(transparency);
    for row in 0..height {
        for column in 0..width {
            let sample = native_8bit_sample(src, sx + column, sy + row);
            let source = (sy + row) * src_stride + (sx + column) * 4;
            let color = source_palette.map_or(
                [src.pixels[source], src.pixels[source + 1], src.pixels[source + 2]],
                |palette| {
                    let entry = palette[sample as usize];
                    [entry[0], entry[1], entry[2]]
                },
            );
            let target = (dy + row) * dst_stride + (dx + column) * 4;
            for channel in 0..3 {
                // Palette extcopy uses two separately truncated lookup tables.
                dst_pixels[target + channel] = (((u32::from(dst_pixels[target + channel])
                    * destination_weight)
                    >> 8)
                    + ((u32::from(color[channel]) * source_weight) >> 8))
                    as u8;
            }
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn extcopy_rgb_page_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    anti: u8,
    profile: ExtCopyProfile,
    source_has_alpha: bool,
    destination_has_alpha: bool,
) -> bool {
    if profile.color_bytes != 3 && profile.color_bytes != 4 {
        return false;
    }
    let Some((sx, sy, dx, dy, width, height)) = clipped_copy_rects(
        src,
        dst,
        src_x,
        src_y,
        width,
        height,
        dst_x,
        dst_y,
    ) else {
        return false;
    };
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let source_pixels = &src.pixels;
    let dst_pixels = Arc::make_mut(&mut dst.pixels);
    let color_bytes = profile.color_bytes as usize;
    let anti_u32 = u32::from(anti);
    if source_has_alpha {
        for row in 0..height {
            for column in 0..width {
                let source =
                    (sy + row) * src_stride + (sx + column) * 4;
                let target =
                    (dy + row) * dst_stride + (dx + column) * 4;
                let source_alpha = source_pixels[source + 3];
                let source_anti = 255 - u16::from(source_alpha);
                let transparency =
                    u16::from(source_anti) + u16::from(anti);
                let skipped = transparency >= 255
                    || ((profile.color_bytes == 3 || anti > 0)
                        && transparency >= 254);
                if !skipped {
                    let direct = transparency <= if profile.color_bytes == 3 {
                        1
                    } else {
                        0
                    };
                    let destination_weight = u32::from(transparency) + 1;
                    let source_weight = 256 - u32::from(transparency);
                    let channels = if destination_has_alpha {
                        color_bytes.min(3)
                    } else {
                        color_bytes
                    };
                    for channel in 0..channels {
                        dst_pixels[target + channel] = if direct {
                            source_pixels[source + channel]
                        } else {
                            (((u32::from(dst_pixels[target + channel])
                                * destination_weight)
                                + (u32::from(source_pixels[source + channel])
                                    * source_weight))
                                >> 8) as u8
                        };
                    }
                }
                if destination_has_alpha {
                    let old_alpha = dst_pixels[target + 3];
                    let old_mask = 255 - u32::from(old_alpha);
                    let new_mask =
                        (old_mask * (u32::from(source_anti) + 1)) >> 8;
                    dst_pixels[target + 3] = (255 - new_mask) as u8;
                }
            }
        }
        return true;
    }
    let destination_weight = anti_u32 + 1;
    let source_weight = 256 - anti_u32;
    for row in 0..height {
        for column in 0..width {
            let source = (sy + row) * src_stride + (sx + column) * 4;
            let target = (dy + row) * dst_stride + (dx + column) * 4;
            if destination_has_alpha {
                let old_alpha = dst_pixels[target + 3];
                let destination_anti = 255 - u32::from(old_alpha);
                let output_anti = if anti == 0 {
                    0
                } else {
                    (destination_anti * anti_u32) >> 8
                };
                dst_pixels[target + 3] = (255 - output_anti) as u8;
                for channel in 0..3 {
                    dst_pixels[target + channel] =
                        (((u32::from(dst_pixels[target + channel])
                            * destination_weight)
                            + (u32::from(source_pixels[source + channel])
                                * source_weight))
                            >> 8) as u8;
                }
            } else {
                for channel in 0..color_bytes.min(3) {
                    dst_pixels[target + channel] =
                        (((u32::from(dst_pixels[target + channel])
                            * destination_weight)
                            + (u32::from(source_pixels[source + channel])
                                * source_weight))
                            >> 8) as u8;
                }
            }
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn extcopy_rgb_page_region_in_place(
    page: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    anti: u8,
    profile: ExtCopyProfile,
) -> bool {
    if profile.color_bytes != 3 && profile.color_bytes != 4 {
        return false;
    }
    let source_row_before_destination = src_y > dst_y;
    let Some((sx, sy, dx, dy, width, height)) = clipped_copy_rects(
        page,
        page,
        src_x,
        src_y,
        width,
        height,
        dst_x,
        dst_y,
    ) else {
        return false;
    };
    let bytes = i64::from(profile.color_bytes);
    let span = width as i64;
    let rows = height as i64;
    let length = span * bytes;
    let prefix = length % 4;
    let page_stride = page.width as usize;
    let destination_weight = u32::from(anti) + 1;
    let source_weight = 256 - u32::from(anti);
    let pixels = Arc::make_mut(&mut page.pixels);
    let at = |start: usize, offset: i64| -> usize {
        let pixel = (offset / bytes) as usize;
        let remainder = offset % bytes;
        let channel = if remainder == 3 {
            3
        } else {
            (2 - remainder) as usize
        };
        start + pixel * 4 + channel
    };
    for row in 0..rows {
        let clipped_row = if source_row_before_destination {
            row
        } else {
            rows - 1 - row
        };
        let from = ((sy as usize + clipped_row as usize) * page_stride
            + sx as usize)
            * 4;
        let to = ((dy as usize + clipped_row as usize) * page_stride
            + dx as usize)
            * 4;
        let mut block = |offset: i64, count: i64| {
            let mut values = [0_u8; 4];
            for index in 0..count {
                let source = at(from, offset + index);
                let target = at(to, offset + index);
                values[index as usize] = (((u32::from(pixels[target])
                    * destination_weight)
                    + (u32::from(pixels[source]) * source_weight))
                    >> 8) as u8;
            }
            for index in 0..count {
                let target = at(to, offset + index);
                pixels[target] = values[index as usize];
            }
        };
        for offset in 0..prefix {
            block(offset, 1);
        }
        let mut offset = length - 4;
        while offset >= prefix {
            block(offset, 4);
            offset -= 4;
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn blend_page_region_additive(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    opacity: u8,
) -> bool {
    if width <= 0 || height <= 0 || opacity == 0 {
        return false;
    }
    let (mut sx, mut sy, mut dx, mut dy) = (
        src_x as i64,
        src_y as i64,
        dst_x as i64,
        dst_y as i64,
    );
    let (mut w, mut h) = (width as i64, height as i64);
    if sx < 0 {
        let clipped = -sx;
        sx = 0;
        dx += clipped;
        w -= clipped;
    }
    if sy < 0 {
        let clipped = -sy;
        sy = 0;
        dy += clipped;
        h -= clipped;
    }
    if dx < 0 {
        let clipped = -dx;
        dx = 0;
        sx += clipped;
        w -= clipped;
    }
    if dy < 0 {
        let clipped = -dy;
        dy = 0;
        sy += clipped;
        h -= clipped;
    }
    w = w.min(src.width as i64 - sx).min(dst.width as i64 - dx);
    h = h.min(src.height as i64 - sy).min(dst.height as i64 - dy);
    if w <= 0 || h <= 0 {
        return false;
    }
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let dst_pixels = Arc::make_mut(&mut dst.pixels);
    for row in 0..h as usize {
        for column in 0..w as usize {
            let source = (sy as usize + row) * src_stride + (sx as usize + column) * 4;
            let target = (dy as usize + row) * dst_stride + (dx as usize + column) * 4;
            for channel in 0..3 {
                let contribution = if opacity == 255 {
                    u16::from(src.pixels[source + channel])
                } else {
                    (u16::from(src.pixels[source + channel]) * u16::from(opacity)) >> 8
                };
                dst_pixels[target + channel] = (u16::from(dst_pixels[target + channel])
                    + contribution)
                    .min(255) as u8;
            }
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn blend_page_region_multiply(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    opacity: u8,
) -> bool {
    if width <= 0 || height <= 0 {
        return false;
    }
    let (mut sx, mut sy, mut dx, mut dy) = (
        src_x as i64,
        src_y as i64,
        dst_x as i64,
        dst_y as i64,
    );
    let (mut w, mut h) = (width as i64, height as i64);
    if sx < 0 {
        let clipped = -sx;
        sx = 0;
        dx += clipped;
        w -= clipped;
    }
    if sy < 0 {
        let clipped = -sy;
        sy = 0;
        dy += clipped;
        h -= clipped;
    }
    if dx < 0 {
        let clipped = -dx;
        dx = 0;
        sx += clipped;
        w -= clipped;
    }
    if dy < 0 {
        let clipped = -dy;
        dy = 0;
        sy += clipped;
        h -= clipped;
    }
    w = w.min(src.width as i64 - sx).min(dst.width as i64 - dx);
    h = h.min(src.height as i64 - sy).min(dst.height as i64 - dy);
    if w <= 0 || h <= 0 {
        return false;
    }
    let destination_weight = 256_u32 - u32::from(opacity);
    let multiply_weight = u32::from(opacity);
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let dst_pixels = Arc::make_mut(&mut dst.pixels);
    for row in 0..h as usize {
        for column in 0..w as usize {
            let source = (sy as usize + row) * src_stride + (sx as usize + column) * 4;
            let target = (dy as usize + row) * dst_stride + (dx as usize + column) * 4;
            for channel in 0..3 {
                let source_value = u32::from(src.pixels[source + channel]);
                let destination_value = u32::from(dst_pixels[target + channel]);
                let multiplied = (destination_value * (source_value + 1)) >> 8;
                dst_pixels[target + channel] = ((destination_weight * destination_value
                    + multiply_weight * multiplied) >> 8) as u8;
            }
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn blend_page_region_lighten(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    opacity: u8,
) -> bool {
    if width <= 0 || height <= 0 || opacity == 0 {
        return false;
    }
    let (mut sx, mut sy, mut dx, mut dy) = (
        src_x as i64,
        src_y as i64,
        dst_x as i64,
        dst_y as i64,
    );
    let (mut w, mut h) = (width as i64, height as i64);
    if sx < 0 {
        let clipped = -sx;
        sx = 0;
        dx += clipped;
        w -= clipped;
    }
    if sy < 0 {
        let clipped = -sy;
        sy = 0;
        dy += clipped;
        h -= clipped;
    }
    if dx < 0 {
        let clipped = -dx;
        dx = 0;
        sx += clipped;
        w -= clipped;
    }
    if dy < 0 {
        let clipped = -dy;
        dy = 0;
        sy += clipped;
        h -= clipped;
    }
    w = w.min(src.width as i64 - sx).min(dst.width as i64 - dx);
    h = h.min(src.height as i64 - sy).min(dst.height as i64 - dy);
    if w <= 0 || h <= 0 {
        return false;
    }
    let maximum_weight = u32::from(opacity) + 1;
    let destination_weight = 255_u32 - u32::from(opacity);
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let dst_pixels = Arc::make_mut(&mut dst.pixels);
    for row in 0..h as usize {
        for column in 0..w as usize {
            let source = (sy as usize + row) * src_stride + (sx as usize + column) * 4;
            let target = (dy as usize + row) * dst_stride + (dx as usize + column) * 4;
            for channel in 0..3 {
                let source_value = u32::from(src.pixels[source + channel]);
                let destination_value = u32::from(dst_pixels[target + channel]);
                let maximum = source_value.max(destination_value);
                dst_pixels[target + channel] = ((maximum_weight * maximum
                    + destination_weight * destination_value) >> 8) as u8;
            }
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn copy_page_region_with_alpha_view(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    src_alpha: bool,
    dst_alpha: bool,
) -> bool {
    if width <= 0 || height <= 0 {
        return false;
    }
    let (mut sx, mut sy, mut dx, mut dy) = (
        src_x as i64,
        src_y as i64,
        dst_x as i64,
        dst_y as i64,
    );
    let (mut w, mut h) = (width as i64, height as i64);
    if sx < 0 {
        let clipped = -sx;
        sx = 0;
        dx += clipped;
        w -= clipped;
    }
    if sy < 0 {
        let clipped = -sy;
        sy = 0;
        dy += clipped;
        h -= clipped;
    }
    if dx < 0 {
        let clipped = -dx;
        dx = 0;
        sx += clipped;
        w -= clipped;
    }
    if dy < 0 {
        let clipped = -dy;
        dy = 0;
        sy += clipped;
        h -= clipped;
    }
    w = w.min(src.width as i64 - sx).min(dst.width as i64 - dx);
    h = h.min(src.height as i64 - sy).min(dst.height as i64 - dy);
    if w <= 0 || h <= 0 {
        return false;
    }
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let src_pixels = src.pixels.clone();
    let dst_pixels = Arc::make_mut(&mut dst.pixels);
    for row in 0..h as usize {
        for column in 0..w as usize {
            let src_offset = (sy as usize + row) * src_stride
                + (sx as usize + column) * 4;
            let dst_offset = (dy as usize + row) * dst_stride
                + (dx as usize + column) * 4;
            if src_alpha {
                let native_alpha = 255 - src_pixels[src_offset + 3];
                if dst_alpha {
                    dst_pixels[dst_offset + 3] = 255 - native_alpha;
                } else {
                    dst_pixels[dst_offset..dst_offset + 3].fill(native_alpha);
                    dst_pixels[dst_offset + 3] = 0xFF;
                }
            } else if dst_alpha {
                let native_alpha = native_8bit_sample(
                    src,
                    sx as usize + column,
                    sy as usize + row,
                );
                dst_pixels[dst_offset + 3] = 255 - native_alpha;
            }
        }
    }
    true
}
#[allow(clippy::too_many_arguments)]
pub(super) fn multiply_alpha_region(
    src: &Page,
    dst: &mut Page,
    src_x: i32,
    src_y: i32,
    width: i32,
    height: i32,
    dst_x: i32,
    dst_y: i32,
    src_is_rgba_view: bool,
    dst_is_rgba_view: bool,
) -> bool {
    if width <= 0 || height <= 0 {
        return false;
    }
    let (mut sx, mut sy, mut dx, mut dy) = (
        src_x as i64,
        src_y as i64,
        dst_x as i64,
        dst_y as i64,
    );
    let (mut w, mut h) = (width as i64, height as i64);
    if sx < 0 {
        let clipped = -sx;
        sx = 0;
        dx += clipped;
        w -= clipped;
    }
    if sy < 0 {
        let clipped = -sy;
        sy = 0;
        dy += clipped;
        h -= clipped;
    }
    if dx < 0 {
        let clipped = -dx;
        dx = 0;
        sx += clipped;
        w -= clipped;
    }
    if dy < 0 {
        let clipped = -dy;
        dy = 0;
        sy += clipped;
        h -= clipped;
    }
    w = w.min(src.width as i64 - sx).min(dst.width as i64 - dx);
    h = h.min(src.height as i64 - sy).min(dst.height as i64 - dy);
    if w <= 0 || h <= 0 {
        return false;
    }
    let src_stride = src.width as usize * 4;
    let dst_stride = dst.width as usize * 4;
    let src_pixels = src.pixels.clone();
    let mut dst_sample_values = dst.indexed_samples.as_deref().cloned();
    let dst_pixels = Arc::make_mut(&mut dst.pixels);
    for row in 0..h as usize {
        for column in 0..w as usize {
            let source = (sy as usize + row) * src_stride + (sx as usize + column) * 4;
            let target = (dy as usize + row) * dst_stride + (dx as usize + column) * 4;
            let src_alpha = if src_is_rgba_view {
                255 - src_pixels[source + 3]
            } else {
                native_8bit_sample(src, sx as usize + column, sy as usize + row)
            };
            let dst_alpha = if dst_is_rgba_view {
                255 - dst_pixels[target + 3]
            } else {
                dst_sample_values
                    .as_ref()
                    .map(|samples| {
                        samples[(dy as usize + row) * dst.width as usize + dx as usize
                            + column]
                    })
                    .unwrap_or(dst_pixels[target])
            };
            let multiplied = ((u16::from(dst_alpha) * (u16::from(src_alpha) + 1)) >> 8)
                as u8;
            if dst_is_rgba_view {
                dst_pixels[target + 3] = 255 - multiplied;
            } else {
                dst_pixels[target..target + 3].fill(multiplied);
                dst_pixels[target + 3] = 255;
                if let Some(samples) = dst_sample_values.as_mut() {
                    samples[(dy as usize + row) * dst.width as usize + dx as usize
                        + column] = multiplied;
                }
            }
        }
    }
    if let Some(samples) = dst_sample_values {
        dst.indexed_samples = Some(Arc::new(samples));
    }
    true
}
pub(super) fn reprioritize_sprite(
    sprites: &mut HashMap<u32, Sprite>,
    order: &mut Vec<u32>,
    sprite: u32,
    reference: Option<u32>,
    high: bool,
    grouped: bool,
) -> bool {
    let Some(sprite_index) = order.iter().position(|handle| *handle == sprite) else {
        return false;
    };
    if reference == Some(sprite) {
        return false;
    }
    let reference_group = match reference {
        Some(reference) => {
            if !order.contains(&reference) {
                return false;
            }
            Some(sprites.get(&reference).map_or(reference, |value| value.group_id))
        }
        None => None,
    };
    order.remove(sprite_index);
    let insertion = match reference {
        None if high => order.len(),
        None => 0,
        Some(reference) => {
            let reference_index = order
                .iter()
                .position(|handle| *handle == reference)
                .expect("reference validated before detach");
            let group = reference_group.expect("reference group exists");
            if high {
                let mut insertion = reference_index + 1;
                if grouped {
                    while insertion < order.len()
                        && sprites
                            .get(&order[insertion])
                            .is_some_and(|value| value.group_id == group)
                    {
                        insertion += 1;
                    }
                }
                insertion
            } else {
                let mut insertion = reference_index;
                if grouped {
                    while insertion > 0
                        && sprites
                            .get(&order[insertion - 1])
                            .is_some_and(|value| value.group_id == group)
                    {
                        insertion -= 1;
                    }
                }
                insertion
            }
        }
    };
    order.insert(insertion, sprite);
    if let (Some(group), Some(value)) = (reference_group, sprites.get_mut(&sprite)) {
        value.group_id = group;
    }
    true
}

pub(super) fn fade_table(
    frame: i32,
    duration: i32,
    hard: i32,
    invert: i32,
) -> Option<[u8; 256]> {
    if duration <= 0
        || frame < 0
        || frame > duration
        || (hard != 0 && hard != 1)
        || (invert != 0 && invert != 1)
    {
        return None;
    }
    let hard = hard != 0;
    let invert = invert != 0;
    let progress = (i64::from(frame) * if hard { 256 } else { 512 }
        / i64::from(duration)) as i32
        + if hard { 256 } else { 0 };
    let limit = if hard { 0 } else { 255 };
    let mut table = [0u8; 256];
    for (n, slot) in table.iter_mut().enumerate() {
        let key = (n as i32) ^ if invert { 255 } else { 0 };
        let level = (512 - progress - key).max(0);
        *slot = (255 - if level > limit { 255 } else { level }) as u8;
    }
    Some(table)
}
fn mask_sample(samples: &[u8], width: usize, height: usize, x: i64, y: i64) -> u8 {
    if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
        return 0;
    }
    samples.get(y as usize * width + x as usize).copied().unwrap_or(0)
}
fn set_mask_sample(
    samples: &mut [u8],
    width: usize,
    height: usize,
    x: i64,
    y: i64,
    value: u8,
) {
    if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
        return;
    }
    let index = y as usize * width + x as usize;
    if let Some(slot) = samples.get_mut(index) {
        *slot = value;
    }
}
#[allow(clippy::too_many_arguments)]
pub(super) fn fuchidori_region(
    source_pixels: Option<&[u8]>,
    source_width: usize,
    source_height: usize,
    destination_pixels: &mut [u8],
    destination_width: usize,
    destination_height: usize,
    control_samples: &[u8],
    control_width: usize,
    control_height: usize,
    table: &[u32; 256],
    dx: i64,
    dy: i64,
    source_mask: Option<(&[u8], usize, usize)>,
    destination_mask: Option<(&mut [u8], usize, usize)>,
) -> Option<[i32; 4]> {
    let width = source_width.min(control_width);
    let height = source_height.min(control_height);
    let x0 = (-dx).max(0);
    let y0 = (-dy).max(0);
    let x1 = (width as i64).min(destination_width as i64 - dx);
    let y1 = (height as i64).min(destination_height as i64 - dy);
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let (src_mask, src_mask_width, src_mask_height) = match source_mask {
        Some((samples, width, height)) => (Some(samples), width, height),
        None => (None, 0, 0),
    };
    let alpha = src_mask.is_some() && destination_mask.is_some();
    let (mut dst_mask, dst_mask_width, dst_mask_height) = match destination_mask {
        Some((samples, width, height)) => (Some(samples), width, height),
        None => (None, 0, 0),
    };
    for y in y0..y1 {
        for x in x0..x1 {
            let from = (y as usize * source_width + x as usize) * 4;
            let to_x = x + dx;
            let to_y = y + dy;
            let to = (to_y as usize * destination_width + to_x as usize) * 4;
            let source = match source_pixels {
                Some(pixels) => [
                    pixels[from],
                    pixels[from + 1],
                    pixels[from + 2],
                    pixels[from + 3],
                ],
                None => [
                    destination_pixels[from],
                    destination_pixels[from + 1],
                    destination_pixels[from + 2],
                    destination_pixels[from + 3],
                ],
            };
            let entry = table
                [control_samples[y as usize * control_width + x as usize] as usize];
            let code = (entry >> 24) as u8;
            let group = code & 0xC0;
            let sub = code & 0x30;
            let amount = code & 0x0F;
            let mut source_alpha = false;
            if code == 0 {
                destination_pixels[to..to + 4].copy_from_slice(&source);
                source_alpha = true;
            } else if code == 128 || group == 128 {
                for c in 0..3 {
                    destination_pixels[to + c] =
                        ((entry >> ((2 - c) * 8)) & 0xFF) as u8;
                }
                if alpha {
                    let a = src_mask
                        .map(|samples| {
                            mask_sample(
                                samples,
                                src_mask_width,
                                src_mask_height,
                                x,
                                y,
                            )
                        })
                        .unwrap_or(0);
                    let b = dst_mask
                        .as_deref()
                        .map(|samples| {
                            mask_sample(
                                samples,
                                dst_mask_width,
                                dst_mask_height,
                                to_x,
                                to_y,
                            )
                        })
                        .unwrap_or(0);
                    let value = if code == 128 {
                        ((u16::from(a) * u16::from(b)) >> 8) as u8
                    } else {
                        a.min(b).min(amount * 17)
                    };
                    if let Some(samples) = dst_mask.as_deref_mut() {
                        set_mask_sample(
                            samples,
                            dst_mask_width,
                            dst_mask_height,
                            to_x,
                            to_y,
                            value,
                        );
                    }
                }
            } else if group == 0 || group == 64 {
                for c in 0..3 {
                    let base = if group == 0 {
                        i32::from(source[c])
                    } else {
                        i32::from(destination_pixels[to + c])
                    };
                    let color = ((entry >> ((2 - c) * 8)) & 0xFF) as i32;
                    let value = if sub == 16 {
                        (base + color).min(255)
                    } else if sub == 32 {
                        (base - color).max(0)
                    } else if sub == 0 && group == 0 {
                        let current = i32::from(destination_pixels[to + c]);
                        (i32::from(source[c]) * (15 - i32::from(amount))
                            + current * i32::from(amount))
                            / 15
                    } else {
                        continue;
                    };
                    destination_pixels[to + c] = value as u8;
                }
                source_alpha = group == 0 && sub != 48;
            }
            if alpha && source_alpha {
                let value = src_mask
                    .map(|samples| {
                        mask_sample(samples, src_mask_width, src_mask_height, x, y)
                    })
                    .unwrap_or(0);
                if let Some(samples) = dst_mask.as_deref_mut() {
                    set_mask_sample(
                        samples,
                        dst_mask_width,
                        dst_mask_height,
                        to_x,
                        to_y,
                        value,
                    );
                }
            }
        }
    }
    Some([
        (x0 + dx) as i32,
        (y0 + dy) as i32,
        (x1 - x0) as i32,
        (y1 - y0) as i32,
    ])
}
#[allow(clippy::too_many_arguments)]
pub(super) fn table_copy_region(
    source_pixels: &[u8],
    source_width: usize,
    source_height: usize,
    destination_pixels: &mut [u8],
    destination_width: usize,
    destination_height: usize,
    control_samples: &[u8],
    table: &[u8; 256],
    sx: i64,
    sy: i64,
    w: i64,
    h: i64,
    dx: i64,
    dy: i64,
    destination_mask: Option<(&mut [u8], usize, usize)>,
) -> Option<[i32; 4]> {
    let left = 0.max(-sx).max(-dx);
    let top = 0.max(-sy).max(-dy);
    let right = w
        .min(source_width as i64 - sx)
        .min(destination_width as i64 - dx);
    let bottom = h
        .min(source_height as i64 - sy)
        .min(destination_height as i64 - dy);
    if left >= right || top >= bottom {
        return None;
    }
    let (mut dst_mask, mask_width, mask_height) = match destination_mask {
        Some((samples, width, height)) => (Some(samples), width, height),
        None => (None, 0, 0),
    };
    for y in top..bottom {
        for x in left..right {
            let source_x = (sx + x) as usize;
            let source_y = (sy + y) as usize;
            let from = (source_y * source_width + source_x) * 4;
            let to_x = x + dx;
            let to_y = y + dy;
            let to = (to_y as usize * destination_width + to_x as usize) * 4;
            let anti = table[control_samples[source_y * source_width + source_x] as usize];
            if anti == 255 {
                continue;
            }
            if anti == 0 {
                destination_pixels[to..to + 4]
                    .copy_from_slice(&source_pixels[from..from + 4]);
            } else {
                let destination_weight = u32::from(anti) + 1;
                let source_weight = 256 - u32::from(anti);
                for c in 0..4 {
                    let destination = u32::from(destination_pixels[to + c]);
                    let source = u32::from(source_pixels[from + c]);
                    destination_pixels[to + c] = ((destination * destination_weight
                        + source * source_weight)
                        >> 8) as u8;
                }
            }
            if let Some(samples) = dst_mask.as_deref_mut() {
                let previous = i64::from(mask_sample(
                    samples,
                    mask_width,
                    mask_height,
                    to_x,
                    to_y,
                ));
                let value = ((previous * (i64::from(anti) + 1)) >> 8) as u8;
                set_mask_sample(samples, mask_width, mask_height, to_x, to_y, value);
            }
        }
    }
    Some([
        (left + dx) as i32,
        (top + dy) as i32,
        (right - left) as i32,
        (bottom - top) as i32,
    ])
}
#[allow(clippy::too_many_arguments)]
pub(super) fn table_copy_region_in_place(
    page_pixels: &mut [u8],
    page_width: usize,
    page_height: usize,
    control_samples: &[u8],
    table: &[u8; 256],
    sx: i64,
    sy: i64,
    w: i64,
    h: i64,
    dx: i64,
    dy: i64,
    destination_mask: Option<(&mut [u8], usize, usize)>,
) -> Option<[i32; 4]> {
    let width = page_width as i64;
    let height = page_height as i64;
    let left = 0.max(-sx).max(-dx);
    let top = 0.max(-sy).max(-dy);
    let right = w.min(width - sx).min(width - dx);
    let bottom = h.min(height - sy).min(height - dy);
    if left >= right || top >= bottom {
        return None;
    }
    let (mut dst_mask, mask_width, mask_height) = match destination_mask {
        Some((samples, width, height)) => (Some(samples), width, height),
        None => (None, 0, 0),
    };
    for y in top..bottom {
        for x in left..right {
            let source_x = (sx + x) as usize;
            let source_y = (sy + y) as usize;
            let from = (source_y * page_width + source_x) * 4;
            let to_x = x + dx;
            let to_y = y + dy;
            let to = (to_y as usize * page_width + to_x as usize) * 4;
            let anti = table[control_samples[source_y * page_width + source_x] as usize];
            if anti == 255 {
                continue;
            }
            let source = [
                page_pixels[from],
                page_pixels[from + 1],
                page_pixels[from + 2],
                page_pixels[from + 3],
            ];
            if anti == 0 {
                page_pixels[to..to + 4].copy_from_slice(&source);
            } else {
                let destination_weight = u32::from(anti) + 1;
                let source_weight = 256 - u32::from(anti);
                for c in 0..4 {
                    let destination = u32::from(page_pixels[to + c]);
                    page_pixels[to + c] = ((destination * destination_weight
                        + u32::from(source[c]) * source_weight)
                        >> 8) as u8;
                }
            }
            if let Some(samples) = dst_mask.as_deref_mut() {
                let previous = i64::from(mask_sample(
                    samples,
                    mask_width,
                    mask_height,
                    to_x,
                    to_y,
                ));
                let value = ((previous * (i64::from(anti) + 1)) >> 8) as u8;
                set_mask_sample(samples, mask_width, mask_height, to_x, to_y, value);
            }
        }
    }
    Some([
        (left + dx) as i32,
        (top + dy) as i32,
        (right - left) as i32,
        (bottom - top) as i32,
    ])
}
#[allow(clippy::too_many_arguments)]
pub(super) fn thumbnail_rect_region(
    source_pixels: &[u8],
    source_width: usize,
    source_height: usize,
    destination_pixels: &mut [u8],
    destination_width: usize,
    destination_height: usize,
    sx: i64,
    sy: i64,
    w: i64,
    h: i64,
    dx: i64,
    dy: i64,
    dw: i64,
    dh: i64,
    destination_mask: Option<(&mut [u8], usize, usize)>,
) -> Result<Option<[i32; 4]>, &'static str> {
    if !(w > 0 && h > 0 && dw > 0 && dh > 0 && dw <= 32768 && dh <= 32768) {
        return Err("thumbnail dimensions");
    }
    if sx < 0
        || sy < 0
        || sx + w > source_width as i64
        || sy + h > source_height as i64
    {
        return Err("thumbnail source rectangle outside page");
    }
    let cw = w / dw;
    let ch = h / dh;
    let offsets = [
        (cw / 5, ch / 5),
        (2 * cw / 5, 3 * ch / 5),
        (3 * cw / 5, 4 * ch / 5),
        (4 * cw / 5, 2 * ch / 5),
    ];
    let x0 = (-dx).max(0);
    let y0 = (-dy).max(0);
    let x1 = dw.min(destination_width as i64 - dx);
    let y1 = dh.min(destination_height as i64 - dy);
    if x0 >= x1 || y0 >= y1 {
        return Ok(None);
    }
    let (mut dst_mask, mask_width, mask_height) = match destination_mask {
        Some((samples, width, height)) => (Some(samples), width, height),
        None => (None, 0, 0),
    };
    for y in y0..y1 {
        for x in x0..x1 {
            let px = sx + w * x / dw;
            let py = sy + h * y / dh;
            let to_x = x + dx;
            let to_y = y + dy;
            let to = (to_y as usize * destination_width + to_x as usize) * 4;
            for c in 0..3 {
                let mut total = 0u32;
                for (shift_x, shift_y) in offsets {
                    let sample_x = px + shift_x;
                    let sample_y = py + shift_y;
                    if sample_x >= 0
                        && sample_y >= 0
                        && (sample_x as usize) < source_width
                        && (sample_y as usize) < source_height
                    {
                        total += u32::from(
                            source_pixels
                                [(sample_y as usize * source_width + sample_x as usize)
                                    * 4
                                    + c],
                        );
                    }
                }
                destination_pixels[to + c] = (total / 4) as u8;
            }
            if let Some(samples) = dst_mask.as_deref_mut() {
                set_mask_sample(
                    samples,
                    mask_width,
                    mask_height,
                    to_x,
                    to_y,
                    0,
                );
            }
        }
    }
    Ok(Some([
        (x0 + dx) as i32,
        (y0 + dy) as i32,
        (x1 - x0) as i32,
        (y1 - y0) as i32,
    ]))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn page_from_pixels(width: u32, height: u32, pixels: Vec<u8>) -> Page {
        assert_eq!(pixels.len(), width as usize * height as usize * 4);
        let seed = Arc::new(pixels.clone());
        Page {
            width,
            height,
            pixels: Arc::new(pixels),
            presentation_seed: seed,
            presentation: None,
            indexed_samples: None,
            indexed_palette: None,
            revision: 0,
            alpha_masked: false,
            draw_mode: 0,
        }
    }
    fn indexed_page(
        width: u32,
        height: u32,
        samples: Vec<u8>,
        palette: Option<Vec<[u8; 4]>>,
    ) -> Page {
        let palette = palette.unwrap_or_else(|| {
            (0..=255u8).map(|value| [value, value, value, 255]).collect()
        });
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for sample in &samples {
            let entry = palette[*sample as usize];
            pixels.extend_from_slice(&entry);
        }
        let seed = Arc::new(pixels.clone());
        Page {
            width,
            height,
            pixels: Arc::new(pixels),
            presentation_seed: seed,
            presentation: None,
            indexed_samples: Some(Arc::new(samples)),
            indexed_palette: Some(Arc::new(palette)),
            revision: 0,
            alpha_masked: false,
            draw_mode: 0,
        }
    }
    fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Page {
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for _ in 0..width as usize * height as usize {
            pixels.extend_from_slice(&rgba);
        }
        page_from_pixels(width, height, pixels)
    }
    fn pixel(page: &Page, x: u32, y: u32) -> [u8; 4] {
        let offset = (y as usize * page.width as usize + x as usize) * 4;
        [
            page.pixels[offset],
            page.pixels[offset + 1],
            page.pixels[offset + 2],
            page.pixels[offset + 3],
        ]
    }

    #[test]
    fn transform_nearest_matches_axis_aligned_emulator_formula() {
        let colors = [
            [10u8, 0, 0],
            [20, 0, 0],
            [30, 0, 0],
            [40, 0, 0],
            [50, 0, 0],
            [60, 0, 0],
        ];
        let mut source_pixels = Vec::new();
        for color in colors {
            source_pixels.extend_from_slice(&[color[0], color[1], color[2], 255]);
        }
        let source = page_from_pixels(3, 2, source_pixels);
        let mut destination = solid(5, 4, [7, 8, 9, 255]);
        let scale_x = 5.0f32 / 3.0;
        let scale_y = 2.0f32;
        assert!(transform_copy_page_region(
            &source,
            &mut destination,
            0,
            0,
            3,
            2,
            0,
            0,
            5,
            4,
            0.0,
            scale_x,
            scale_y,
            false,
            false
        ));
        let xs = f64::from(scale_x);
        let ys = f64::from(scale_y);
        for y in 0..4 {
            for x in 0..5 {
                let rx = f64::from(x) + 0.5 - 2.5;
                let ry = f64::from(y) + 0.5 - 2.0;
                let u = rx / xs + 1.5;
                let v = ry / ys + 1.0;
                let expected = if (0.0..3.0).contains(&u) && (0.0..2.0).contains(&v) {
                    colors[v.floor() as usize * 3 + u.floor() as usize]
                } else {
                    [7, 8, 9]
                };
                let actual = pixel(&destination, x, y);
                assert_eq!(&actual[..3], &expected, "pixel ({x},{y})");
                assert_eq!(actual[3], 255);
            }
        }
    }

    #[test]
    fn transform_nearest_uses_destination_center_edges_and_negative_scale() {
        let mut source_pixels = Vec::new();
        for value in [10u8, 20, 30, 40] {
            source_pixels.extend_from_slice(&[value, 0, 0, 255]);
        }
        let source = page_from_pixels(4, 1, source_pixels);
        let mut destination = solid(7, 3, [7, 8, 9, 255]);
        assert!(transform_copy_page_region(
            &source,
            &mut destination,
            0,
            0,
            4,
            1,
            1,
            1,
            5,
            1,
            0.0,
            1.0,
            1.0,
            false,
            false
        ));
        for x in 1usize..5 {
            assert_eq!(
                pixel(&destination, x as u32, 1)[0],
                [10u8, 20, 30, 40][x - 1]
            );
        }
        assert_eq!(pixel(&destination, 5, 1)[0], 7);
        assert_eq!(pixel(&destination, 0, 1)[0], 7);
        assert_eq!(pixel(&destination, 1, 0)[0], 7);
        // Negative scale mirrors around the destination center.
        let source_pair = page_from_pixels(2, 1, vec![11, 0, 0, 255, 22, 0, 0, 255]);
        let mut mirrored = solid(2, 1, [7, 7, 7, 255]);
        assert!(transform_copy_page_region(
            &source_pair,
            &mut mirrored,
            0,
            0,
            2,
            1,
            0,
            0,
            2,
            1,
            0.0,
            -1.0,
            1.0,
            false,
            false
        ));
        assert_eq!(pixel(&mirrored, 0, 0)[0], 22);
        assert_eq!(pixel(&mirrored, 1, 0)[0], 11);
        // Negative source origin and source rectangle beyond the page edge.
        let mut clipped = solid(3, 1, [7, 7, 7, 255]);
        assert!(transform_copy_page_region(
            &source,
            &mut clipped,
            -1,
            0,
            3,
            1,
            0,
            0,
            3,
            1,
            0.0,
            1.0,
            1.0,
            false,
            false
        ));
        assert_eq!(pixel(&clipped, 0, 0)[0], 7);
        assert_eq!(pixel(&clipped, 1, 0)[0], 10);
        assert_eq!(pixel(&clipped, 2, 0)[0], 20);
        let mut extending = solid(5, 1, [7, 7, 7, 255]);
        assert!(transform_copy_page_region(
            &source,
            &mut extending,
            0,
            0,
            5,
            1,
            0,
            0,
            5,
            1,
            0.0,
            1.0,
            1.0,
            false,
            false
        ));
        assert_eq!(pixel(&extending, 2, 0)[0], 30);
        assert_eq!(pixel(&extending, 3, 0)[0], 40);
        assert_eq!(pixel(&extending, 4, 0)[0], 7);
    }

    #[test]
    fn transform_rotation_matches_composite_inverse_formula() {
        let colors = [
            [10u8, 20, 30],
            [40, 50, 60],
            [70, 80, 90],
            [100, 110, 120],
        ];
        let mut source_pixels = Vec::new();
        for color in colors {
            source_pixels.extend_from_slice(&[color[0], color[1], color[2], 255]);
        }
        let source = page_from_pixels(2, 2, source_pixels);
        let mut destination = solid(2, 2, [1, 2, 3, 255]);
        assert!(transform_copy_page_region(
            &source,
            &mut destination,
            0,
            0,
            2,
            2,
            0,
            0,
            2,
            2,
            90.0,
            1.0,
            1.0,
            false,
            false
        ));
        assert_eq!(&pixel(&destination, 0, 0)[..3], &colors[2]);
        assert_eq!(&pixel(&destination, 1, 0)[..3], &colors[0]);
        assert_eq!(&pixel(&destination, 0, 1)[..3], &colors[3]);
        assert_eq!(&pixel(&destination, 1, 1)[..3], &colors[1]);
    }

    #[test]
    fn blend_palette_extcopy_uses_two_truncated_tables() {
        let mut palette = vec![[0u8; 4]; 256];
        palette[5] = [200, 100, 50, 255];
        let source = indexed_page(1, 1, vec![5], Some(palette));
        for transparency in [0u8, 1, 127, 128, 254, 255] {
            let mut destination = solid(1, 1, [10, 20, 30, 44]);
            assert!(blend_indexed_source_page_region(
                &source,
                &mut destination,
                0,
                0,
                1,
                1,
                0,
                0,
                transparency
            ));
            let t = u32::from(transparency);
            let mut expected = [0u8; 3];
            for (channel, value) in [200u32, 100, 50].into_iter().enumerate() {
                let destination_value = u32::from([10u8, 20, 30][channel]);
                expected[channel] = (((destination_value * (t + 1)) >> 8)
                    + ((value * (256 - t)) >> 8)) as u8;
            }
            let actual = pixel(&destination, 0, 0);
            assert_eq!(&actual[..3], &expected, "transparency {transparency}");
            assert_eq!(actual[3], 44);
        }
        let mut palette = vec![[0u8; 4]; 256];
        palette[5] = [255, 255, 255, 255];
        let source = indexed_page(1, 1, vec![5], Some(palette));
        let mut destination = solid(1, 1, [1, 1, 1, 44]);
        assert!(blend_indexed_source_page_region(
            &source,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            128
        ));
        let actual = pixel(&destination, 0, 0);
        // Two truncated tables give 127; the merged formula would give 128.
        assert_eq!(&actual[..3], &[127, 127, 127]);
        assert_eq!(((1u32 * 129 + 255u32 * 128) >> 8), 128);
    }

    #[test]
    fn blend_page_region_over_early_exit_and_rounding() {
        let source = solid(1, 1, [200, 100, 50, 255]);
        let mut destination = solid(1, 1, [7, 8, 9, 10]);
        assert!(!blend_page_region_over(
            &source,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            0,
            false,
            true
        ));
        assert_eq!(pixel(&destination, 0, 0), [7, 8, 9, 10]);
        let masked = solid(1, 1, [200, 100, 50, 255]);
        assert!(!blend_page_region_over(
            &masked,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            0,
            true,
            true
        ));
        assert_eq!(pixel(&destination, 0, 0), [7, 8, 9, 10]);
        // transparency=254 with anti=0 is blended, not skipped.
        let source_anti254 = solid(1, 1, [255, 0, 128, 1]);
        let mut destination = solid(1, 1, [0, 0, 0, 255]);
        assert!(blend_page_region_over(
            &source_anti254,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            255,
            true,
            false
        ));
        assert_eq!(&pixel(&destination, 0, 0)[..3], &[1, 0, 1]);
        // transparency=255 with a masked source is skipped entirely.
        let source_anti255 = solid(1, 1, [255, 0, 128, 0]);
        let mut destination = solid(1, 1, [7, 8, 9, 10]);
        assert!(!blend_page_region_over(
            &source_anti255,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            255,
            true,
            true
        ));
        assert_eq!(pixel(&destination, 0, 0), [7, 8, 9, 10]);
        // transparency=254 with non-zero anti is skipped for masked sources.
        let source_anti253 = solid(1, 1, [255, 255, 255, 2]);
        let mut destination = solid(1, 1, [7, 8, 9, 10]);
        assert!(!blend_page_region_over(
            &source_anti253,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            254,
            true,
            true
        ));
        assert_eq!(pixel(&destination, 0, 0), [7, 8, 9, 10]);
        // transparency=1 blends with (2*dst + 255*src) >> 8, not a direct copy.
        let source_anti1 = solid(1, 1, [255, 255, 255, 254]);
        let mut destination = solid(1, 1, [0, 0, 0, 255]);
        assert!(blend_page_region_over(
            &source_anti1,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            255,
            true,
            false
        ));
        assert_eq!(&pixel(&destination, 0, 0)[..3], &[254, 254, 254]);
        let plain = solid(1, 1, [255, 255, 255, 255]);
        let mut destination = solid(1, 1, [0, 0, 0, 255]);
        assert!(blend_page_region_over(
            &plain,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            254,
            false,
            false
        ));
        assert_eq!(&pixel(&destination, 0, 0)[..3], &[254, 254, 254]);
    }

    #[test]
    fn extcopy_profile_variants_match_emulator_thresholds() {
        // Mask anti 254: color_bytes=3 skips at transparency>=254, RGBA blends.
        let source = solid(1, 1, [255, 255, 255, 1]);
        let mut destination = solid(1, 1, [0, 0, 0, 255]);
        extcopy_rgb_page_region(
            &source,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            0,
            ExtCopyProfile::rgb24(),
            true,
            false,
        );
        assert_eq!(pixel(&destination, 0, 0), [0, 0, 0, 255]);
        let mut destination = solid(1, 1, [0, 0, 0, 255]);
        extcopy_rgb_page_region(
            &source,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            0,
            ExtCopyProfile::DEFAULT,
            true,
            false,
        );
        assert_eq!(pixel(&destination, 0, 0), [1, 1, 1, 254]);
        // Mask anti 1: 24-bit extcopy copies directly at transparency<=1.
        let source = solid(1, 1, [255, 128, 64, 254]);
        let mut destination = solid(1, 1, [0, 7, 200, 255]);
        extcopy_rgb_page_region(
            &source,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            0,
            ExtCopyProfile::rgb24(),
            true,
            false,
        );
        assert_eq!(pixel(&destination, 0, 0), [255, 128, 64, 255]);
        let mut destination = solid(1, 1, [0, 7, 200, 255]);
        extcopy_rgb_page_region(
            &source,
            &mut destination,
            0,
            0,
            1,
            1,
            0,
            0,
            0,
            ExtCopyProfile::DEFAULT,
            true,
            false,
        );
        let expected_r = ((255u32 * 255) >> 8) as u8;
        let expected_g = ((7u32 * 2 + 128 * 255) >> 8) as u8;
        let expected_b = ((200u32 * 2 + 64 * 255) >> 8) as u8;
        assert_eq!(pixel(&destination, 0, 0), [expected_r, expected_g, expected_b, 255]);
        assert_ne!(expected_r, 255);
    }

    #[test]
    fn extcopy_self_page_24bit_uses_reversed_byte_order() {
        fn reference_extcopy(
            original: &[u8],
            page_width: usize,
            sx: usize,
            dx: usize,
            span: usize,
            anti: u32,
        ) -> Vec<u8> {
            let mut bgr = Vec::with_capacity(page_width * 3);
            for x in 0..page_width {
                let offset = x * 4;
                bgr.extend_from_slice(&[original[offset + 2], original[offset + 1], original[offset]]);
            }
            let from = sx * 3;
            let to = dx * 3;
            let length = span * 3;
            let prefix = length % 4;
            let blend = |bytes: &mut Vec<u8>, offset: usize, count: usize| {
                let mut values = [0u8; 4];
                for index in 0..count {
                    let source = u32::from(bytes[from + offset + index]);
                    let destination = u32::from(bytes[to + offset + index]);
                    values[index] = (((destination * (anti + 1))
                        + (source * (256 - anti)))
                        >> 8) as u8;
                }
                for index in 0..count {
                    bytes[to + offset + index] = values[index];
                }
            };
            for offset in 0..prefix {
                blend(&mut bgr, offset, 1);
            }
            let mut offset = length as i64 - 4;
            while offset >= prefix as i64 {
                blend(&mut bgr, offset as usize, 4);
                offset -= 4;
            }
            bgr
        }
        for (src_x, dst_x) in [(0i32, 1i32), (1i32, 0i32)] {
            let pixels = vec![
                10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255,
            ];
            let mut page = page_from_pixels(4, 1, pixels.clone());
            let clipped = clipped_copy_rects(&page, &page, src_x, 0, 3, 1, dst_x, 0)
                .expect("clipped rectangle");
            let expected = reference_extcopy(
                &pixels,
                4,
                clipped.0,
                clipped.2,
                clipped.4 as usize,
                128,
            );
            assert!(extcopy_rgb_page_region_in_place(
                &mut page,
                src_x,
                0,
                3,
                1,
                dst_x,
                0,
                128,
                ExtCopyProfile::rgb24()
            ));
            for x in 0..4 {
                let actual = pixel(&page, x as u32, 0);
                let base = x * 3;
                assert_eq!(actual[0], expected[base + 2], "R at {x}");
                assert_eq!(actual[1], expected[base + 1], "G at {x}");
                assert_eq!(actual[2], expected[base], "B at {x}");
                assert_eq!(actual[3], 255);
            }
        }
    }

    #[test]
    fn fade_table_matches_emulator_progress_formula() {
        assert_eq!(fade_table(0, 8, 0, 0).unwrap(), [0u8; 256]);
        assert_eq!(fade_table(8, 8, 0, 0).unwrap(), [255u8; 256]);
        assert_eq!(fade_table(0, 8, 1, 0).unwrap(), [0u8; 256]);
        assert_eq!(fade_table(8, 8, 1, 0).unwrap(), [255u8; 256]);
        let soft = fade_table(4, 8, 0, 0).expect("soft fade");
        for n in 0..256usize {
            let level = (512 - 256 - n as i32).clamp(0, 255);
            assert_eq!(soft[n], (255 - level) as u8, "soft n={n}");
        }
        let hard = fade_table(4, 8, 1, 0).expect("hard fade");
        for n in 0..256usize {
            let expected = if n < 128 { 0 } else { 255 };
            assert_eq!(hard[n], expected, "hard n={n}");
        }
        let inverted = fade_table(4, 8, 0, 1).expect("inverted fade");
        for n in 0..256usize {
            let key = (n as i32) ^ 255;
            let level = (512 - 256 - key).clamp(0, 255);
            assert_eq!(inverted[n], (255 - level) as u8, "inverted n={n}");
        }
        for invalid in [
            (0, 0, 0, 0),
            (-1, 8, 0, 0),
            (9, 8, 0, 0),
            (4, 8, 2, 0),
            (4, 8, 0, -1),
        ] {
            assert!(fade_table(invalid.0, invalid.1, invalid.2, invalid.3).is_none());
        }
    }

}