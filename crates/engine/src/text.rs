use std::collections::HashMap;
use std::path::{Path, PathBuf};
use fontdue::{Font, FontSettings};
use vm::host::TextRenderAction;
use vm::text::{tokenize, ControlCode, ControlCodeKind, TextToken};
#[derive(Debug, Clone, Copy, Default)]
pub struct FontoutBox {
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub alignment: Option<i32>,
}
pub struct TextRenderResult {
    pub changed: bool,
    pub action: TextRenderAction,
    pub presentation: Option<PresentationText>,
    pub console_rect: Option<[i32; 4]>,
}
pub struct PresentationText {
    pub physical_x: i32,
    pub physical_y: i32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}
#[derive(Debug, Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
struct FontStyle {
    size: i32,
    width: i32,
    line_height: i32,
    flags: i32,
    foreground: u32,
    background: i32,
    face: Vec<u8>,
}
impl Default for FontStyle {
    // Emulator fontout fresh node: MS Gothic, 20px, half-width 10, step 25.
    fn default() -> Self {
        Self {
            size: 20,
            width: 10,
            line_height: 25,
            flags: 0,
            foreground: 0x00FF_FFFF,
            background: -1,
            face: vec![
                0x82, 0x6C, 0x82, 0x72, 0x20, 0x83, 0x53, 0x83, 0x56, 0x83, 0x62, 0x83,
                0x4E,
            ],
        }
    }
}
impl FontStyle {
    // Emulator console initial spec `{'',24,12,38}` with shadow 0 (black drop).
    fn console_default() -> Self {
        Self {
            size: 24,
            width: 12,
            line_height: 38,
            flags: 0,
            foreground: 0x00FF_FFFF,
            background: 0,
            face: Vec::new(),
        }
    }
    fn set_dialog_font(
        &mut self,
        size: i32,
        width: i32,
        line_height: i32,
        flags: i32,
        face: &[u8],
        legacy: bool,
    ) {
        let height = if legacy && size == -1 { 20 } else { size };
        let size = if legacy || height != -1 { height } else { self.size };
        if size != -1 {
            self.size = size;
        }
        let effective_size = self.size;
        self.width = if width == -1 {
            trunc_i32(i64::from(effective_size) / 2).max(1)
        } else if width >= 0 {
            width
        } else {
            self.width
        };
        if legacy {
            if line_height == -1 {
                self.line_height = trunc_i32(i64::from(size) * 5 / 4);
            } else {
                self.line_height = line_height;
            }
            self.flags = if flags == -1 { 0 } else { flags };
        } else {
            if line_height != -1 {
                self.line_height = line_height;
            }
            if flags != -1 {
                self.flags = flags;
            }
        }
        let face = c_bytes(face);
        if !face.is_empty() {
            self.face = face.to_vec();
        }
    }
    fn set_fontout_style(
        &mut self,
        size: i32,
        width: i32,
        line_height: i32,
        flags: i32,
        face: &[u8],
        legacy: bool,
    ) {
        self.face = c_bytes(face).to_vec();
        self.size = size;
        if legacy {
            self.width = if width == -1 {
                trunc_i32(i64::from(size) / 2)
            } else {
                width
            };
            self.line_height = if line_height == -1 {
                trunc_i32(i64::from(size.wrapping_mul(5)) / 4)
            } else {
                line_height
            };
            self.flags = flags;
        } else {
            if width != -1 {
                self.width = width;
            }
            if line_height != -1 {
                self.line_height = line_height;
            }
            self.flags = flags;
        }
    }
    fn effective_line_height(&self) -> i32 {
        if self.line_height > 0 {
            self.line_height
        } else {
            ((self.size.max(1) as f32) * 1.25).ceil() as i32
        }
    }
    fn is_mingcho(&self) -> bool {
        let (face, _, _) = encoding_rs::SHIFT_JIS.decode(&self.face);
        face.contains("明朝")
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontScript {
    /// 原文（CP932）优先使用内置日文字体（JP），缺字时回退 SC。
    Japanese,
    /// 译文（运行时 UTF-8）优先使用内置简体中文字体（SC），缺字时回退 JP。
    SimplifiedChinese,
}
#[derive(Clone, Copy)]
struct PendingGlyph {
    ch: char,
    x: i32,
    y: i32,
    size: f32,
    horizontal_scale: f32,
    vertical_scale: f32,
    advance: i32,
    foreground: u32,
    background: i32,
    pseudo_bold: bool,
    page_index: u32,
    script: FontScript,
}
#[derive(Clone)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct DialogSnapshot {
    target_page: u32,
    base_x: i32,
    base_y: i32,
    box_width: i32,
    box_height: i32,
    x: i32,
    y: i32,
    style: FontStyle,
}
impl DialogSnapshot {
    pub(crate) fn follows(&self, previous: &Self) -> bool {
        (self.y, self.x) > (previous.y, previous.x)
    }
}
struct DialogueState {
    target_page: u32,
    base_x: i32,
    base_y: i32,
    box_width: i32,
    box_height: i32,
    x: i32,
    y: i32,
    style: FontStyle,
    saved: Option<DialogSnapshot>,
    pending: Vec<PendingGlyph>,
    clear_before_render: bool,
    last_ink_bounds: Option<(i32, i32, i32, i32)>,
    visible_bounds: Option<(i32, i32, i32, i32)>,
    layout_page: u32,
    awaiting_page_clear: bool,
    final_cursor: Option<(i32, i32)>,
}
impl Default for DialogueState {
    fn default() -> Self {
        Self {
            target_page: 0,
            base_x: 70,
            base_y: 400,
            box_width: 640,
            box_height: 480,
            x: 70,
            y: 400,
            style: FontStyle::console_default(),
            saved: None,
            pending: Vec::new(),
            clear_before_render: false,
            last_ink_bounds: None,
            visible_bounds: None,
            layout_page: 0,
            awaiting_page_clear: false,
            final_cursor: None,
        }
    }
}
impl DialogueState {
    fn snapshot(&self) -> DialogSnapshot {
        DialogSnapshot {
            target_page: self.target_page,
            base_x: self.base_x,
            base_y: self.base_y,
            box_width: self.box_width,
            box_height: self.box_height,
            x: self.x,
            y: self.y,
            style: self.style.clone(),
        }
    }
    fn restore(&mut self, snapshot: DialogSnapshot) {
        self.target_page = snapshot.target_page;
        self.base_x = snapshot.base_x;
        self.base_y = snapshot.base_y;
        self.box_width = snapshot.box_width;
        self.box_height = snapshot.box_height;
        self.x = snapshot.x;
        self.y = snapshot.y;
        self.style = snapshot.style;
    }
    fn overflow_limit(&self) -> i32 {
        self.base_y
            .saturating_add(self.box_height)
            .saturating_sub(self.style.size.max(1))
    }
    fn newline(&mut self) {
        self.x = self.base_x;
        self.y = self.y.saturating_add(self.style.effective_line_height());
        if self.box_height > 0 && self.y > self.overflow_limit() {
            self.layout_page = self.layout_page.saturating_add(1);
            self.x = self.base_x;
            self.y = self.base_y;
        }
    }
    fn check_chunk_overflow(&mut self) {
        if self.box_height > 0 && self.y > self.overflow_limit() && self.y != self.base_y {
            self.layout_page = self.layout_page.saturating_add(1);
            self.x = self.base_x;
            self.y = self.base_y;
        }
    }
}
#[derive(Clone)]
struct FontoutState {
    page: u32,
    x: i32,
    y: i32,
    style: FontStyle,
}
impl Default for FontoutState {
    fn default() -> Self {
        Self {
            page: 0,
            x: 0,
            y: 0,
            style: FontStyle::default(),
        }
    }
}
#[derive(Clone)]
struct RasterGlyph {
    width: usize,
    height: usize,
    xmin: i32,
    ymin: i32,
    mask: Vec<u8>,
}
pub type TextTraceState = (
    bool,
    Option<(i32, i32, i32, i32)>,
    Option<(i32, i32, i32, i32)>,
    usize,
    (i32, i32),
);
struct LazyFont {
    path: Option<PathBuf>,
    font: std::sync::OnceLock<Option<Font>>,
    #[cfg(test)]
    attempts: std::sync::atomic::AtomicUsize,
}
impl LazyFont {
    fn loaded(font: Font) -> Self {
        let cell = std::sync::OnceLock::new();
        let _ = cell.set(Some(font));
        Self {
            path: None,
            font: cell,
            #[cfg(test)]
            attempts: std::sync::atomic::AtomicUsize::new(1),
        }
    }
    fn pending(path: PathBuf) -> Self {
        Self {
            path: Some(path),
            font: std::sync::OnceLock::new(),
            #[cfg(test)]
            attempts: std::sync::atomic::AtomicUsize::new(0),
        }
    }
    fn get(&self) -> Option<&Font> {
        self.font
            .get_or_init(|| {
                #[cfg(test)]
                self.attempts
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let path = self.path.as_ref()?;
                let started = std::time::Instant::now();
                let bytes = match std::fs::read(path) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        eprintln!(
                            "[FONT] lazy load failed {}: {}",
                            path.display(),
                            error
                        );
                        return None;
                    }
                };
                match Font::from_bytes(bytes, FontSettings::default()) {
                    Ok(font) => {
                        eprintln!(
                            "[FONT] lazy-loaded {} in {}ms",
                            path.display(),
                            started.elapsed().as_millis()
                        );
                        Some(font)
                    }
                    Err(error) => {
                        eprintln!(
                            "[FONT] lazy load failed {}: {}",
                            path.display(),
                            error
                        );
                        None
                    }
                }
            })
            .as_ref()
    }
    #[cfg(test)]
    fn is_loaded(&self) -> bool {
        self.font.get().is_some()
    }
    #[cfg(test)]
    fn load_attempts(&self) -> usize {
        self.attempts.load(std::sync::atomic::Ordering::Relaxed)
    }
}
pub struct TextRenderer {
    fonts: Vec<LazyFont>,
    sc_font_index: Option<usize>,
    jp_font_index: Option<usize>,
    font_source: Option<PathBuf>,
    dialogue: DialogueState,
    fontout: HashMap<u32, Vec<FontoutState>>,
    legacy_font_defaults: bool,
    font_bold: bool,
    default_pseudo_bold: bool,
    font_anti: bool,
    glyph_cache: HashMap<GlyphRasterKey, std::sync::Arc<RasterGlyph>>,
    /// 字符替换型汉化的还原表；只影响绘制与排版，不改动任何脚本字节。
    char_restore: Option<crate::char_restore::CharRestore>,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphRasterKey {
    font: usize,
    ch: char,
    size: u32,
    horizontal_scale: u32,
    vertical_scale: u32,
    raster_scale: u32,
    anti: bool,
    dilate: bool,
}
const GLYPH_CACHE_CAP: usize = 2048;
impl TextRenderer {
    pub fn disabled() -> Self {
        Self::from_fonts(Vec::new(), None)
    }
    pub fn load(requested: Option<&Path>) -> Result<Self, String> {
        Self::load_with_fallbacks(requested, &[])
    }
    /// Loads fonts in priority order: user/patch fonts first, then the requested
    /// (game/CLI) font, then a best-effort system fallback.
    pub fn load_with_fallbacks(
        requested: Option<&Path>,
        fallbacks: &[PathBuf],
    ) -> Result<Self, String> {
        let game = requested.and_then(|path| resolve_font_path(Some(path)));
        let paths = merge_font_paths(fallbacks, game, resolve_font_path(None));
        if paths.is_empty() {
            return Err(
                requested.map_or_else(
                    || {
                        "no usable CJK system font found; pass --font <TTF/TTC>"
                            .to_string()
                    },
                    |path| format!("font file does not exist: {}", path.display()),
                ),
            );
        }
        let primary = paths[0].clone();
        let mut fonts = Vec::with_capacity(paths.len());
        for path in &paths {
            let bytes = std::fs::read(path)
                .map_err(|e| format!("failed to read font {}: {e}", path.display()))?;
            fonts.push(LazyFont::loaded(
                Font::from_bytes(bytes, FontSettings::default())
                    .map_err(|e| format!("failed to parse font {}: {e}", path.display()))?,
            ));
        }
        Ok(Self::from_lazy_fonts(fonts, Some(primary)))
    }
    /// 加载带内置双脚本字体（SC 与 JP）的字体链：
    /// 补丁/用户/游戏自带字体始终优先；启动时仅立即解析当前 `initial_script` 对应的主内置字体，
    /// 另一套内置字体与系统兜底字体按需懒加载（首次缺字或遇到对应来源文字时解析，失败只记录一次）。
    pub fn load_with_script_fonts(
        sc_font: Option<&Path>,
        jp_font: Option<&Path>,
        initial_script: FontScript,
        fallbacks: &[PathBuf],
    ) -> Result<Self, String> {
        let mut paths = Vec::new();
        let mut push_unique = |path: PathBuf| -> usize {
            if let Some(pos) = paths.iter().position(|existing| existing == &path) {
                pos
            } else {
                let idx = paths.len();
                paths.push(path);
                idx
            }
        };
        let mut priority_end = 0usize;
        for fallback in fallbacks {
            if let Some(resolved) = resolve_font_path(Some(fallback)) {
                let idx = push_unique(resolved);
                priority_end = priority_end.max(idx + 1);
            }
        }
        let sc_font_index = sc_font
            .and_then(|path| resolve_font_path(Some(path)))
            .map(&mut push_unique);
        let jp_font_index = jp_font
            .and_then(|path| resolve_font_path(Some(path)))
            .map(&mut push_unique);
        if let Some(system) = resolve_font_path(None) {
            push_unique(system);
        }
        if paths.is_empty() {
            return Err(
                sc_font.or(jp_font).map_or_else(
                    || {
                        "no usable CJK system font found; pass --font <TTF/TTC>"
                            .to_string()
                    },
                    |path| format!("font file does not exist: {}", path.display()),
                ),
            );
        }
        let eager_bundled = match initial_script {
            FontScript::Japanese => jp_font_index.or(sc_font_index),
            FontScript::SimplifiedChinese => sc_font_index.or(jp_font_index),
        };
        let primary = eager_bundled
            .and_then(|idx| paths.get(idx))
            .cloned()
            .unwrap_or_else(|| paths[0].clone());
        let mut fonts = Vec::with_capacity(paths.len());
        for (idx, path) in paths.iter().enumerate() {
            let should_load_now = idx < priority_end
                || eager_bundled == Some(idx)
                || (priority_end == 0 && eager_bundled.is_none() && idx == 0);
            if should_load_now {
                let bytes = std::fs::read(path)
                    .map_err(|e| format!("failed to read font {}: {e}", path.display()))?;
                fonts.push(LazyFont::loaded(
                    Font::from_bytes(bytes, FontSettings::default())
                        .map_err(|e| format!("failed to parse font {}: {e}", path.display()))?,
                ));
            } else {
                fonts.push(LazyFont::pending(path.clone()));
            }
        }
        let mut renderer = Self::from_lazy_fonts(fonts, Some(primary));
        renderer.set_script_font_indices(sc_font_index, jp_font_index);
        Ok(renderer)
    }
    pub fn set_script_font_indices(&mut self, sc: Option<usize>, jp: Option<usize>) {
        self.sc_font_index = sc.filter(|&idx| idx < self.fonts.len());
        self.jp_font_index = jp.filter(|&idx| idx < self.fonts.len());
        self.glyph_cache.clear();
    }
    /// Loads ordered font bytes without a designated fallback: entries are
    /// looked up from first to last. With `system_fallback` a best-effort system
    /// font is appended after all supplied fonts.
    pub fn from_ordered_font_bytes(
        font_bytes: Vec<Vec<u8>>,
        system_fallback: bool,
    ) -> Result<Self, String> {
        let mut fonts = Vec::with_capacity(font_bytes.len() + 1);
        for (index, bytes) in font_bytes.into_iter().enumerate() {
            let font = Font::from_bytes(bytes, FontSettings::default()).map_err(|e| {
                if index == 0 {
                    format!("failed to parse primary font: {e}")
                } else {
                    format!("failed to parse fallback font {}: {e}", index - 1)
                }
            })?;
            fonts.push(font);
        }
        if system_fallback {
            if let Some(path) = resolve_font_path(None) {
                if let Ok(bytes) = std::fs::read(&path) {
                    if let Ok(font) = Font::from_bytes(bytes, FontSettings::default()) {
                        fonts.push(font);
                    }
                }
            }
        }
        Ok(Self::from_fonts(fonts, None))
    }
    pub fn from_font_bytes(
        primary: Vec<u8>,
        fallbacks: Vec<Vec<u8>>,
    ) -> Result<Self, String> {
        let mut bytes_list = Vec::with_capacity(1 + fallbacks.len());
        bytes_list.push(primary);
        bytes_list.extend(fallbacks);
        Self::from_ordered_font_bytes(bytes_list, false)
    }
    pub fn prepend_font_bytes(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        let font = Font::from_bytes(bytes, FontSettings::default())
            .map_err(|error| format!("failed to parse font: {error}"))?;
        self.fonts.insert(0, LazyFont::loaded(font));
        if let Some(idx) = &mut self.sc_font_index {
            *idx += 1;
        }
        if let Some(idx) = &mut self.jp_font_index {
            *idx += 1;
        }
        self.glyph_cache.clear();
        Ok(())
    }
    fn from_fonts(fonts: Vec<Font>, font_source: Option<PathBuf>) -> Self {
        Self::from_lazy_fonts(fonts.into_iter().map(LazyFont::loaded).collect(), font_source)
    }
    fn from_lazy_fonts(fonts: Vec<LazyFont>, font_source: Option<PathBuf>) -> Self {
        Self {
            fonts,
            sc_font_index: None,
            jp_font_index: None,
            font_source,
            dialogue: DialogueState::default(),
            fontout: HashMap::new(),
            legacy_font_defaults: true,
            font_bold: crate::diag::env_knob_bool("OSTB_FONT_BOLD", false),
            default_pseudo_bold: false,
            font_anti: crate::diag::env_knob_bool("OSTB_FONT_ANTI", true),
            glyph_cache: HashMap::new(),
            char_restore: None,
        }
    }
    pub fn set_legacy_font_defaults(&mut self, legacy: bool) {
        self.legacy_font_defaults = legacy;
    }
    pub fn set_char_restore(&mut self, restore: crate::char_restore::CharRestore) {
        self.char_restore = Some(restore);
    }
    pub(crate) fn has_char_restore(&self) -> bool {
        self.char_restore.is_some()
    }
    pub(crate) fn restore_chars(&self, text: &str) -> Option<String> {
        self.char_restore.as_ref()?.restore(text)
    }
    pub fn set_font_weight(&mut self, weight: u16) {
        self.set_default_pseudo_bold(crate::fontpatch::weight_is_bold(weight));
    }
    pub fn set_default_pseudo_bold(&mut self, bold: bool) {
        if self.default_pseudo_bold != bold {
            self.default_pseudo_bold = bold;
            self.glyph_cache.clear();
        }
    }
    #[cfg(test)]
    pub(crate) fn default_pseudo_bold(&self) -> bool {
        self.default_pseudo_bold
    }
    #[cfg(test)]
    pub(crate) fn font_count(&self) -> usize {
        self.fonts.len()
    }
    pub fn font_source(&self) -> Option<&Path> {
        self.font_source.as_deref()
    }
    pub fn font_size(&self) -> i32 {
        self.dialogue.style.size
    }
    pub fn line_height(&self) -> i32 {
        self.dialogue.style.effective_line_height()
    }
    pub fn target_page(&self) -> u32 {
        self.dialogue.target_page
    }
    pub fn cursor(&self) -> (i32, i32) {
        (self.dialogue.x, self.dialogue.y)
    }
    pub fn last_ink_bounds(&self) -> Option<(i32, i32, i32, i32)> {
        self.dialogue.last_ink_bounds
    }
    pub(crate) fn pending_dialogue(&self) -> Option<(String, DialogSnapshot, [i32; 4])> {
        let d = &self.dialogue;
        let first = d.pending.first().filter(|g| g.page_index == 0)?;
        let text = d.pending.iter().take_while(|g| g.page_index == 0).map(|g| g.ch).collect();
        let mut layout = d.snapshot();
        layout.x = first.x;
        layout.y = first.y;
        Some((text, layout, [d.base_x, d.base_y, d.box_width, d.box_height]))
    }

    /// Render plain Unicode against a temporary console. No VM tokens or controls.
    pub(crate) fn paint_translation(&mut self, layout: &DialogSnapshot, offset: [i32; 2],
        text: &str, width: u32, height: u32, pixels: &mut [u8]) {
        let original = std::mem::take(&mut self.dialogue);
        let d = &mut self.dialogue;
        d.restore(layout.clone());
        d.base_x = d.base_x.saturating_add(offset[0]);
        d.base_y = d.base_y.saturating_add(offset[1]);
        d.x = d.x.saturating_add(offset[0]);
        d.y = d.y.saturating_add(offset[1]);
        self.push_text_with_script(text, FontScript::SimplifiedChinese);
        let glyphs = std::mem::take(&mut self.dialogue.pending);
        let end = glyphs.partition_point(|g| g.page_index == 0);
        self.render_glyphs(&glyphs[..end], width, height, pixels);
        self.dialogue = original;
    }

    pub fn trace_state(&self) -> TextTraceState {
        (
            self.dialogue.clear_before_render,
            self.dialogue.last_ink_bounds,
            self.dialogue.visible_bounds,
            self.dialogue.pending.len(),
            (self.dialogue.x, self.dialogue.y),
        )
    }
    pub fn configure(
        &mut self,
        page: u32,
        base_x: i32,
        base_y: i32,
        box_width: i32,
        box_height: i32,
    ) {
        self.dialogue.target_page = page;
        self.dialogue.base_x = base_x;
        self.dialogue.base_y = base_y;
        self.dialogue.box_width = box_width;
        self.dialogue.box_height = box_height;
        self.dialogue.x = base_x;
        self.dialogue.y = base_y;
    }
    pub fn set_font(
        &mut self,
        size: i32,
        width: i32,
        line_height: i32,
        flags: i32,
        face: &[u8],
    ) {
        self.dialogue.style.set_dialog_font(
            size,
            width,
            line_height,
            flags,
            face,
            self.legacy_font_defaults,
        );
    }
    pub fn set_colors(&mut self, foreground: u32, background: i32) {
        self.dialogue.style.foreground = foreground;
        self.dialogue.style.background = background;
    }
    pub fn set_position(&mut self, x: i32, y: i32) {
        self.dialogue.x = x;
        self.dialogue.y = y;
    }
    pub fn consume_line(&mut self, bytes: &[u8]) -> String {
        let tokens = tokenize(bytes);
        let mut readable = String::new();
        for token in tokens {
            match token {
                TextToken::Text(raw) => {
                    let raw = transform_inline_bytes(c_bytes(&raw));
                    let (decoded, _, _) = encoding_rs::SHIFT_JIS.decode(&raw);
                    readable.push_str(&decoded);
                    self.push_text_with_script(&decoded, FontScript::Japanese);
                }
                TextToken::Control(control) => self.consume_control(&control),
            }
        }
        readable
    }
    pub fn consume_localized_line(
        &mut self,
        tokens: &[crate::patch::LocalizedToken],
    ) -> String {
        let mut readable = String::new();
        for token in tokens {
            match token {
                crate::patch::LocalizedToken::Text(text) => {
                    readable.push_str(text);
                    self.push_text_with_script(text, FontScript::SimplifiedChinese);
                }
                crate::patch::LocalizedToken::Control(control) => {
                    self.consume_control(control);
                }
            }
        }
        readable
    }
    fn push_text_with_script(&mut self, text: &str, script: FontScript) {
        let restored = self.restore_chars(text);
        let (text, script) = match restored.as_deref() {
            Some(text) => (text, FontScript::SimplifiedChinese),
            None => (text, script),
        };
        if text.is_empty() {
            return;
        }
        self.dialogue.check_chunk_overflow();
        for ch in text.chars() {
            if ch == '\n' || ch == '\r' {
                self.dialogue.newline();
                continue;
            }
            let style = self.dialogue.style.clone();
            let advance = console_cell_advance(ch, &style.width);
            if self.dialogue.x > self.dialogue.base_x
                && self.dialogue.x.saturating_add(advance)
                    > self.dialogue.base_x.saturating_add(self.dialogue.box_width)
            {
                self.dialogue.newline();
            }
            let size = style.size.max(1) as f32;
            let horizontal_scale = self.console_horizontal_scale(ch, size, advance, script);
            self.dialogue
                .pending
                .push(PendingGlyph {
                    ch,
                    x: self.dialogue.x,
                    y: self.dialogue.y,
                    size,
                    horizontal_scale,
                    vertical_scale: 1.0,
                    advance,
                    foreground: style.foreground,
                    background: style.background,
                    pseudo_bold: style.is_mingcho(),
                    page_index: self.dialogue.layout_page,
                    script,
                });
            self.dialogue.x = self.dialogue.x.saturating_add(advance);
        }
        if self.dialogue.layout_page != 0 {
            self.dialogue.final_cursor = Some((self.dialogue.x, self.dialogue.y));
        }
    }
    fn console_horizontal_scale(
        &self,
        ch: char,
        size: f32,
        advance: i32,
        script: FontScript,
    ) -> f32 {
        let measured = self.metric_advance_width(ch, size, script);
        if measured > 0.0 {
            (advance as f32 / measured).clamp(0.05, 16.0)
        } else {
            1.0
        }
    }
    fn metric_advance_width(&self, ch: char, size: f32, script: FontScript) -> f32 {
        self.font_for_script(ch, script)
            .map(|font| font.metrics(ch, size).advance_width)
            .unwrap_or(0.0)
    }
    fn font_for_script(&self, ch: char, script: FontScript) -> Option<&Font> {
        self.font_index_for(ch, script)
            .and_then(|index| self.fonts.get(index))
            .and_then(LazyFont::get)
    }
    #[cfg(test)]
    fn font_index(&self, ch: char) -> Option<usize> {
        self.font_index_for(ch, FontScript::SimplifiedChinese)
    }
    fn font_index_for(&self, ch: char, script: FontScript) -> Option<usize> {
        if self.fonts.is_empty() {
            return None;
        }
        let has_glyph = |index: usize| {
            self.fonts[index]
                .get()
                .is_some_and(|font| font.lookup_glyph_index(ch) != 0)
        };
        if let (Some(sc_idx), Some(jp_idx)) = (self.sc_font_index, self.jp_font_index) {
            let bundled_start = sc_idx.min(jp_idx);
            for index in 0..bundled_start {
                if has_glyph(index) {
                    return Some(index);
                }
            }
            let (primary, secondary) = match script {
                FontScript::Japanese => (jp_idx, sc_idx),
                FontScript::SimplifiedChinese => (sc_idx, jp_idx),
            };
            if has_glyph(primary) {
                return Some(primary);
            }
            if has_glyph(secondary) {
                return Some(secondary);
            }
            for index in (sc_idx.max(jp_idx) + 1)..self.fonts.len() {
                if has_glyph(index) {
                    return Some(index);
                }
            }
            if self.fonts[primary].get().is_some() {
                return Some(primary);
            }
            if self.fonts[secondary].get().is_some() {
                return Some(secondary);
            }
            return self.fonts.iter().position(|slot| slot.get().is_some());
        }
        (0..self.fonts.len())
            .find(|&index| has_glyph(index))
            .or_else(|| self.fonts.iter().position(|slot| slot.get().is_some()))
    }
    fn dilate_for(&self, glyph: &PendingGlyph) -> bool {
        self.font_bold || self.default_pseudo_bold || glyph.pseudo_bold
    }
    fn cached_raster(
        &mut self,
        font_index: usize,
        glyph: &PendingGlyph,
        raster_scale: f32,
    ) -> std::sync::Arc<RasterGlyph> {
        let dilate = self.dilate_for(glyph);
        let key = GlyphRasterKey {
            font: font_index,
            ch: glyph.ch,
            size: glyph.size.to_bits(),
            horizontal_scale: glyph.horizontal_scale.to_bits(),
            vertical_scale: glyph.vertical_scale.to_bits(),
            raster_scale: raster_scale.to_bits(),
            anti: self.font_anti,
            dilate,
        };
        if let Some(raster) = self.glyph_cache.get(&key) {
            return std::sync::Arc::clone(raster);
        }
        let Some(font) = self.fonts[font_index].get() else {
            return std::sync::Arc::new(RasterGlyph {
                width: 0,
                height: 0,
                xmin: 0,
                ymin: 0,
                mask: Vec::new(),
            });
        };
        let mut raster = if raster_scale == 1.0 {
            raster_glyph(font, *glyph, self.font_anti)
        } else {
            raster_glyph_scaled(font, *glyph, self.font_anti, raster_scale)
        };
        if dilate {
            dilate_mask(&mut raster.mask, raster.width, raster.height);
        }
        let raster = std::sync::Arc::new(raster);
        if self.glyph_cache.len() >= GLYPH_CACHE_CAP {
            self.glyph_cache.clear();
        }
        self.glyph_cache.insert(key, std::sync::Arc::clone(&raster));
        raster
    }
    pub fn consume_control(&mut self, control: &ControlCode) {
        match control.kind {
            ControlCodeKind::Newline | ControlCodeKind::NewlineRelative => {
                self.dialogue.newline()
            }
            ControlCodeKind::Wait => {
                self.dialogue.clear_before_render = false;
                self.dialogue.x = self.dialogue.base_x;
                self.dialogue.y = self.dialogue.base_y;
                self.dialogue.saved = None;
            }
            ControlCodeKind::PageClear => {
                self.dialogue.clear_before_render = false;
            }
            ControlCodeKind::PagePause => {
                self.dialogue.clear_before_render = true;
            }
            ControlCodeKind::Color => {
                if let Some((foreground, background)) = control.colors() {
                    self.set_colors(foreground, background as i32);
                }
            }
            ControlCodeKind::Font => {
                if let Some((size, width, line_height, flags, face)) = control.font() {
                    self.set_font(
                        size.map(|v| v as i32).unwrap_or(-1),
                        width.map(|v| v as i32).unwrap_or(-1),
                        line_height.map(|v| v as i32).unwrap_or(-1),
                        flags.map(|v| v as i32).unwrap_or(-1),
                        face,
                    );
                }
            }
            ControlCodeKind::Position => {
                if let Some((x, y)) = control.position() {
                    self.set_position(x, y);
                }
            }
            ControlCodeKind::OffsetSave => {
                if let Some((x, y)) = control.position() {
                    self.dialogue.saved = Some(self.dialogue.snapshot());
                    self.dialogue.x = self.dialogue.x.saturating_add(x);
                    self.dialogue.y = self.dialogue.y.saturating_add(y);
                }
            }
            ControlCodeKind::Restore => {
                if let Some(snapshot) = self.dialogue.saved.take() {
                    self.dialogue.restore(snapshot);
                }
            }
            ControlCodeKind::Speed
            | ControlCodeKind::Delay
            | ControlCodeKind::Voice
            | ControlCodeKind::ExecScript
            | ControlCodeKind::Continue
            | ControlCodeKind::Graphics => {}
        }
    }
    pub fn render_pending(
        &mut self,
        width: u32,
        height: u32,
        pixels: &mut [u8],
    ) -> TextRenderResult {
        self.render_pending_scaled(width, height, pixels, 1)
    }
    pub fn render_pending_scaled(
        &mut self,
        width: u32,
        height: u32,
        pixels: &mut [u8],
        presentation_scale: u32,
    ) -> TextRenderResult {
        if self.dialogue.awaiting_page_clear {
            for glyph in &mut self.dialogue.pending {
                glyph.page_index = glyph.page_index.saturating_sub(1);
            }
            self.dialogue.layout_page = self.dialogue.layout_page.saturating_sub(1);
            self.dialogue.awaiting_page_clear = false;
            return TextRenderResult {
                changed: false,
                action: TextRenderAction::PageOverflow,
                presentation: None,
                console_rect: None,
            };
        }
        if self.dialogue.pending.first().is_some_and(|glyph| glyph.page_index > 0) {
            for glyph in &mut self.dialogue.pending {
                glyph.page_index = glyph.page_index.saturating_sub(1);
            }
            self.dialogue.layout_page = self.dialogue.layout_page.saturating_sub(1);
            return TextRenderResult {
                changed: false,
                action: TextRenderAction::PageOverflow,
                presentation: None,
                console_rect: None,
            };
        }
        let all = std::mem::take(&mut self.dialogue.pending);
        let first_y = all
            .first()
            .filter(|glyph| glyph.page_index == 0)
            .map(|glyph| glyph.y);
        let line_end = first_y
            .and_then(|first_y| {
                all.iter().position(|glyph| glyph.page_index != 0 || glyph.y != first_y)
            })
            .unwrap_or(all.len());
        let mut remaining = all;
        let glyphs = remaining.drain(..line_end).collect::<Vec<_>>();
        self.dialogue.pending = remaining;
        let native_rect = native_console_rect(&glyphs);
        let presentation = (presentation_scale > 1)
            .then(|| {
                self
                    .render_presentation_glyphs(
                        &glyphs,
                        width,
                        height,
                        presentation_scale,
                        None,
                    )
            })
            .flatten();
        let changed = self.render_glyphs(&glyphs, width, height, pixels);
        let console_rect = raster_console_rect(
                self.dialogue.last_ink_bounds,
                presentation.as_ref(),
                presentation_scale,
            )
            .or(native_rect);
        let action = if self.dialogue.pending.is_empty() {
            self.dialogue.layout_page = 0;
            if let Some((x, y)) = self.dialogue.final_cursor.take() {
                self.dialogue.x = x;
                self.dialogue.y = y;
            }
            TextRenderAction::Complete
        } else {
            self.dialogue.awaiting_page_clear = self
                .dialogue
                .pending
                .first()
                .is_some_and(|glyph| glyph.page_index != 0);
            TextRenderAction::Continue
        };
        TextRenderResult {
            changed,
            action,
            presentation,
            console_rect,
        }
    }
    fn render_presentation_glyphs(
        &mut self,
        glyphs: &[PendingGlyph],
        logical_width: u32,
        logical_height: u32,
        scale: u32,
        clip_override: Option<(i32, i32, i32, i32)>,
    ) -> Option<PresentationText> {
        if self.fonts.is_empty() {
            return None;
        }
        let scale_f = scale as f32;
        let clip_logical = clip_override.or_else(|| glyph_cell_rect(glyphs));
        let clip_physical = clip_logical.map(|(left, top, right, bottom)| {
            (
                (left as f32 * scale_f).floor() as i32,
                (top as f32 * scale_f).floor() as i32,
                (right as f32 * scale_f).ceil() as i32,
                (bottom as f32 * scale_f).ceil() as i32,
            )
        });
        let mut size_metrics: Vec<(u32, CellMetrics)> = Vec::new();
        for glyph in glyphs {
            let key = glyph.size.to_bits();
            if !size_metrics.iter().any(|(known, _)| *known == key) {
                let metrics = self.cell_metrics(
                    glyph.size,
                    glyphs
                        .iter()
                        .filter(|item| item.size.to_bits() == key)
                        .map(|item| (item.ch, item.script)),
                );
                size_metrics.push((key, metrics));
            }
        }
        let mut effect_layers = Vec::new();
        let mut foreground_layers = Vec::new();
        let mut bounds = None;
        for glyph in glyphs {
            let font_index = self.font_index_for(glyph.ch, glyph.script)?;
            let cell = size_metrics
                .iter()
                .find(|(key, _)| *key == glyph.size.to_bits())
                .map(|(_, metrics)| *metrics)?;
            let mut scaled = *glyph;
            scaled.vertical_scale = cell.vertical_scale;
            let raster = self.cached_raster(font_index, &scaled, scale_f);
            let gx = (glyph.x as f32 * scale_f).round() as i32 + raster.xmin;
            let baseline =
                ((glyph.y as f32 + cell.baseline) * scale_f).round() as i32;
            let gy = baseline - raster.ymin - raster.height as i32;
            for (dx, dy, color) in effect_offsets(
                glyph.background,
                (glyph.size * scale_f).round() as i32,
            ) {
                let x = gx.saturating_add(dx);
                let y = gy.saturating_add(dy);
                let rect = (
                    x,
                    y,
                    x.saturating_add(raster.width as i32),
                    y.saturating_add(raster.height as i32),
                );
                if let Some(rect) = intersect_bounds(rect, clip_physical) {
                    bounds = union_bounds(bounds, rect);
                }
                effect_layers.push((x, y, std::sync::Arc::clone(&raster), color));
            }
            let rect =
                (gx, gy, gx + raster.width as i32, gy + raster.height as i32);
            bounds = union_bounds(bounds, rect);
            foreground_layers.push((gx, gy, raster, glyph.foreground));
        }
        let (left, top, right, bottom) = bounds?;
        let physical_width = logical_width.saturating_mul(scale) as i32;
        let physical_height = logical_height.saturating_mul(scale) as i32;
        let left = left.clamp(0, physical_width);
        let top = top.clamp(0, physical_height);
        let right = right.clamp(0, physical_width);
        let bottom = bottom.clamp(0, physical_height);
        if right <= left || bottom <= top {
            return None;
        }
        let width = (right - left) as u32;
        let height = (bottom - top) as u32;
        let local_clip = clip_physical.map(|(x0, y0, x1, y1)| {
            (x0 - left, y0 - top, x1 - left, y1 - top)
        });
        let mut pixels = vec![0; width as usize * height as usize * 4];
        for (x, y, raster, color) in effect_layers {
            blend_mask(
                &mut pixels,
                width,
                height,
                x - left,
                y - top,
                raster.width,
                raster.height,
                &raster.mask,
                color,
                local_clip,
            );
        }
        for (x, y, raster, color) in foreground_layers {
            blend_mask(
                &mut pixels,
                width,
                height,
                x - left,
                y - top,
                raster.width,
                raster.height,
                &raster.mask,
                color,
                None,
            );
        }
        Some(PresentationText {
            physical_x: left,
            physical_y: top,
            width,
            height,
            pixels,
        })
    }
    fn cell_metrics(
        &self,
        size: f32,
        chars: impl Iterator<Item = (char, FontScript)>,
    ) -> CellMetrics {
        let mut top_above = 0i32;
        let mut bottom_below = 0i32;
        let mut default_script = FontScript::Japanese;
        let collected: Vec<(char, FontScript)> = chars.collect();
        if let Some(&(_, script)) = collected.first() {
            default_script = script;
        }
        for (ch, script) in [
            ('国', default_script),
            ('H', default_script),
            ('g', default_script),
        ]
        .into_iter()
        .chain(collected)
        {
            if ch == '\n' || ch == '\r' {
                continue;
            }
            let Some(font) = self.font_for_script(ch, script) else {
                continue;
            };
            let metrics = font.metrics(ch, size);
            let bounds = metrics.bounds;
            if bounds.width <= 0.0 || bounds.height <= 0.0 {
                continue;
            }
            top_above = top_above.max((bounds.ymin + bounds.height).ceil() as i32);
            bottom_below = bottom_below.max((-bounds.ymin).ceil() as i32);
        }
        let cell_height = size.round().max(1.0);
        let ink = top_above.saturating_add(bottom_below).max(1) as f32;
        let available = cell_height;
        let vertical_scale = (available / ink).min(1.0);
        let baseline = (cell_height - ink * vertical_scale) * 0.5
            + top_above as f32 * vertical_scale;
        CellMetrics {
            baseline,
            vertical_scale,
        }
    }
    fn prepare_glyphs(&mut self, glyphs: &[PendingGlyph]) -> Vec<PreparedGlyph> {
        let mut size_metrics: Vec<(u32, CellMetrics)> = Vec::new();
        for glyph in glyphs {
            let key = glyph.size.to_bits();
            if !size_metrics.iter().any(|(known, _)| *known == key) {
                let metrics = self.cell_metrics(
                    glyph.size,
                    glyphs
                        .iter()
                        .filter(|item| item.size.to_bits() == key)
                        .map(|item| (item.ch, item.script)),
                );
                size_metrics.push((key, metrics));
            }
        }
        let mut prepared = Vec::with_capacity(glyphs.len());
        for glyph in glyphs {
            let Some(font_index) = self.font_index_for(glyph.ch, glyph.script) else {
                continue;
            };
            let cell = size_metrics
                .iter()
                .find(|(key, _)| *key == glyph.size.to_bits())
                .map(|(_, metrics)| *metrics)
                .unwrap_or(CellMetrics {
                    baseline: glyph.size.ceil(),
                    vertical_scale: 1.0,
                });
            let mut scaled = *glyph;
            scaled.vertical_scale = cell.vertical_scale;
            let raster = self.cached_raster(font_index, &scaled, 1.0);
            let gx = glyph.x.saturating_add(raster.xmin);
            let baseline = glyph.y.saturating_add(cell.baseline.round() as i32);
            let gy = baseline
                .saturating_sub(raster.ymin)
                .saturating_sub(raster.height as i32);
            prepared.push(PreparedGlyph {
                glyph: scaled,
                raster,
                gx,
                gy,
            });
        }
        prepared
    }
    fn render_glyphs(
        &mut self,
        glyphs: &[PendingGlyph],
        width: u32,
        height: u32,
        pixels: &mut [u8],
    ) -> bool {
        if self.fonts.is_empty() {
            self.record_render_bounds(None);
            return false;
        }
        let mut changed = false;
        if self.dialogue.clear_before_render {
            if let Some(bounds) = self.dialogue.visible_bounds.take() {
                changed |= clear_rect(pixels, width, height, bounds);
            }
            self.dialogue.clear_before_render = false;
        }
        let clip = glyph_cell_rect(glyphs);
        let prepared = self.prepare_glyphs(glyphs);
        let (painted, bounds) =
            paint_prepared(&prepared, clip, width, height, pixels);
        changed |= painted;
        self.record_render_bounds(bounds);
        changed
    }
    fn record_render_bounds(&mut self, bounds: Option<(i32, i32, i32, i32)>) {
        self.dialogue.last_ink_bounds = bounds;
        if let Some(bounds) = bounds {
            self.dialogue.visible_bounds = Some(
                union_bounds(self.dialogue.visible_bounds, bounds).unwrap_or(bounds),
            );
        }
    }
    fn fontout_state_mut(&mut self, context_id: u32) -> &mut FontoutState {
        let stack = self.fontout.entry(context_id).or_default();
        if stack.is_empty() {
            stack.push(FontoutState::default());
        }
        stack.last_mut().expect("fontout node present")
    }
    fn fontout_current(&mut self, context_id: u32) -> FontoutState {
        self.fontout_state_mut(context_id).clone()
    }
    pub fn fontout_push(&mut self, context_id: u32) {
        let stack = self.fontout.entry(context_id).or_default();
        stack.push(FontoutState::default());
    }
    pub fn fontout_pop(&mut self, context_id: u32) {
        if let Some(stack) = self.fontout.get_mut(&context_id) {
            stack.pop();
        }
    }
    pub fn font_locate(&mut self, context_id: u32, page: u32, x: i32, y: i32) {
        let node = self.fontout_state_mut(context_id);
        node.page = page;
        node.x = x;
        node.y = y;
    }
    pub fn fontout_set_style(
        &mut self,
        context_id: u32,
        face: &[u8],
        size: i32,
        width: i32,
        line_height: i32,
        flags: i32,
    ) {
        let legacy = self.legacy_font_defaults;
        self.fontout_state_mut(context_id)
            .style
            .set_fontout_style(size, width, line_height, flags, face, legacy);
    }
    pub fn fontout_set_colors(
        &mut self,
        context_id: u32,
        foreground: u32,
        background: i32,
    ) {
        let style = &mut self.fontout_state_mut(context_id).style;
        style.foreground = foreground;
        style.background = background;
    }
    pub fn fontout_page(&mut self, context_id: u32) -> u32 {
        self.fontout_state_mut(context_id).page
    }
    #[allow(clippy::too_many_arguments)]
    pub fn render_fontout(
        &mut self,
        context_id: u32,
        text: &[u8],
        layout: FontoutBox,
        width: u32,
        height: u32,
        pixels: &mut [u8],
    ) -> bool {
        self.render_fontout_scaled(context_id, text, layout, width, height, pixels, 1).0
    }
    #[allow(clippy::too_many_arguments)]
    pub fn render_fontout_scaled(
        &mut self,
        context_id: u32,
        text: &[u8],
        layout: FontoutBox,
        width: u32,
        height: u32,
        pixels: &mut [u8],
        presentation_scale: u32,
    ) -> (bool, Option<PresentationText>) {
        let (decoded, _, _) = encoding_rs::SHIFT_JIS.decode(c_bytes(text));
        self.render_fontout_unicode_scaled_with_script(
            context_id,
            &decoded,
            layout,
            width,
            height,
            pixels,
            presentation_scale,
            FontScript::Japanese,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn render_fontout_unicode_scaled(
        &mut self,
        context_id: u32,
        text: &str,
        layout: FontoutBox,
        width: u32,
        height: u32,
        pixels: &mut [u8],
        presentation_scale: u32,
    ) -> (bool, Option<PresentationText>) {
        self.render_fontout_unicode_scaled_with_script(
            context_id,
            text,
            layout,
            width,
            height,
            pixels,
            presentation_scale,
            FontScript::SimplifiedChinese,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn render_fontout_unicode_scaled_with_script(
        &mut self,
        context_id: u32,
        text: &str,
        layout: FontoutBox,
        width: u32,
        height: u32,
        pixels: &mut [u8],
        presentation_scale: u32,
        script: FontScript,
    ) -> (bool, Option<PresentationText>) {
        let restored = self.restore_chars(text);
        let (text, script) = match restored.as_deref() {
            Some(text) => (text, FontScript::SimplifiedChinese),
            None => (text, script),
        };
        if text.is_empty() {
            return (false, None);
        }
        let state = self.fontout_current(context_id);
        let font_height = fontout_font_height(state.style.size);
        let size = font_height as f32;
        let half = state.style.width.max(0);
        let proportional = half == 0;
        let boxed = layout_boxed_text(
            text,
            font_height,
            layout.width.unwrap_or(0),
            |ch| {
                if proportional {
                    self.metric_advance_width(ch, size, script).ceil() as i32
                } else if (ch as u32) < 128 {
                    half
                } else {
                    half.saturating_mul(2)
                }
            },
        );
        let raster_width = boxed.width;
        if self.fonts.is_empty() {
            self.fontout_state_mut(context_id).x = state.x.saturating_add(raster_width);
            return (false, None);
        }
        let box_width = layout.width.unwrap_or(0).max(0);
        let offset_x = if box_width > 0 {
            match layout.alignment.unwrap_or(0) {
                0 => (box_width - raster_width) / 2,
                -2 => box_width - raster_width,
                _ => 0,
            }
        } else {
            0
        };
        let box_height = layout.height.unwrap_or(0).max(0);
        let offset_y = if box_height > 0 {
            (box_height - boxed.height) / 2
        } else {
            0
        };
        let origin_x = state.x.saturating_add(offset_x);
        let origin_y = state.y.saturating_add(offset_y);
        let mut glyphs = Vec::with_capacity(boxed.placements.len());
        for placement in &boxed.placements {
            let measured = self.metric_advance_width(placement.ch, size, script);
            let horizontal_scale = if measured > 0.0 {
                (placement.advance as f32 / measured).clamp(0.05, 16.0)
            } else {
                1.0
            };
            glyphs.push(PendingGlyph {
                ch: placement.ch,
                x: origin_x.saturating_add(placement.x),
                y: origin_y.saturating_add(placement.y),
                size,
                horizontal_scale,
                vertical_scale: 1.0,
                advance: placement.advance,
                foreground: state.style.foreground,
                background: state.style.background,
                pseudo_bold: state.style.is_mingcho(),
                page_index: 0,
                script,
            });
        }
        let clip = (
            origin_x,
            origin_y,
            origin_x.saturating_add(raster_width),
            origin_y.saturating_add(boxed.height),
        );
        let prepared = self.prepare_glyphs(&glyphs);
        let (changed, _) = paint_prepared(&prepared, Some(clip), width, height, pixels);
        self.fontout_state_mut(context_id).x = state.x.saturating_add(raster_width);
        let presentation = (presentation_scale > 1)
            .then(|| {
                self.render_presentation_glyphs(
                    &glyphs,
                    width,
                    height,
                    presentation_scale,
                    Some(clip),
                )
            })
            .flatten();
        (changed, presentation)
    }
}
#[derive(Clone, Copy)]
struct CellMetrics {
    baseline: f32,
    vertical_scale: f32,
}
struct PreparedGlyph {
    glyph: PendingGlyph,
    raster: std::sync::Arc<RasterGlyph>,
    gx: i32,
    gy: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BoxedPlacement {
    ch: char,
    x: i32,
    y: i32,
    advance: i32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct BoxedLayout {
    placements: Vec<BoxedPlacement>,
    width: i32,
    height: i32,
}
fn layout_boxed_text(
    text: &str,
    font_height: i32,
    box_width: i32,
    mut advance_for: impl FnMut(char) -> i32,
) -> BoxedLayout {
    let height = font_height.max(1);
    let box_width = box_width.max(0);
    let mut x = 0i32;
    let mut y = 0i32;
    let mut max_width = 0i32;
    let mut placements = Vec::new();
    for ch in text.chars() {
        let advance = advance_for(ch).max(0);
        if ch == '\n'
            || (box_width > 0 && x != 0 && x.saturating_add(advance) > box_width)
        {
            max_width = max_width.max(x);
            x = 0;
            y = y.saturating_add(height);
            if ch == '\n' {
                continue;
            }
        }
        placements.push(BoxedPlacement {
            ch,
            x,
            y,
            advance,
        });
        x = x.saturating_add(advance);
    }
    max_width = max_width.max(x);
    BoxedLayout {
        placements,
        width: max_width.max(1),
        height: y.saturating_add(height).max(1),
    }
}
fn paint_prepared(
    prepared: &[PreparedGlyph],
    clip: Option<(i32, i32, i32, i32)>,
    width: u32,
    height: u32,
    pixels: &mut [u8],
) -> (bool, Option<(i32, i32, i32, i32)>) {
    let mut changed = false;
    let mut bounds = None;
    for layer in prepared {
        for (dx, dy, color) in
            effect_offsets(layer.glyph.background, layer.glyph.size as i32)
        {
            let x = layer.gx.saturating_add(dx);
            let y = layer.gy.saturating_add(dy);
            changed |= blend_mask(
                pixels,
                width,
                height,
                x,
                y,
                layer.raster.width,
                layer.raster.height,
                &layer.raster.mask,
                color,
                clip,
            );
            let rect = (
                x,
                y,
                x.saturating_add(layer.raster.width as i32),
                y.saturating_add(layer.raster.height as i32),
            );
            if let Some(rect) = intersect_bounds(rect, clip) {
                bounds = union_bounds(bounds, rect);
            }
        }
    }
    for layer in prepared {
        changed |= blend_mask(
            pixels,
            width,
            height,
            layer.gx,
            layer.gy,
            layer.raster.width,
            layer.raster.height,
            &layer.raster.mask,
            layer.glyph.foreground,
            None,
        );
        bounds = union_bounds(
            bounds,
            (
                layer.gx,
                layer.gy,
                layer.gx.saturating_add(layer.raster.width as i32),
                layer.gy.saturating_add(layer.raster.height as i32),
            ),
        );
    }
    (changed, bounds)
}
fn glyph_cell_rect(glyphs: &[PendingGlyph]) -> Option<(i32, i32, i32, i32)> {
    let first = glyphs.first()?;
    let mut left = first.x;
    let mut top = first.y;
    let mut right = first.x;
    let mut bottom = first.y;
    for glyph in glyphs {
        left = left.min(glyph.x);
        top = top.min(glyph.y);
        right = right.max(glyph.x.saturating_add(glyph.advance));
        bottom = bottom.max(glyph.y.saturating_add(glyph.size.ceil() as i32));
    }
    if right <= left {
        right = left.saturating_add(1);
    }
    if bottom <= top {
        bottom = top.saturating_add(1);
    }
    Some((left, top, right, bottom))
}
fn intersect_bounds(
    rect: (i32, i32, i32, i32),
    clip: Option<(i32, i32, i32, i32)>,
) -> Option<(i32, i32, i32, i32)> {
    let clipped = match clip {
        Some(clip) => (
            rect.0.max(clip.0),
            rect.1.max(clip.1),
            rect.2.min(clip.2),
            rect.3.min(clip.3),
        ),
        None => rect,
    };
    (clipped.2 > clipped.0 && clipped.3 > clipped.1).then_some(clipped)
}
fn raster_glyph(font: &Font, glyph: PendingGlyph, anti: bool) -> RasterGlyph {
    raster_glyph_with_scale(font, glyph, anti, 1.0)
}
fn raster_glyph_scaled(
    font: &Font,
    glyph: PendingGlyph,
    anti: bool,
    scale: f32,
) -> RasterGlyph {
    raster_glyph_with_scale(font, glyph, anti, scale)
}
fn raster_glyph_with_scale(
    font: &Font,
    glyph: PendingGlyph,
    anti: bool,
    raster_scale: f32,
) -> RasterGlyph {
    let raster_scale = raster_scale.max(0.01);
    let supersample = if raster_scale <= 1.0 {
        4.0f32
    } else {
        (4.0 / raster_scale).ceil().max(2.0)
    };
    let (metrics, high) = font.rasterize(glyph.ch, glyph.size * raster_scale * supersample);
    if metrics.width == 0 || metrics.height == 0 {
        return RasterGlyph {
            width: 0,
            height: 0,
            xmin: 0,
            ymin: 0,
            mask: Vec::new(),
        };
    }
    let fx = glyph.horizontal_scale.max(0.01) / supersample;
    let fy = glyph.vertical_scale.max(0.01) / supersample;
    let mut out = resample_mask_area(
        metrics.width,
        metrics.height,
        metrics.xmin as f32,
        metrics.ymin as f32,
        &high,
        fx,
        fy,
    );
    if !anti {
        let min_scale = glyph.horizontal_scale.min(glyph.vertical_scale).clamp(0.5, 1.0);
        let cutoff = (128.0 * min_scale).round().clamp(48.0, 128.0) as u8;
        threshold_mask_with_cutoff(&mut out.mask, cutoff);
    }
    out
}
/// 从高分辨率遮罩一次性做精确二维面积平均重采样到目标宽高，
/// 保留亚像素偏移（xmin/ymin），避免二次最近邻抽列/抽行导致的断笔与粗细不均。
fn resample_mask_area(
    src_w: usize,
    src_h: usize,
    src_xmin: f32,
    src_ymin: f32,
    src: &[u8],
    fx: f32,
    fy: f32,
) -> RasterGlyph {
    if src_w == 0 || src_h == 0 || fx <= 0.0 || fy <= 0.0 {
        return RasterGlyph {
            width: 0,
            height: 0,
            xmin: 0,
            ymin: 0,
            mask: Vec::new(),
        };
    }
    let x0_f = src_xmin * fx;
    let x1_f = (src_xmin + src_w as f32) * fx;
    let y0_f = src_ymin * fy;
    let y1_f = (src_ymin + src_h as f32) * fy;
    let out_xmin = x0_f.floor() as i32;
    let out_xmax = x1_f.ceil() as i32;
    let out_ymin = y0_f.floor() as i32;
    let out_ymax = y1_f.ceil() as i32;
    let out_w = (out_xmax - out_xmin).max(1) as usize;
    let out_h = (out_ymax - out_ymin).max(1) as usize;

    // 1. 水平一维面积平均：src_w × src_h -> out_w × src_h
    let mut x_spans = Vec::with_capacity(out_w);
    for ox in 0..out_w {
        let sx0 = ((out_xmin + ox as i32) as f32 / fx) - src_xmin;
        let sx1 = ((out_xmin + ox as i32 + 1) as f32 / fx) - src_xmin;
        let inv_span = 1.0 / (sx1 - sx0).max(1e-6);
        let cx0 = sx0.max(0.0);
        let cx1 = sx1.min(src_w as f32);
        x_spans.push((cx0, cx1, inv_span));
    }
    let mut horiz = vec![0.0f32; out_w * src_h];
    for sy in 0..src_h {
        let src_row = &src[sy * src_w..(sy + 1) * src_w];
        let dst_row = &mut horiz[sy * out_w..(sy + 1) * out_w];
        for (ox, &(cx0, cx1, inv_span)) in x_spans.iter().enumerate() {
            if cx1 <= cx0 {
                continue;
            }
            let first = cx0.floor() as usize;
            let last = (cx1.ceil() as usize).min(src_w);
            let mut acc = 0.0f32;
            for ix in first..last {
                let left = (ix as f32).max(cx0);
                let right = ((ix + 1) as f32).min(cx1);
                let weight = (right - left).max(0.0);
                acc += f32::from(src_row[ix]) * weight;
            }
            dst_row[ox] = acc * inv_span;
        }
    }

    // 2. 垂直一维面积平均：out_w × src_h -> out_w × out_h
    let mut out = vec![0u8; out_w * out_h];
    for oy in 0..out_h {
        let sy0 = (y1_f - (out_ymax - oy as i32) as f32) / fy;
        let sy1 = (y1_f - (out_ymax - oy as i32 - 1) as f32) / fy;
        let inv_span = 1.0 / (sy1 - sy0).max(1e-6);
        let cy0 = sy0.max(0.0);
        let cy1 = sy1.min(src_h as f32);
        if cy1 <= cy0 {
            continue;
        }
        let first = cy0.floor() as usize;
        let last = (cy1.ceil() as usize).min(src_h);
        let dst_row = &mut out[oy * out_w..(oy + 1) * out_w];
        for ox in 0..out_w {
            let mut acc = 0.0f32;
            for iy in first..last {
                let top = (iy as f32).max(cy0);
                let bottom = ((iy + 1) as f32).min(cy1);
                let weight = (bottom - top).max(0.0);
                acc += horiz[iy * out_w + ox] * weight;
            }
            dst_row[ox] = (acc * inv_span).round().clamp(0.0, 255.0) as u8;
        }
    }

    RasterGlyph {
        width: out_w,
        height: out_h,
        xmin: out_xmin,
        ymin: out_ymin,
        mask: out,
    }
}
fn threshold_mask_with_cutoff(mask: &mut [u8], cutoff: u8) {
    for sample in mask {
        *sample = if *sample >= cutoff { 255 } else { 0 };
    }
}
fn dilate_mask(mask: &mut [u8], width: usize, height: usize) {
    if width < 2 || height < 2 {
        return;
    }
    let source = mask.to_vec();
    for y in 0..height - 1 {
        for x in 0..width - 1 {
            mask[y * width + x] = source[y * width + x]
                .max(source[y * width + x + 1])
                .max(source[(y + 1) * width + x])
                .max(source[(y + 1) * width + x + 1]);
        }
    }
}
fn effect_offsets(background: i32, size: i32) -> Vec<(i32, i32, u32)> {
    let raw = background as u32;
    if raw == u32::MAX {
        return Vec::new();
    }
    let mode = (raw >> 24) & 0x7F;
    let color = raw & 0x00FF_FFFF;
    let height = size.max(1);
    let x = (height / 9).max(1);
    let r = (height / 18).max(1);
    let mut out = Vec::new();
    let outline = |out: &mut Vec<(i32, i32, u32)>, color: u32| {
        for (dx, dy) in [
            (r, r),
            (-r, r),
            (r, -r),
            (-r, -r),
            (r, 0),
            (-r, 0),
            (0, -r),
            (0, r),
        ] {
            out.push((dx, dy, color));
        }
    };
    let dropped = |out: &mut Vec<(i32, i32, u32)>, color: u32| {
        out.push((2 * r, 2 * r, color));
        out.push((2 * r, r, color));
    };
    match mode {
        0 => out.push((x, r, color)),
        1 => outline(&mut out, color),
        2 => {
            outline(&mut out, color);
            dropped(&mut out, color);
        }
        3 => {
            dropped(&mut out, color | 0x808080);
            outline(&mut out, color);
        }
        _ => {}
    }
    out
}
fn native_console_rect(glyphs: &[PendingGlyph]) -> Option<[i32; 4]> {
    let first = glyphs.first()?;
    let measured_width = glyphs
        .iter()
        .fold(0i32, |width, glyph| width.saturating_add(glyph.advance));
    let font_height = first.size.ceil().max(1.0) as i32;
    let (extra_width, extra_height) = native_effect_extent(
        first.background,
        font_height,
    );
    Some([
        first.x,
        first.y,
        measured_width.saturating_add(extra_width),
        font_height.saturating_add(extra_height),
    ])
}
fn raster_console_rect(
    ink_bounds: Option<(i32, i32, i32, i32)>,
    presentation: Option<&PresentationText>,
    presentation_scale: u32,
) -> Option<[i32; 4]> {
    let mut bounds = ink_bounds;
    if let Some(presentation) = presentation {
        let scale = presentation_scale.max(1) as i32;
        let physical_right = presentation
            .physical_x
            .saturating_add(presentation.width.min(i32::MAX as u32) as i32);
        let physical_bottom = presentation
            .physical_y
            .saturating_add(presentation.height.min(i32::MAX as u32) as i32);
        let presentation_bounds = (
            presentation.physical_x.div_euclid(scale),
            presentation.physical_y.div_euclid(scale),
            div_ceil_nonnegative(physical_right, scale),
            div_ceil_nonnegative(physical_bottom, scale),
        );
        bounds = union_bounds(bounds, presentation_bounds);
    }
    bounds
        .and_then(|(left, top, right, bottom)| {
            (right > left && bottom > top)
                .then_some([
                    left,
                    top,
                    right.saturating_sub(left),
                    bottom.saturating_sub(top),
                ])
        })
}
fn div_ceil_nonnegative(value: i32, divisor: i32) -> i32 {
    value.saturating_add(divisor.saturating_sub(1)).div_euclid(divisor)
}
fn native_effect_extent(background: i32, size: i32) -> (i32, i32) {
    let raw = background as u32;
    if raw == u32::MAX {
        return (0, 0);
    }
    let mode = (raw >> 24) & 0x7F;
    let height = size.max(1);
    let wide = (height / 9).max(1);
    let narrow = (height / 18).max(1);
    match mode {
        0 => (wide.saturating_add(1), narrow),
        1 => (narrow.saturating_add(1), narrow),
        2 | 3 => (
            narrow.saturating_mul(2).saturating_add(1),
            narrow.saturating_mul(2),
        ),
        _ => (0, 0),
    }
}
fn trunc_i32(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}
fn fontout_font_height(size: i32) -> i32 {
    if size <= 0 { 20 } else { size }
}
fn console_cell_advance(ch: char, width: &i32) -> i32 {
    let cells = if (ch as u32) < 0x80 || ('\u{FF61}'..='\u{FF9F}').contains(&ch) {
        1
    } else {
        2
    };
    (*width).max(0).saturating_mul(cells)
}
fn transform_inline_bytes(bytes: &[u8]) -> Vec<u8> {
    const OPEN_QUOTE: &[u8] = &[0x81, 0x75];
    const CLOSE_QUOTE: &[u8] = &[0x81, 0x76];
    const OPEN_PAREN: &[u8] = &[0x81, 0x69];
    const CLOSE_PAREN: &[u8] = &[0x81, 0x6A];
    const OPEN_DOUBLE: &[u8] = &[0x81, 0x77];
    const CLOSE_DOUBLE: &[u8] = &[0x81, 0x78];
    let mut bytes = bytes.to_vec();
    for pattern in [
        [OPEN_QUOTE, OPEN_PAREN].concat(),
        [OPEN_QUOTE, OPEN_DOUBLE].concat(),
    ] {
        while let Some(index) = find_sjis_bytes(&bytes, &pattern) {
            bytes.drain(index..index + 2);
        }
    }
    for pattern in [
        [CLOSE_PAREN, CLOSE_QUOTE].concat(),
        [CLOSE_DOUBLE, CLOSE_QUOTE].concat(),
    ] {
        while let Some(index) = find_sjis_bytes(&bytes, &pattern) {
            bytes.drain(index + 2..index + 4);
        }
    }
    for pattern in [
        [OPEN_QUOTE, OPEN_QUOTE].concat(),
        [CLOSE_QUOTE, CLOSE_QUOTE].concat(),
    ] {
        while let Some(index) = find_sjis_bytes(&bytes, &pattern) {
            bytes.drain(index..index + 4);
        }
    }
    // 按 Shift-JIS 字符边界扫描：单字节 `|` 替换为空格，保留尾字节为 0x7C 的双字节字符
    // （如 `0x81 0x7C` 全角减号、`0x83 0x7C` `ボ` 等），同时将 `0x81 0xF1` 转为全角空格 `0x81 0x40`。
    let mut index = 0;
    while index < bytes.len() {
        if is_sjis_lead(bytes[index]) && index + 1 < bytes.len() {
            if bytes[index] == 0x81 && bytes[index + 1] == 0xF1 {
                bytes[index + 1] = 0x40;
            }
            index += 2;
        } else {
            if bytes[index] == b'|' {
                bytes[index] = b' ';
            }
            index += 1;
        }
    }
    bytes
}
fn find_sjis_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    let mut index = 0;
    while index + needle.len() <= haystack.len() {
        if &haystack[index..index + needle.len()] == needle {
            return Some(index);
        }
        index += if is_sjis_lead(haystack[index]) && index + 1 < haystack.len() {
            2
        } else {
            1
        };
    }
    None
}
fn is_sjis_lead(byte: u8) -> bool {
    matches!(byte, 0x81..= 0x9F | 0xE0..= 0xFC)
}
fn resolve_font_path(requested: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = requested {
        return path.is_file().then(|| path.to_path_buf());
    }
    SYSTEM_FONT_CANDIDATES.iter().copied().map(PathBuf::from).find(|path| path.is_file())
}
fn merge_font_paths(
    user: &[PathBuf],
    game: Option<PathBuf>,
    system: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for path in user.iter().cloned().chain(game).chain(system) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}
const SYSTEM_FONT_CANDIDATES: &[&str] = &[
    r"C:\Windows\Fonts\msyh.ttc",
    r"C:\Windows\Fonts\msgothic.ttc",
    r"C:\Windows\Fonts\meiryo.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
    "/system/fonts/NotoSansCJK-Regular.ttc",
    "/system/fonts/NotoSansCJKsc-Regular.otf",
    "/system/fonts/DroidSansFallbackFull.ttf",
    "/system/fonts/DroidSansJapanese.ttf",
];
fn c_bytes(bytes: &[u8]) -> &[u8] {
    bytes.split(|byte| *byte == 0).next().unwrap_or(bytes)
}
pub fn unicode_override_text(bytes: &[u8]) -> Option<&str> {
    let bytes = c_bytes(bytes);
    let text = std::str::from_utf8(bytes).ok()?;
    (!text.is_ascii()).then_some(text)
}
fn union_bounds(
    a: Option<(i32, i32, i32, i32)>,
    b: (i32, i32, i32, i32),
) -> Option<(i32, i32, i32, i32)> {
    Some(
        match a {
            Some(a) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
            None => b,
        },
    )
}
fn clear_rect(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    bounds: (i32, i32, i32, i32),
) -> bool {
    let x0 = bounds.0.max(0).min(width as i32);
    let y0 = bounds.1.max(0).min(height as i32);
    let x1 = bounds.2.max(0).min(width as i32);
    let y1 = bounds.3.max(0).min(height as i32);
    if x0 >= x1 || y0 >= y1 {
        return false;
    }
    for y in y0..y1 {
        let start = ((y as u32 * width + x0 as u32) * 4) as usize;
        let end = ((y as u32 * width + x1 as u32) * 4) as usize;
        pixels[start..end].fill(0);
    }
    true
}
#[allow(clippy::too_many_arguments)]
fn blend_mask(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    glyph_width: usize,
    glyph_height: usize,
    mask: &[u8],
    color: u32,
    clip: Option<(i32, i32, i32, i32)>,
) -> bool {
    if glyph_width == 0 || glyph_height == 0 {
        return false;
    }
    let mut col_start = 0i32;
    let mut col_end = glyph_width as i32;
    let mut row_start = 0i32;
    let mut row_end = glyph_height as i32;
    if let Some((clip_left, clip_top, clip_right, clip_bottom)) = clip {
        col_start = col_start.max(clip_left.saturating_sub(x));
        col_end = col_end.min(clip_right.saturating_sub(x));
        row_start = row_start.max(clip_top.saturating_sub(y));
        row_end = row_end.min(clip_bottom.saturating_sub(y));
    }
    if col_start >= col_end || row_start >= row_end {
        return false;
    }
    let rgb = [
        (color & 0xFF) as u8,
        ((color >> 8) & 0xFF) as u8,
        ((color >> 16) & 0xFF) as u8,
    ];
    let mut changed = false;
    for row in row_start as usize..row_end as usize {
        let py = y + row as i32;
        if !(0..height as i32).contains(&py) {
            continue;
        }
        for col in col_start as usize..col_end as usize {
            let px = x + col as i32;
            if !(0..width as i32).contains(&px) {
                continue;
            }
            let coverage = mask[row * glyph_width + col];
            if coverage == 0 {
                continue;
            }
            let dst = ((py as u32 * width + px as u32) * 4) as usize;
            let old_alpha = pixels[dst + 3] as u16;
            let src_alpha = coverage as u16;
            let out_alpha = src_alpha + old_alpha * (255 - src_alpha) / 255;
            for channel in 0..3 {
                let old = pixels[dst + channel] as u16;
                pixels[dst + channel] = ((u16::from(rgb[channel]) * src_alpha
                    + old * (255 - src_alpha)) / 255) as u8;
            }
            pixels[dst + 3] = out_alpha.min(255) as u8;
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_emulator_specs() {
        let mut renderer = TextRenderer::disabled();
        let style = &renderer.dialogue.style;
        assert_eq!((style.size, style.width, style.line_height), (24, 12, 38));
        assert_eq!(style.background, 0);
        assert_eq!(style.foreground, 0xFF_FFFF);
        assert!(style.face.is_empty());
        assert_eq!(renderer.font_size(), 24);
        assert_eq!(renderer.line_height(), 38);
        let node = renderer.fontout_current(9);
        assert_eq!((node.style.size, node.style.width, node.style.line_height), (20, 10, 25));
        assert_eq!(node.style.background, -1);
        assert_eq!(node.style.foreground, 0xFF_FFFF);
        assert_eq!(node.style.flags, 0);
        assert_eq!(node.style.face, FontStyle::default().face);
        assert_eq!((node.page, node.x, node.y), (0, 0, 0));
    }

    #[test]
    fn shadow_offsets_match_reference_table() {
        let color = 0x123456u32;
        let raw = |mode: u32| ((mode << 24) | color) as i32;
        assert!(effect_offsets(-1, 20).is_empty());
        assert!(effect_offsets(u32::MAX as i32, 24).is_empty());
        assert_eq!(effect_offsets(raw(0), 20), vec![(2, 1, color)]);
        let outline = vec![
            (1, 1, color),
            (-1, 1, color),
            (1, -1, color),
            (-1, -1, color),
            (1, 0, color),
            (-1, 0, color),
            (0, -1, color),
            (0, 1, color),
        ];
        assert_eq!(effect_offsets(raw(1), 20), outline);
        let mut mode2 = outline.clone();
        mode2.extend([(2, 2, color), (2, 1, color)]);
        assert_eq!(effect_offsets(raw(2), 20), mode2);
        let light = color | 0x808080;
        let mut mode3 = vec![(2, 2, light), (2, 1, light)];
        mode3.extend(outline.clone());
        assert_eq!(effect_offsets(raw(3), 20), mode3);
        for mode in [4u32, 5, 6, 7, 8, 127] {
            assert!(effect_offsets(raw(mode), 20).is_empty(), "mode {mode}");
        }
        assert_eq!(effect_offsets(raw(128), 20), vec![(2, 1, color)]);
        assert_eq!(effect_offsets(0, 24), vec![(2, 1, 0)]);
        assert_eq!(effect_offsets(0, 30), vec![(3, 1, 0)]);
        assert_eq!(effect_offsets(0, 36), vec![(4, 2, 0)]);
    }

    #[test]
    fn console_cell_wrap_and_line_head_rules() {
        let mut renderer = TextRenderer::disabled();
        renderer.configure(1, 20, 30, 40, 200);
        renderer.consume_line(b"ABCD");
        let placed = renderer
            .dialogue
            .pending
            .iter()
            .map(|glyph| (glyph.ch, glyph.x, glyph.y, glyph.advance))
            .collect::<Vec<_>>();
        assert_eq!(
            placed,
            vec![
                ('A', 20, 30, 12),
                ('B', 32, 30, 12),
                ('C', 44, 30, 12),
                ('D', 20, 68, 12),
            ]
        );
        assert_eq!(renderer.cursor(), (32, 68));

        let mut wide = TextRenderer::disabled();
        wide.configure(1, 0, 0, 12, 200);
        wide.consume_line(&[0x82, 0xA0, 0x82, 0xA2]);
        let placed = wide
            .dialogue
            .pending
            .iter()
            .map(|glyph| (glyph.ch, glyph.x, glyph.y, glyph.advance))
            .collect::<Vec<_>>();
        assert_eq!(placed, vec![('あ', 0, 0, 24), ('い', 0, 38, 24)]);

        let mut prohibited = TextRenderer::disabled();
        prohibited.configure(1, 0, 0, 30, 200);
        prohibited.consume_line(&[b'A', 0x81, 0x42]);
        assert_eq!(
            prohibited
                .dialogue
                .pending
                .iter()
                .map(|glyph| (glyph.ch, glyph.x, glyph.y))
                .collect::<Vec<_>>(),
            vec![('A', 0, 0), ('。', 0, 38)]
        );

        let mut fitting = TextRenderer::disabled();
        fitting.configure(1, 0, 0, 48, 200);
        fitting.consume_line(&[0x82, 0xA0, 0x82, 0xA2]);
        assert_eq!(
            fitting
                .dialogue
                .pending
                .iter()
                .map(|glyph| (glyph.ch, glyph.x, glyph.y))
                .collect::<Vec<_>>(),
            vec![('あ', 0, 0), ('い', 24, 0)]
        );
    }

    #[test]
    fn console_page_overflow_matches_emulator() {
        let mut renderer = TextRenderer::disabled();
        renderer.configure(1, 20, 30, 40, 50);
        renderer.consume_line(b"ABCD");
        assert_eq!(
            renderer
                .dialogue
                .pending
                .iter()
                .map(|glyph| (glyph.ch, glyph.x, glyph.y, glyph.page_index))
                .collect::<Vec<_>>(),
            vec![
                ('A', 20, 30, 0),
                ('B', 32, 30, 0),
                ('C', 44, 30, 0),
                ('D', 20, 30, 1),
            ]
        );
        let mut pixels = vec![0u8; 100 * 100 * 4];
        let first = renderer.render_pending_scaled(100, 100, &mut pixels, 1);
        assert_eq!(first.action, TextRenderAction::Continue);
        let second = renderer.render_pending_scaled(100, 100, &mut pixels, 1);
        assert_eq!(second.action, TextRenderAction::PageOverflow);
        let third = renderer.render_pending_scaled(100, 100, &mut pixels, 1);
        assert_eq!(third.action, TextRenderAction::Complete);

        let mut initial = TextRenderer::disabled();
        initial.configure(1, 20, 30, 120, 50);
        initial.set_position(20, 100);
        initial.consume_line(b"A");
        assert_eq!(
            initial
                .dialogue
                .pending
                .iter()
                .map(|glyph| (glyph.ch, glyph.x, glyph.y, glyph.page_index))
                .collect::<Vec<_>>(),
            vec![('A', 20, 30, 1)]
        );
        let overflow = initial.render_pending_scaled(200, 200, &mut vec![0; 200 * 200 * 4], 1);
        assert_eq!(overflow.action, TextRenderAction::PageOverflow);
        let rendered = initial.render_pending_scaled(200, 200, &mut vec![0; 200 * 200 * 4], 1);
        assert_eq!(rendered.action, TextRenderAction::Complete);
    }

    #[test]
    fn legacy_font_defaults_switch() {
        let mut renderer = TextRenderer::disabled();
        assert!(renderer.legacy_font_defaults);
        renderer.set_font(-1, -1, -1, 0, b"MS Gothic");
        let style = &renderer.dialogue.style;
        assert_eq!((style.size, style.width, style.line_height, style.flags), (20, 10, 25, 0));
        assert_eq!(style.face, b"MS Gothic".to_vec());
        renderer.set_font(30, -1, -1, -1, b"");
        let style = &renderer.dialogue.style;
        assert_eq!((style.size, style.width, style.line_height, style.flags), (30, 15, 37, 0));

        renderer.set_legacy_font_defaults(false);
        renderer.set_font(30, 11, 40, 1, b"X");
        renderer.set_font(-1, -1, -1, -1, b"");
        let style = &renderer.dialogue.style;
        assert_eq!((style.size, style.width, style.line_height, style.flags), (30, 15, 40, 1));

        let mut fontout = TextRenderer::disabled();
        fontout.fontout_set_style(1, b"MS Gothic", 30, -1, -1, 0);
        let style = &fontout.fontout_current(1).style;
        assert_eq!(
            (style.size, style.width, style.line_height, style.flags),
            (30, 15, 37, 0)
        );
        assert_eq!(style.face, b"MS Gothic".to_vec());
        fontout.set_legacy_font_defaults(false);
        fontout.fontout_set_style(1, b"MS Mincho", 20, 17, 41, 2);
        fontout.fontout_set_style(1, b"MS Gothic", 20, -1, -1, 0);
        let style = &fontout.fontout_current(1).style;
        assert_eq!(
            (style.size, style.width, style.line_height, style.flags),
            (20, 17, 41, 0)
        );
        assert_eq!(style.face, b"MS Gothic".to_vec());
    }

    #[test]
    fn fontout_push_pop_chain_and_lazy_fresh() {
        let mut renderer = TextRenderer::disabled();
        let ctx = 7;
        renderer.fontout_set_colors(ctx, 0x123456, 0);
        renderer.fontout_set_style(ctx, b"A", 32, 17, 41, 2);
        renderer.font_locate(ctx, 5, 11, 12);
        renderer.fontout_push(ctx);
        let fresh = renderer.fontout_current(ctx);
        assert_eq!(
            (fresh.style.size, fresh.style.width, fresh.style.line_height),
            (20, 10, 25)
        );
        assert_eq!(fresh.style.foreground, 0xFF_FFFF);
        assert_eq!((fresh.page, fresh.x, fresh.y), (0, 0, 0));
        renderer.fontout_set_colors(ctx, 0x654321, -1);
        renderer.fontout_push(ctx);
        renderer.fontout_pop(ctx);
        assert_eq!(renderer.fontout_current(ctx).style.foreground, 0x654321);
        renderer.fontout_pop(ctx);
        let restored = renderer.fontout_current(ctx);
        assert_eq!(restored.style.foreground, 0x123456);
        assert_eq!(restored.style.size, 32);
        assert_eq!((restored.page, restored.x, restored.y), (5, 11, 12));
        renderer.fontout_pop(ctx);
        assert_eq!(renderer.fontout_current(ctx).style.foreground, 0xFF_FFFF);
        assert_eq!(renderer.fontout_page(ctx), 0);
    }

    #[test]
    fn fontout_boxed_layout_wraps_and_advances() {
        let half = |ch: char| if (ch as u32) < 128 { 10 } else { 20 };
        let lines = layout_boxed_text("AB\nCD", 20, 0, half);
        assert_eq!(
            lines.placements,
            vec![
                BoxedPlacement { ch: 'A', x: 0, y: 0, advance: 10 },
                BoxedPlacement { ch: 'B', x: 10, y: 0, advance: 10 },
                BoxedPlacement { ch: 'C', x: 0, y: 20, advance: 10 },
                BoxedPlacement { ch: 'D', x: 10, y: 20, advance: 10 },
            ]
        );
        assert_eq!((lines.width, lines.height), (20, 40));
        let wrapped = layout_boxed_text("ABC", 20, 25, |_| 10);
        assert_eq!(
            wrapped.placements,
            vec![
                BoxedPlacement { ch: 'A', x: 0, y: 0, advance: 10 },
                BoxedPlacement { ch: 'B', x: 10, y: 0, advance: 10 },
                BoxedPlacement { ch: 'C', x: 0, y: 20, advance: 10 },
            ]
        );
        assert_eq!((wrapped.width, wrapped.height), (20, 40));
        let leading = layout_boxed_text("ABC", 20, 5, |_| 10);
        assert_eq!(
            leading.placements.iter().map(|p| p.y).collect::<Vec<_>>(),
            vec![0, 20, 40]
        );
        assert_eq!(leading.width, 10);
        let mixed = layout_boxed_text("Aあ", 20, 0, half);
        assert_eq!((mixed.width, mixed.height), (30, 20));
        let trailing = layout_boxed_text("A\n", 20, 0, half);
        assert_eq!(trailing.placements.len(), 1);
        assert_eq!((trailing.width, trailing.height), (10, 40));
        let proportional = layout_boxed_text("AB", 20, 0, |ch| if ch == 'A' { 7 } else { 13 });
        assert_eq!(
            proportional.placements.iter().map(|p| p.x).collect::<Vec<_>>(),
            vec![0, 7]
        );
        assert_eq!(proportional.width, 20);
        assert_eq!(fontout_font_height(0), 20);
        assert_eq!(fontout_font_height(16), 16);

        let mut renderer = TextRenderer::disabled();
        renderer.font_locate(3, 0, 5, 7);
        renderer.fontout_set_style(3, b"F", 20, 10, 25, 0);
        let mut pixels = vec![0u8; 200 * 200 * 4];
        renderer.render_fontout_unicode_scaled(
            3,
            "AB\nCD",
            FontoutBox { width: None, height: None, alignment: None },
            200,
            200,
            &mut pixels,
            1,
        );
        assert_eq!(renderer.fontout_current(3).x, 25);
        renderer.render_fontout_unicode_scaled(
            3,
            "AB\nCD",
            FontoutBox { width: Some(30), height: Some(60), alignment: Some(-2) },
            200,
            200,
            &mut pixels,
            1,
        );
        assert_eq!(renderer.fontout_current(3).x, 45);
    }

    #[test]
    fn user_font_priority_and_fallback_lookup() {
        let user = crate::fontpatch::test_support::minimal_ttf(&['B']);
        let game = crate::fontpatch::test_support::minimal_ttf(&['A', 'B']);
        let renderer = TextRenderer::from_ordered_font_bytes(
            vec![user.clone(), game.clone()],
            false,
        )
        .unwrap();
        assert_eq!(renderer.font_count(), 2);
        assert_eq!(renderer.font_index('B'), Some(0));
        assert_eq!(renderer.font_index('A'), Some(1));

        let reversed = TextRenderer::from_ordered_font_bytes(vec![game, user], false)
            .unwrap();
        assert_eq!(reversed.font_index('B'), Some(0));
        assert_eq!(reversed.font_index('A'), Some(0));

        let mut renderer = TextRenderer::from_font_bytes(
            crate::fontpatch::test_support::minimal_ttf(&['A']),
            vec![crate::fontpatch::test_support::minimal_ttf(&['B'])],
        )
        .unwrap();
        assert_eq!(renderer.font_index('B'), Some(1));
        renderer
            .prepend_font_bytes(crate::fontpatch::test_support::minimal_ttf(&['A', 'B']))
            .unwrap();
        assert_eq!(renderer.font_count(), 3);
        assert_eq!(renderer.font_index('A'), Some(0));
        assert_eq!(renderer.font_index('B'), Some(0));
        assert!(renderer.prepend_font_bytes(b"not a font".to_vec()).is_err());
        assert_eq!(renderer.font_count(), 3);

        let paths = merge_font_paths(
            &[PathBuf::from("patch-a.ttf"), PathBuf::from("patch-b.ttf")],
            Some(PathBuf::from("game.ttf")),
            Some(PathBuf::from("system.ttc")),
        );
        assert_eq!(
            paths,
            vec![
                PathBuf::from("patch-a.ttf"),
                PathBuf::from("patch-b.ttf"),
                PathBuf::from("game.ttf"),
                PathBuf::from("system.ttc"),
            ]
        );
        let deduped = merge_font_paths(
            &[PathBuf::from("system.ttc")],
            None,
            Some(PathBuf::from("system.ttc")),
        );
        assert_eq!(deduped, vec![PathBuf::from("system.ttc")]);
    }

    #[test]
    fn font_weight_sets_default_pseudo_bold() {
        let mut renderer = TextRenderer::disabled();
        let glyph = PendingGlyph {
            ch: 'A',
            x: 0,
            y: 0,
            size: 20.0,
            horizontal_scale: 1.0,
            vertical_scale: 1.0,
            advance: 10,
            foreground: 0,
            background: -1,
            pseudo_bold: false,
            page_index: 0,
            script: FontScript::Japanese,
        };
        assert!(!renderer.dilate_for(&glyph));
        renderer.set_font_weight(599);
        assert!(!renderer.default_pseudo_bold());
        assert!(!renderer.dilate_for(&glyph));
        renderer.set_font_weight(600);
        assert!(renderer.default_pseudo_bold());
        assert!(renderer.dilate_for(&glyph));
        renderer.set_font_weight(100);
        assert!(!renderer.default_pseudo_bold());
        assert!(!renderer.dilate_for(&glyph));
        renderer.set_default_pseudo_bold(true);
        assert!(renderer.dilate_for(&glyph));
        let mut bold = glyph;
        bold.pseudo_bold = true;
        renderer.set_default_pseudo_bold(false);
        assert!(renderer.dilate_for(&bold));
    }

    #[test]
    fn char_restore_changes_glyphs_but_not_source_text() {
        let mut renderer = TextRenderer::disabled();
        renderer.set_char_restore(crate::char_restore::CharRestore::new(vec![
            ('亜', '你'),
            ('唖', '\u{200B}'),
            ('「', '「'),
        ]));
        renderer.configure(1, 0, 0, 400, 400);
        let bytes = encoding_rs::SHIFT_JIS.encode("「亜唖亜").0;
        // 返回值供历史等逻辑使用，保持脚本原文。
        assert_eq!(renderer.consume_line(&bytes), "「亜唖亜");
        let drawn: String = renderer.dialogue.pending.iter().map(|g| g.ch).collect();
        assert_eq!(drawn, "「你你");
        assert!(renderer
            .dialogue
            .pending
            .iter()
            .all(|g| g.script == FontScript::SimplifiedChinese));
        renderer.dialogue.pending.clear();
        let bytes = encoding_rs::SHIFT_JIS.encode("亜です").0;
        renderer.consume_line(&bytes);
        let drawn: String = renderer.dialogue.pending.iter().map(|g| g.ch).collect();
        assert_eq!(drawn, "亜です");
        assert_eq!(renderer.dialogue.pending[0].script, FontScript::Japanese);
    }

    #[test]
    fn shadow_layers_clip_to_cell() {
        let mut pixels = vec![0u8; 10 * 10 * 4];
        let mask = vec![255u8; 16];
        assert!(blend_mask(
            &mut pixels,
            10,
            10,
            5,
            5,
            4,
            4,
            &mask,
            0x00FF_FFFF,
            Some((0, 0, 7, 7)),
        ));
        let alpha = |x: usize, y: usize| pixels[(y * 10 + x) * 4 + 3];
        assert_eq!(alpha(6, 6), 255);
        assert_eq!(alpha(7, 5), 0);
        assert_eq!(alpha(5, 7), 0);
        assert_eq!(intersect_bounds((0, 0, 10, 10), Some((2, 2, 5, 5))), Some((2, 2, 5, 5)));
        assert_eq!(intersect_bounds((0, 0, 2, 2), Some((2, 2, 5, 5))), None);
    }

    #[test]
    fn transform_inline_bytes_preserves_sjis_0x7c_trail_bytes() {
        // 0x81 0x75 = 「, 0x81 0x7C = － (CP932 全角减号，尾字节 0x7C == '|'), 0x83 0x7C = ポ,
        // 单字节 '|' 仍应替换为空格 ' '，0x81 0xF1 仍应转为全角空格 0x81 0x40。
        let raw: &[u8] = &[
            0x81, 0x75, // 「
            0x81, 0x7C, // －
            0x83, 0x7C, // ポ
            b'|',       // ASCII '|' -> ' '
            0x81, 0xF1, // -> 0x81 0x40 (全角空格)
        ];
        let transformed = transform_inline_bytes(raw);
        assert_eq!(
            transformed,
            vec![0x81, 0x75, 0x81, 0x7C, 0x83, 0x7C, b' ', 0x81, 0x40]
        );
        let (decoded, _, had_errors) = encoding_rs::SHIFT_JIS.decode(&transformed);
        assert!(!had_errors, "decoded had replacement errors: {decoded:?}");
        assert!(!decoded.contains('\u{FFFD}'), "decoded contained U+FFFD: {decoded:?}");
        assert_eq!(decoded, "「－ポ \u{3000}");
    }

    #[test]
    fn area_resample_preserves_vertical_stems_and_conserves_coverage() {
        // 合成 4 倍高分辨率遮罩：宽 40、高 40，含两道 4px 宽（等效 1px 逻辑竖笔）的竖线
        let src_w = 40usize;
        let src_h = 40usize;
        let mut src = vec![0u8; src_w * src_h];
        for y in 4..36 {
            for x in 4..8 {
                src[y * src_w + x] = 255;
            }
            for x in 28..32 {
                src[y * src_w + x] = 255;
            }
        }
        let src_sum: f64 = src.iter().map(|&v| f64::from(v)).sum();

        for &h_scale in &[0.5f32, 0.69, 0.85, 0.9, 1.0, 1.35, 2.0] {
            for &v_scale in &[0.65f32, 0.89, 1.0, 1.5] {
                let fx = h_scale / 4.0;
                let fy = v_scale / 4.0;
                let raster = resample_mask_area(src_w, src_h, 3.0, -2.0, &src, fx, fy);
                assert!(raster.width > 0 && raster.height > 0);

                // 1. 总覆盖量近似守恒：sum(out) ≈ sum(src) * fx * fy
                let out_sum: f64 = raster.mask.iter().map(|&v| f64::from(v)).sum();
                let expected_sum = src_sum * f64::from(fx) * f64::from(fy);
                let rel_err = (out_sum - expected_sum).abs() / expected_sum.max(1.0);
                assert!(
                    rel_err < 0.03,
                    "coverage drift at h={h_scale} v={v_scale}: out={out_sum} expected={expected_sum}"
                );

                // 2. 两道竖笔在任意缩放系数下都不得丢笔（左右半区中行均存在非零像素）
                let mid_y = raster.height / 2;
                let mid_row = &raster.mask[mid_y * raster.width..(mid_y + 1) * raster.width];
                let split = raster.width / 2;
                let left_peak = mid_row[..split].iter().copied().max().unwrap_or(0);
                let right_peak = mid_row[split..].iter().copied().max().unwrap_or(0);
                // 0.5 缩放且跨像素边界（1:3 分摊）时，单像素峰值为 3/8*255 ≈ 96
                assert!(
                    left_peak >= 80 && right_peak >= 80,
                    "dropped vertical stem at h={h_scale} v={v_scale}: left={left_peak} right={right_peak}"
                );

                // 3. anti=false 阈值化后两道竖笔同样保留
                let mut hard = raster.mask.clone();
                let min_scale = h_scale.min(v_scale).clamp(0.5, 1.0);
                let cutoff = (128.0 * min_scale).round().clamp(48.0, 128.0) as u8;
                threshold_mask_with_cutoff(&mut hard, cutoff);
                let hard_row = &hard[mid_y * raster.width..(mid_y + 1) * raster.width];
                assert!(
                    hard_row[..split].contains(&255) && hard_row[split..].contains(&255),
                    "anti=false dropped vertical stem at h={h_scale} v={v_scale}"
                );
            }
        }
    }

    #[test]
    fn script_preference_selects_jp_sc_with_fallback_and_isolated_cache() {
        let sc = crate::fontpatch::test_support::minimal_ttf(&['A', 'B', 'C']);
        let jp = crate::fontpatch::test_support::minimal_ttf(&['A', 'B', 'D']);
        let mut renderer =
            TextRenderer::from_ordered_font_bytes(vec![sc, jp], false).unwrap();
        renderer.set_script_font_indices(Some(0), Some(1));

        // 共有字符按来源选择主字体
        assert_eq!(renderer.font_index_for('A', FontScript::SimplifiedChinese), Some(0));
        assert_eq!(renderer.font_index_for('A', FontScript::Japanese), Some(1));
        // 缺字时互为回退（D 仅在 JP、C 仅在 SC）
        assert_eq!(renderer.font_index_for('D', FontScript::SimplifiedChinese), Some(1));
        assert_eq!(renderer.font_index_for('C', FontScript::Japanese), Some(0));

        // 缓存键包含 font 索引，同字符在 SC 与 JP 下不会串缓存
        let glyph_sc = PendingGlyph {
            ch: 'A',
            x: 0,
            y: 0,
            size: 20.0,
            horizontal_scale: 1.0,
            vertical_scale: 1.0,
            advance: 10,
            foreground: 0x00FF_FFFF,
            background: -1,
            pseudo_bold: false,
            page_index: 0,
            script: FontScript::SimplifiedChinese,
        };
        let glyph_jp = PendingGlyph {
            script: FontScript::Japanese,
            ..glyph_sc
        };
        let _ = renderer.cached_raster(0, &glyph_sc, 1.0);
        let _ = renderer.cached_raster(1, &glyph_jp, 1.0);
        assert_eq!(renderer.glyph_cache.len(), 2);

        // 补丁/用户字体前置后始终最优先，且内置索引自动顺移
        let patch = crate::fontpatch::test_support::minimal_ttf(&['B']);
        renderer.prepend_font_bytes(patch).unwrap();
        assert_eq!(renderer.font_index_for('B', FontScript::Japanese), Some(0));
        assert_eq!(renderer.font_index_for('B', FontScript::SimplifiedChinese), Some(0));
        assert_eq!(renderer.font_index_for('A', FontScript::SimplifiedChinese), Some(1));
        assert_eq!(renderer.font_index_for('A', FontScript::Japanese), Some(2));
        assert_eq!(renderer.font_index_for('D', FontScript::SimplifiedChinese), Some(2));
        assert_eq!(renderer.font_index_for('C', FontScript::Japanese), Some(1));
    }

    #[test]
    fn consume_line_and_localized_line_tag_script_without_changing_layout() {
        let mut renderer = TextRenderer::disabled();
        renderer.configure(1, 20, 30, 200, 200);
        renderer.consume_line(&[0x82, 0xA0, b'A']);
        renderer.consume_localized_line(&[
            crate::patch::LocalizedToken::Text("中B".to_string()),
        ]);
        let actual: Vec<(char, i32, i32, i32, FontScript)> = renderer
            .dialogue
            .pending
            .iter()
            .map(|g| (g.ch, g.x, g.y, g.advance, g.script))
            .collect();
        assert_eq!(
            actual,
            vec![
                ('あ', 20, 30, 24, FontScript::Japanese),
                ('A', 44, 30, 12, FontScript::Japanese),
                ('中', 56, 30, 24, FontScript::SimplifiedChinese),
                ('B', 80, 30, 12, FontScript::SimplifiedChinese),
            ]
        );
    }

    #[test]
    fn lazy_script_fonts_match_eager_selection_and_load_on_demand() {
        let dir = std::env::temp_dir().join(format!(
            "majiro_lazy_font_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let sc_path = dir.join("sc.ttf");
        let jp_path = dir.join("jp.ttf");
        let extra_path = dir.join("extra.ttf");
        let sc_bytes = crate::fontpatch::test_support::minimal_ttf(&['A', 'B', 'C']);
        let jp_bytes = crate::fontpatch::test_support::minimal_ttf(&['A', 'B', 'D']);
        let extra_bytes = crate::fontpatch::test_support::minimal_ttf(&['E']);
        std::fs::write(&sc_path, &sc_bytes).unwrap();
        std::fs::write(&jp_path, &jp_bytes).unwrap();
        std::fs::write(&extra_path, &extra_bytes).unwrap();

        // 构造带懒加载 SC 与兜底字体的渲染器（初始仅立即加载 JP）
        let jp_font = Font::from_bytes(jp_bytes.clone(), FontSettings::default()).unwrap();
        let mut lazy = TextRenderer::from_lazy_fonts(
            vec![
                LazyFont::pending(sc_path.clone()),
                LazyFont::loaded(jp_font),
                LazyFont::pending(extra_path.clone()),
            ],
            Some(jp_path.clone()),
        );
        lazy.set_script_font_indices(Some(0), Some(1));

        // 构造全量立即加载的对照组
        let mut eager = TextRenderer::from_ordered_font_bytes(
            vec![sc_bytes, jp_bytes, extra_bytes],
            false,
        )
        .unwrap();
        eager.set_script_font_indices(Some(0), Some(1));

        // 初始状态：只有 JP 已加载，SC 与兜底均未加载
        assert!(!lazy.fonts[0].is_loaded());
        assert_eq!(lazy.fonts[0].load_attempts(), 0);
        assert!(lazy.fonts[1].is_loaded());
        assert!(!lazy.fonts[2].is_loaded());
        assert_eq!(lazy.fonts[2].load_attempts(), 0);

        // 查询 JP 已有字符：不触发 SC 或兜底加载，且与对照组一致
        for ch in ['A', 'B', 'D'] {
            assert_eq!(
                lazy.font_index_for(ch, FontScript::Japanese),
                eager.font_index_for(ch, FontScript::Japanese)
            );
        }
        assert!(!lazy.fonts[0].is_loaded());
        assert_eq!(lazy.fonts[0].load_attempts(), 0);
        assert!(!lazy.fonts[2].is_loaded());

        // 查询 JP 缺失、SC 有的字符 'C'：触发 SC 懒加载，仍不加载兜底
        assert_eq!(
            lazy.font_index_for('C', FontScript::Japanese),
            eager.font_index_for('C', FontScript::Japanese)
        );
        assert!(lazy.fonts[0].is_loaded());
        assert_eq!(lazy.fonts[0].load_attempts(), 1);
        assert!(!lazy.fonts[2].is_loaded());

        // 查询 SC 与 JP 均缺失、兜底有的字符 'E'：触发兜底懒加载
        assert_eq!(
            lazy.font_index_for('E', FontScript::Japanese),
            eager.font_index_for('E', FontScript::Japanese)
        );
        assert!(lazy.fonts[2].is_loaded());
        assert_eq!(lazy.fonts[2].load_attempts(), 1);

        // 两种脚本下的全部选择结果与立即加载完全一致
        for script in [FontScript::Japanese, FontScript::SimplifiedChinese] {
            for ch in ['A', 'B', 'C', 'D', 'E', 'Z'] {
                assert_eq!(
                    lazy.font_index_for(ch, script),
                    eager.font_index_for(ch, script),
                    "mismatch for {ch:?} in {script:?}"
                );
            }
        }

        // 同时验证 load_with_script_fonts 入口在 Japanese 初始模式下不提前加载 SC
        let loaded = TextRenderer::load_with_script_fonts(
            Some(&sc_path),
            Some(&jp_path),
            FontScript::Japanese,
            &[],
        )
        .unwrap();
        assert!(!loaded.fonts[0].is_loaded());
        assert!(loaded.fonts[1].is_loaded());
        if loaded.fonts.len() > 2 {
            assert!(!loaded.fonts[2].is_loaded());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lazy_font_failure_retries_only_once() {
        let dir = std::env::temp_dir().join(format!(
            "majiro_lazy_fail_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let bad_path = dir.join("corrupt.ttf");
        std::fs::write(&bad_path, b"not a valid font file").unwrap();

        let jp_bytes = crate::fontpatch::test_support::minimal_ttf(&['A']);
        let jp_font = Font::from_bytes(jp_bytes, FontSettings::default()).unwrap();
        let mut renderer = TextRenderer::from_lazy_fonts(
            vec![LazyFont::pending(bad_path), LazyFont::loaded(jp_font)],
            None,
        );
        renderer.set_script_font_indices(Some(0), Some(1));

        // 多次查询缺失字符：坏字体只尝试加载一次，不反复重试，并安全回退到可用字体
        for _ in 0..5 {
            assert_eq!(
                renderer.font_index_for('Z', FontScript::SimplifiedChinese),
                Some(1)
            );
        }
        assert_eq!(renderer.fonts[0].load_attempts(), 1);
        assert!(renderer.fonts[0].get().is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}


