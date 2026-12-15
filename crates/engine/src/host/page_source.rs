use super::image_files::{self, DecodedImage};
use super::pixel_ops::replace_red_colorkey;
use super::text_files::{image_name_stem, resource_candidates, sjis_to_string};
use crate::patch::PatchBundle;
use crate::render_model::PresentationImage;
use crate::vfs::Vfs;
use formats::image::{parse_majiro_image_with_key, MajiroImage};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
#[derive(Clone)]
pub(crate) struct CachedPageTemplate {
    pub(crate) resolved_name: String,
    pub(crate) page: super::Page,
}
const PAGE_TEMPLATE_CACHE_MAX_ENTRIES: usize = 64;
const PAGE_TEMPLATE_CACHE_BUDGET_BYTES: u64 = 768 * 1024 * 1024;
const ALPHA_COMPOSITE_CACHE_MAX_ENTRIES: usize = 128;
const ALPHA_COMPOSITE_CACHE_BUDGET_BYTES: u64 = 256 * 1024 * 1024;
fn cached_page_template_bytes(template: &CachedPageTemplate) -> u64 {
    let mut seen = HashSet::new();
    let mut bytes = 0u64;
    for pixels in [&template.page.pixels, &template.page.presentation_seed] {
        let identity = Arc::as_ptr(pixels) as usize;
        if seen.insert(identity) {
            bytes = bytes.saturating_add(pixels.len() as u64);
        }
    }
    if let Some(presentation) = &template.page.presentation {
        let identity = Arc::as_ptr(&presentation.pixels) as usize;
        if seen.insert(identity) {
            bytes = bytes.saturating_add(presentation.pixels.len() as u64);
        }
    }
    if let Some(samples) = &template.page.indexed_samples {
        let identity = Arc::as_ptr(samples) as usize;
        if seen.insert(identity) {
            bytes = bytes.saturating_add(samples.len() as u64);
        }
    }
    if let Some(palette) = &template.page.indexed_palette {
        bytes = bytes
            .saturating_add((palette.len() * std::mem::size_of::<[u8; 4]>()) as u64);
    }
    bytes
}
pub(crate) struct PageSource {
    pub(crate) page_cache: HashMap<String, Arc<CachedPageTemplate>>,
    page_cache_lru: VecDeque<usize>,
    pub(crate) alpha_composite_cache: HashMap<String, Arc<Vec<u8>>>,
    alpha_composite_cache_lru: VecDeque<String>,
}
impl PageSource {
    pub(crate) fn new() -> Self {
        Self {
            page_cache: HashMap::new(),
            page_cache_lru: VecDeque::new(),
            alpha_composite_cache: HashMap::new(),
            alpha_composite_cache_lru: VecDeque::new(),
        }
    }
    pub(crate) fn contains_template(&self, name: &str) -> bool {
        self.page_cache.contains_key(name)
    }
    pub(crate) fn cached_presentation(
        &self,
        resource_name: &str,
    ) -> Option<Arc<PresentationImage>> {
        self.page_cache
            .get(resource_name)
            .and_then(|template| template.page.presentation.clone())
    }
    pub(crate) fn touch_template(&mut self, template: &Arc<CachedPageTemplate>) {
        let identity = Arc::as_ptr(template) as usize;
        self.page_cache_lru.retain(|cached_identity| *cached_identity != identity);
        self.page_cache_lru.push_back(identity);
    }
    pub(crate) fn trim_template_cache(&mut self) {
        let mut unique = HashMap::<usize, u64>::new();
        for template in self.page_cache.values() {
            unique
                .entry(Arc::as_ptr(template) as usize)
                .or_insert_with(|| cached_page_template_bytes(template));
        }
        let mut resident_bytes = unique.values().copied().sum::<u64>();
        while unique.len() > PAGE_TEMPLATE_CACHE_MAX_ENTRIES
            || resident_bytes > PAGE_TEMPLATE_CACHE_BUDGET_BYTES
        {
            let Some(oldest) = self.page_cache_lru.pop_front() else {
                break;
            };
            let Some(bytes) = unique.remove(&oldest) else {
                continue;
            };
            self.page_cache
                .retain(|_, template| Arc::as_ptr(template) as usize != oldest);
            resident_bytes = resident_bytes.saturating_sub(bytes);
        }
    }
    pub(crate) fn alpha_composite_get(&mut self, key: &str) -> Option<Arc<Vec<u8>>> {
        let pixels = self.alpha_composite_cache.get(key).cloned()?;
        self.alpha_composite_cache_lru.retain(|cached_key| cached_key != key);
        self.alpha_composite_cache_lru.push_back(key.to_owned());
        Some(pixels)
    }
    pub(crate) fn alpha_composite_insert(&mut self, key: String, pixels: Arc<Vec<u8>>) {
        self.alpha_composite_cache.insert(key.clone(), pixels);
        self.alpha_composite_cache_lru.retain(|cached_key| cached_key != &key);
        self.alpha_composite_cache_lru.push_back(key);
        let mut resident_bytes = self
            .alpha_composite_cache
            .values()
            .map(|pixels| pixels.len() as u64)
            .sum::<u64>();
        while self.alpha_composite_cache.len() > ALPHA_COMPOSITE_CACHE_MAX_ENTRIES
            || resident_bytes > ALPHA_COMPOSITE_CACHE_BUDGET_BYTES
        {
            let Some(oldest) = self.alpha_composite_cache_lru.pop_front() else {
                break;
            };
            if let Some(pixels) = self.alpha_composite_cache.remove(&oldest) {
                resident_bytes = resident_bytes.saturating_sub(pixels.len() as u64);
            }
        }
    }
    pub(crate) fn cached_template(
        &mut self,
        vfs: &Vfs,
        rct_key: &[u8; 1024],
        patch: Option<&PatchBundle>,
        filename: &[u8],
    ) -> Option<Arc<CachedPageTemplate>> {
        let name = sjis_to_string(filename);
        let name_lower = name.to_lowercase();
        if let Some(template) = self.page_cache.get(&name_lower).cloned() {
            self.touch_template(&template);
            return Some(template);
        }
        let template = Arc::new(decode_page_template(vfs, rct_key, patch, filename)?);
        self.page_cache.insert(name_lower, Arc::clone(&template));
        self.page_cache
            .insert(template.resolved_name.to_lowercase(), Arc::clone(&template));
        self.touch_template(&template);
        self.trim_template_cache();
        Some(template)
    }
}
pub(crate) fn decode_page_template(
    vfs: &Vfs,
    rct_key: &[u8; 1024],
    patch: Option<&PatchBundle>,
    filename: &[u8],
) -> Option<CachedPageTemplate> {
    let name = sjis_to_string(filename);
    let template_start = crate::Instant::now();
    eprintln!("[IMAGE-ACCESS] {:?}", name);
    let mut img: Option<MajiroImage> = None;
    let mut last_error: Option<String> = None;
    let mut resolved_name: Option<String> = None;
    let mut template_alpha = false;
    let candidates = resource_candidates(filename);
    let mut any_existing = false;
    for candidate in &candidates {
        let Some(data) = vfs.find(candidate) else {
            continue;
        };
        any_existing = true;
        match decode_candidate_image(&data, candidate, rct_key) {
            Ok((parsed, has_alpha)) => {
                resolved_name = Some(candidate.clone());
                img = Some(parsed);
                template_alpha = has_alpha;
                break;
            }
            Err(error) => {
                eprintln!(
                    "[GFX] candidate {:?} failed to decode: {} (trying next extension)",
                    candidate, error
                );
                last_error = Some(error);
            }
        }
    }
    if resolved_name.is_none() && !any_existing {
        if let Some((mask_name, mask_image)) = derive_png_mask(vfs, &candidates) {
            resolved_name = Some(mask_name);
            img = Some(mask_image);
        }
    }
    let Some(resolved_name) = resolved_name else {
        match last_error {
            Some(error) => eprintln!("[GFX] failed to decode {:?}: {}", name, error),
            None => eprintln!("[GFX] page file not found: {:?}", name),
        }
        return None;
    };
    let mut img = img?;
    if let Some(class_name) = img
        .class_name
        .as_deref()
        .map(|s| s.trim_end_matches('\0').trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        match vfs.find(&class_name) {
            None => {
                eprintln!(
                    "[IMAGE-CLASS] failed image={:?} class={:?} reason=source_not_found",
                    resolved_name, class_name
                )
            }
            Some(source_data) => {
                match parse_majiro_image_with_key(
                    &source_data,
                    Some(&class_name),
                    rct_key,
                ) {
                    Err(error) => {
                        eprintln!(
                            "[IMAGE-CLASS] failed image={:?} class={:?} reason=decode_error error={}",
                            resolved_name, class_name, error
                        )
                    }
                    Ok(
                        source,
                    ) if source.width != img.width || source.height != img.height => {
                        eprintln!(
                            "[IMAGE-CLASS] failed image={:?} class={:?} reason=size_mismatch target={}x{} source={}x{}",
                            resolved_name, class_name, img.width, img.height, source
                            .width, source.height
                        );
                    }
                    Ok(
                        source,
                    ) if source
                        .class_name
                        .as_deref()
                        .is_some_and(|name| !name.is_empty()) => {
                        eprintln!(
                            "[IMAGE-CLASS] failed image={:?} class={:?} reason=nested_class_not_recovered",
                            resolved_name, class_name
                        );
                    }
                    Ok(source) => {
                        let replaced = replace_red_colorkey(
                            &mut img.pixels,
                            &source.pixels,
                        );
                        eprintln!(
                            "[IMAGE-CLASS] applied image={:?} class={:?} replaced={}",
                            resolved_name, class_name, replaced
                        );
                    }
                }
            }
        }
    }
    let presentation = patch
        .and_then(|patch| {
            match patch.presentation_image(&resolved_name, img.width, img.height) {
                Ok(Some(image)) => {
                    eprintln!(
                        "[PATCH] using presentation image {:?} ({}x{} for native {}x{})",
                        resolved_name, image.width, image.height, img.width, img.height
                    );
                    Some(image)
                }
                Ok(None) => None,
                Err(error) => {
                    eprintln!("[PATCH] {error}; using the native image");
                    None
                }
            }
        });
    let pixels = Arc::new(img.pixels);
    let template = CachedPageTemplate {
        resolved_name: resolved_name.clone(),
        page: super::Page {
            width: img.width,
            height: img.height,
            pixels: pixels.clone(),
            presentation_seed: pixels,
            presentation,
            indexed_samples: img.indexed_pixels.take().map(Arc::new),
            indexed_palette: img.indexed_palette.take().map(Arc::new),
            revision: 0,
            alpha_masked: template_alpha,
            draw_mode: 0,
        },
    };
    vm::text_trace!(
        "[PAGE] template {:?} as {:?} ({}x{}) presentation={}", name, resolved_name,
        template.page.width, template.page.height, template.page.presentation.is_some()
    );
    if vm::diag_log_enabled() && template_start.elapsed().as_millis() >= 100 {
        std::eprintln!(
            "[TIMING] page decode {:?} ({}x{}) took {:?}", name, template.page.width,
            template.page.height, template_start.elapsed()
        );
    }
    eprintln!(
        "[GFX] cached page {:?} as {:?} ({}x{})", name, resolved_name, img.width, img
        .height
    );
    Some(template)
}
fn raster_image(decoded: DecodedImage, subtype: &str) -> MajiroImage {
    MajiroImage {
        width: decoded.width,
        height: decoded.height,
        pixels: decoded.pixels,
        indexed_pixels: None,
        indexed_palette: None,
        subtype: subtype.to_string(),
        class_name: None,
    }
}
fn transparency_mask_image(decoded: &DecodedImage) -> MajiroImage {
    let pixel_count = decoded.width as usize * decoded.height as usize;
    let mut samples = Vec::with_capacity(pixel_count);
    let mut pixels = Vec::with_capacity(pixel_count * 4);
    for pixel in decoded.pixels.chunks_exact(4) {
        let value = 255u8.wrapping_sub(pixel[3]);
        samples.push(value);
        pixels.extend_from_slice(&[value, value, value, 255]);
    }
    let palette = (0..=255u8).map(|value| [value, value, value, 255]).collect();
    MajiroImage {
        width: decoded.width,
        height: decoded.height,
        pixels,
        indexed_pixels: Some(samples),
        indexed_palette: Some(palette),
        subtype: "png_mask".to_string(),
        class_name: None,
    }
}
fn decode_candidate_image(
    data: &[u8],
    candidate: &str,
    rct_key: &[u8; 1024],
) -> Result<(MajiroImage, bool), String> {
    let suffix = candidate
        .len()
        .checked_sub(4)
        .and_then(|start| candidate.get(start..))
        .map(str::to_ascii_lowercase);
    match suffix.as_deref() {
        Some(".png") => {
            let decoded = image_files::decode_png(data)?;
            let has_alpha = decoded.has_alpha;
            Ok((raster_image(decoded, "PNG"), has_alpha))
        }
        Some(".bmp") => {
            let decoded = image_files::decode_bmp(data)?;
            let has_alpha = decoded.has_alpha;
            Ok((raster_image(decoded, "BMP"), has_alpha))
        }
        _ => parse_majiro_image_with_key(data, Some(candidate), rct_key)
            .map(|image| (image, false))
            .map_err(|error| error.to_string()),
    }
}
fn derive_png_mask(vfs: &Vfs, candidates: &[String]) -> Option<(String, MajiroImage)> {
    for candidate in candidates {
        let stem = image_name_stem(candidate);
        let Some(base) = stem.strip_suffix('_') else {
            continue;
        };
        let png = format!("{base}.png");
        let Some(data) = vfs.find(&png) else {
            continue;
        };
        let decoded = match image_files::decode_png(&data) {
            Ok(decoded) => decoded,
            Err(error) => {
                eprintln!(
                    "[GFX] failed to decode PNG transparency source {:?}: {}", png, error
                );
                return None;
            }
        };
        if !decoded.has_alpha {
            eprintln!(
                "[GFX] PNG has no transparency mask: {:?} (requested {:?})", png,
                candidate
            );
            return None;
        }
        let mask_name = format!("{stem}.rc8");
        eprintln!("[GFX] derived PNG transparency mask {:?} from {:?}", mask_name, png);
        return Some((mask_name, transparency_mask_image(&decoded)));
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::image_files::{build_bmp24, encode_test_png};
    const KEY: [u8; 1024] = [0u8; 1024];
    fn decode(entries: Vec<(&str, Vec<u8>)>, request: &[u8]) -> Option<CachedPageTemplate> {
        let vfs = Vfs::from_memory(
            entries
                .into_iter()
                .map(|(name, data)| (name.to_string(), data))
                .collect(),
        )
        .expect("memory vfs");
        decode_page_template(&vfs, &KEY, None, request)
    }
    fn build_rc8(width: u32, height: u32, sample: u8) -> Vec<u8> {
        let mut data = vec![0u8; 0x314];
        data[0..4].copy_from_slice(&[0x98, 0x5A, 0x92, 0x9A]);
        data[4..8].copy_from_slice(b"8_00");
        data[8..12].copy_from_slice(&width.to_le_bytes());
        data[12..16].copy_from_slice(&height.to_le_bytes());
        data[16..20].copy_from_slice(&1u32.to_le_bytes());
        data.push(sample);
        data
    }
    #[test]
    fn image_page_template_png_candidates_and_alpha() {
        let png = encode_test_png(
            2,
            1,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            &[1, 2, 3, 0, 4, 5, 6, 200],
            None,
            None,
        );
        let template = decode(
            vec![("gfx/pic.png", png.clone())],
            b"gfx/pic.rct",
        )
        .unwrap();
        assert_eq!(template.resolved_name, "gfx/pic.png");
        assert!(template.page.alpha_masked);
        assert_eq!(*template.page.pixels, vec![1, 2, 3, 0, 4, 5, 6, 200]);
        assert!(template.page.indexed_samples.is_none());
        let bmp = build_bmp24(2, 1, &[[10, 20, 30], [40, 50, 60]]);
        let template = decode(
            vec![("gfx/pic.png", png), ("gfx/pic.bmp", bmp)],
            b"gfx/pic.rc8",
        )
        .unwrap();
        assert_eq!(template.resolved_name, "gfx/pic.png");
        let template = decode(
            vec![
                ("gfx/only.bmp", build_bmp24(2, 1, &[[10, 20, 30], [40, 50, 60]])),
                ("gfx/only.rct", vec![0; 20]),
            ],
            b"gfx/only.png",
        )
        .unwrap();
        assert_eq!(template.resolved_name, "gfx/only.bmp");
        assert!(!template.page.alpha_masked);
        assert_eq!(*template.page.pixels, vec![10, 20, 30, 255, 40, 50, 60, 255]);
        assert!(template.page.indexed_samples.is_none());
    }
    #[test]
    fn image_page_template_derived_png_mask() {
        let png = encode_test_png(
            1,
            3,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            &[10, 20, 30, 0, 40, 50, 60, 64, 70, 80, 90, 255],
            None,
            None,
        );
        for request in [&b"button_.rc8"[..], &b"button_"[..], &b"button_.png"[..]] {
            let template = decode(vec![("button.png", png.clone())], request).unwrap();
            assert_eq!(template.resolved_name, "button_.rc8");
            assert!(!template.page.alpha_masked);
            assert_eq!((template.page.width, template.page.height), (1, 3));
            assert_eq!(
                template.page.indexed_samples.as_deref().unwrap(),
                &[255, 191, 0]
            );
            let palette = template.page.indexed_palette.as_deref().unwrap();
            assert_eq!(palette.len(), 256);
            assert_eq!(palette[0], [0, 0, 0, 255]);
            assert_eq!(palette[191], [191, 191, 191, 255]);
            assert_eq!(
                *template.page.pixels,
                vec![
                    255, 255, 255, 255, 191, 191, 191, 255, 0, 0, 0, 255
                ]
            );
        }
    }
    #[test]
    fn image_page_template_real_mask_wins_and_opaque_png_rejected() {
        let png = encode_test_png(
            1,
            3,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            &[10, 20, 30, 0, 40, 50, 60, 64, 70, 80, 90, 255],
            None,
            None,
        );
        let template = decode(
            vec![
                ("button_.rc8", build_rc8(1, 1, 7)),
                ("button.png", png.clone()),
            ],
            b"button_",
        )
        .unwrap();
        assert_eq!(template.resolved_name, "button_.rc8");
        assert_eq!((template.page.width, template.page.height), (1, 1));
        assert_eq!(template.page.indexed_samples.as_deref().unwrap(), &[7]);
        let opaque = encode_test_png(
            1,
            1,
            png::ColorType::Rgb,
            png::BitDepth::Eight,
            &[1, 2, 3],
            None,
            None,
        );
        assert!(decode(vec![("solid.png", opaque)], b"solid_.rc8").is_none());
    }
}
