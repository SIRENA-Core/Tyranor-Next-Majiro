//! Opt-in logical dialogue for embedded hosts. Keep the native console,
//! history and the typewriter's source and destination pixels untouched.
use super::*;
mod checkpoint;
use crate::text::DialogSnapshot;

#[derive(Clone, Debug, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Dialogue {
    pub sequence: u64,
    pub script: String,
    pub speaker: Option<String>,
    pub text: String,
}

struct Layer {
    handle: u32,
    offset: [i32; 2],
    clean: Page,
}
struct Active {
    source: u32,
    rect: [i32; 4],
    layout: DialogSnapshot,
    layer: Layer,
    line: Dialogue,
}
#[derive(Default)]
pub(super) struct Capture {
    sequence: u64,
    pending: bool,
    script: String,
    pub(super) speaker: Option<String>,
    active: Option<Active>,
}

impl Capture {
    pub(super) fn begin(&mut self, site: &vm::TextSite) {
        self.script = canonical_script_name(&site.script_name);
        self.pending = true;
    }
    pub(super) fn overflow(&mut self) {
        self.pending = true;
        self.active = None;
    }
}

impl EngineHost {
    /// Opt in before bootstrap. Windowed hosts pay no snapshot cost by default.
    pub fn with_dialogue_capture(mut self) -> Self {
        self.capture = Some(Capture::default());
        self
    }

    pub(super) fn clear_dialogue(&mut self) {
        if let Some(c) = &mut self.capture {
            c.active = None;
            c.pending = false;
            c.speaker = None;
        }
    }

    pub(super) fn capture_pending_dialogue(&mut self, target: u32) {
        let Some(c) = self.capture.as_mut().filter(|c| c.pending) else {
            return;
        };
        let Some((text, layout, rect)) = self.text_renderer.pending_dialogue() else {
            return;
        };
        c.pending = false;
        let source = base_page_handle(target);
        let Some(clean) = self.pages.get(&source) else {
            return;
        };
        if text.trim().is_empty() || rect[2] <= 0 || rect[3] <= 0 {
            return;
        }
        c.sequence = c.sequence.wrapping_add(1);
        let speaker = c.speaker.take();
        if let Some(active) = &mut c.active {
            if active.source == source
                && active.rect == rect
                && active.line.script == c.script
                && speaker.is_none()
                && layout.follows(&active.layout)
            {
                active.line.text.push('\n');
                active.line.text.push_str(&text);
                active.line.sequence = c.sequence;
                return;
            }
        }
        c.active = Some(Active {
            source,
            rect,
            layout,
            layer: Layer {
                handle: source,
                offset: [0, 0],
                clean: clean.clone(),
            },
            line: Dialogue {
                sequence: c.sequence,
                script: c.script.clone(),
                speaker,
                text,
            },
        });
    }

    // Some games reveal text by copying narrow strips from an offscreen page.
    // Capture the destination before its first strip, not once per character.
    pub(super) fn capture_copy(
        &mut self,
        src: u32,
        [x, y, w, h]: [i32; 4],
        dst: u32,
        to: [i32; 2],
    ) {
        let Some(a) = self.capture.as_mut().and_then(|c| c.active.as_mut()) else {
            return;
        };
        let dst = base_page_handle(dst);
        let [l, t, width, height] = a.rect;
        if base_page_handle(src) != a.source
            || a.layer.handle != a.source
            || dst == a.source
            || w <= 0
            || h <= 0
            || x >= l.saturating_add(width)
            || y >= t.saturating_add(height)
            || x.saturating_add(w) <= l
            || y.saturating_add(h) <= t
        {
            return;
        }
        if let Some(clean) = self.pages.get(&dst) {
            a.layer = Layer {
                handle: dst,
                offset: [to[0].saturating_sub(x), to[1].saturating_sub(y)],
                clean: clean.clone(),
            };
        }
    }

    pub(super) fn forget_dialogue_page(&mut self, handle: u32) {
        if self
            .capture
            .as_ref()
            .and_then(|c| c.active.as_ref())
            .is_some_and(|a| a.source == handle || a.layer.handle == handle)
        {
            self.clear_dialogue();
        }
    }

    pub fn dialogue(&self) -> Option<&Dialogue> {
        let a = self.capture.as_ref()?.active.as_ref()?;
        self.presented_scene.as_ref()?.pages.get(&a.layer.handle)?;
        Some(&a.line)
    }

    /// A complete logical frame, independent of incremental page uploads.
    /// Passing None always returns the exact native presentation.
    pub fn dialogue_frame(
        &mut self,
        text: Option<&str>,
        rgba: bool,
    ) -> Option<(RenderFrame, Option<Arc<Vec<u8>>>)> {
        let mut scene = self.presented_scene.clone()?;
        if let Some(text) = text {
            let a = self.capture.as_ref()?.active.as_ref()?;
            let page = scene.pages.get_mut(&a.layer.handle)?;
            let clean = &a.layer.clean;
            if (page.width, page.height) != (clean.width, clean.height) {
                return None;
            }
            let [x, y, w, h] = a.rect;
            let [dx, dy] = a.layer.offset;
            let left = x.saturating_add(dx);
            let top = y.saturating_add(dy);
            let x0 = left.clamp(0, page.width as i32) as usize;
            let x1 = left.saturating_add(w).clamp(0, page.width as i32) as usize;
            let pixels = Arc::make_mut(&mut page.pixels);
            for row in top.max(0)..top.saturating_add(h).min(page.height as i32) {
                let base = row as usize * page.width as usize;
                let range = (base + x0) * 4..(base + x1) * 4;
                pixels[range.clone()].copy_from_slice(&clean.pixels[range]);
            }
            self.text_renderer.paint_translation(
                &a.layout,
                a.layer.offset,
                text,
                page.width,
                page.height,
                pixels,
            );
        }
        let pixels = if rgba {
            Some(compose_presented_scene_snapshot(&scene, self.internal_w, self.internal_h)?.pixels)
        } else {
            None
        };
        let pages = scene
            .pages
            .into_iter()
            .map(|(handle, p)| RenderPage {
                handle,
                debug_name: None,
                revision: p.revision,
                width: p.width,
                height: p.height,
                presentation_seed: p.pixels.clone(),
                pixels: p.pixels,
                presentation: None,
            })
            .collect();
        Some((
            RenderFrame {
                pages,
                display_page: scene.display_page,
                quads: scene.quads,
                viewport_offset: self.viewport_offset,
                ..Default::default()
            },
            pixels,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_is_optional_and_uses_logical_pages() {
        let mut host = EngineHost::new(Vfs::from_memory(vec![]).unwrap());
        assert!(host.capture.is_none());
        host = host.with_dialogue_capture();
        let target = host.page_create(320, 120, false);
        host.display_page = Some(target);
        let site = vm::TextSite {
            script_name: b"folder/Story.mjo".to_vec(),
            render_offset: 7,
            code_crc32: 0,
        };
        host.text_configure(target, 0, 0, 80, 120);
        host.text_speaker(b"Example");
        host.text_line(&site, b"Hello world");
        host.text_render();
        host.render_dirty = true;
        host.take_render_frame().unwrap();
        let first = host.dialogue().unwrap().clone();
        assert_eq!(first.script, "story");
        assert_eq!(first.speaker.as_deref(), Some("Example"));
        assert_eq!(first.text, "Hello world");
        host.text_render();
        assert_eq!(host.dialogue(), Some(&first));
        host.text_control(&vm::text::ControlCode {
            kind: vm::text::ControlCodeKind::PageClear,
            payload: vec![],
        });
        assert!(host.dialogue().is_none());
        host.text_configure(target, 0, 0, 80, 120);
        host.text_line(&site, b"Hello world");
        host.text_render();
        let next = host.dialogue().unwrap();
        assert!(next.sequence > first.sequence);
        assert!(next.speaker.is_none());
    }
}
