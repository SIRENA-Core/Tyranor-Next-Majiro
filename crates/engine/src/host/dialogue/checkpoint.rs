//! The last logical presentation is independent of native HOT_RESET. Keep
//! only visible CPU pages plus the clean dialogue layer. Never store GPU state.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct View {
    canvas: (u32, u32),
    viewport: (i32, i32),
    display: Option<u32>,
    quads: Vec<RenderQuad>,
    pages: Vec<(u32, u32, u32)>,
    dialogue: Option<Text>,
}
#[derive(Serialize, Deserialize)]
struct Text {
    source: u32,
    line: Dialogue,
    rect: [i32; 4],
    layout: DialogSnapshot,
    handle: u32,
    offset: [i32; 2],
}

fn page(data: &mut &[u8], width: u32, height: u32) -> Option<Page> {
    if width == 0 || height == 0 {
        return None;
    }
    let len = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    let (rgba, rest) = data.split_at_checked(len)?;
    *data = rest;
    let pixels = Arc::new(rgba.to_vec());
    Some(Page {
        width,
        height,
        presentation_seed: pixels.clone(),
        pixels,
        presentation: None,
        indexed_samples: None,
        indexed_palette: None,
        revision: 0,
        alpha_masked: false,
        draw_mode: 0,
    })
}

impl EngineHost {
    pub fn checkpoint_system(&self, system: &mut formats::save::MssFile) {
        let mut hashes = self.picture_hashes.iter().copied().collect::<Vec<_>>();
        hashes.sort_unstable();
        system.set_picture_hashes(hashes);
    }
    pub fn checkpoint_view(&self) -> Option<Vec<u8>> {
        if self.movie.is_active() {
            return None;
        }
        let scene = self.presented_scene.as_ref()?;
        let active = self
            .capture
            .as_ref()
            .and_then(|c| c.active.as_ref())
            .filter(|a| scene.pages.contains_key(&a.layer.handle));
        let mut pages: Vec<_> = scene
            .pages
            .iter()
            .map(|(&id, p)| (id, p.width, p.height))
            .collect();
        pages.sort_unstable();
        let view = View {
            canvas: (self.internal_w, self.internal_h),
            viewport: self.viewport_offset,
            display: scene.display_page,
            quads: scene.quads.clone(),
            pages,
            dialogue: active.map(|a| Text {
                source: a.source,
                line: a.line.clone(),
                rect: a.rect,
                layout: a.layout.clone(),
                handle: a.layer.handle,
                offset: a.layer.offset,
            }),
        };
        let meta = serde_json::to_vec(&view).ok()?;
        if meta.len() > 4 * 1024 * 1024 {
            return None;
        }
        let mut out = (meta.len() as u32).to_le_bytes().to_vec();
        out.extend(meta);
        for (id, _, _) in view.pages {
            let p = &scene.pages[&id];
            if out.len() + p.pixels.len() > 128 * 1024 * 1024 {
                return None;
            }
            out.extend_from_slice(&p.pixels);
        }
        if let Some(a) = active {
            let p = &scene.pages[&a.layer.handle];
            if (p.width, p.height) != (a.layer.clean.width, a.layer.clean.height)
                || out.len() + p.pixels.len() > 128 * 1024 * 1024
            {
                return None;
            }
            out.extend_from_slice(&a.layer.clean.pixels);
        }
        Some(out)
    }

    pub fn restore_checkpoint_view(&mut self, bytes: &[u8]) -> Option<()> {
        let (prefix, bytes) = bytes.split_at_checked(4)?;
        let len = u32::from_le_bytes(prefix.try_into().ok()?) as usize;
        if len > 4 * 1024 * 1024 {
            return None;
        }
        let (meta, mut data) = bytes.split_at_checked(len)?;
        let view: View = serde_json::from_slice(meta).ok()?;
        if view.canvas != (self.internal_w, self.internal_h) {
            return None;
        }
        let mut pages = HashMap::new();
        for (id, w, h) in view.pages {
            if pages.insert(id, page(&mut data, w, h)?).is_some() {
                return None;
            }
        }
        if view.display.is_some_and(|id| !pages.contains_key(&id))
            || view.quads.iter().any(|q| !pages.contains_key(&q.page))
        {
            return None;
        }
        let active = if let Some(t) = view.dialogue {
            let p = pages.get(&t.handle)?;
            if t.rect[2] <= 0 || t.rect[3] <= 0 {
                return None;
            }
            Some(Active {
                source: t.source,
                rect: t.rect,
                layout: t.layout,
                line: t.line,
                layer: Layer {
                    handle: t.handle,
                    offset: t.offset,
                    clean: page(&mut data, p.width, p.height)?,
                },
            })
        } else {
            None
        };
        if !data.is_empty() {
            return None;
        }
        if let Some(c) = &mut self.capture {
            c.sequence = active.as_ref().map_or(0, |a| a.line.sequence);
            c.active = active;
        }
        self.viewport_offset = view.viewport;
        self.presented_scene = Some(PresentedScene {
            pages,
            quads: view.quads,
            display_page: view.display,
        });
        Some(())
    }
}
