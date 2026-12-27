#![cfg(feature = "session-video")]

use engine::{
    render_model::RenderMovieFrame,
    video::{MovieDriver, MoviePlaybackRange, MovieTarget},
    EngineHost, Vfs,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use vm::Host;

#[derive(Default)]
struct Probe {
    active: bool,
    texture: bool,
}

impl MovieDriver for Probe {
    fn play(
        &mut self,
        path: PathBuf,
        target: MovieTarget,
        range: MoviePlaybackRange,
        texture: bool,
    ) -> bool {
        // 只验证路径解析，不读取文件内容或启动解码器。
        assert!(path.ends_with("video.rs"));
        assert_eq!(target.visible, !texture);
        if texture {
            assert_eq!(range.from, Duration::from_millis(100));
            assert_eq!(range.to, Some(Duration::from_millis(300)));
            assert!(range.repeat);
        }
        self.active = true;
        self.texture = texture;
        true
    }
    fn set_volume(&mut self, _: i32) {}
    fn poll(&mut self) -> bool {
        false
    }
    fn is_active(&self) -> bool {
        self.active
    }
    fn is_texture_mode(&self) -> bool {
        self.texture
    }
    fn video_size(&self) -> Option<(u32, u32)> {
        Some((2, 1))
    }
    fn frame(&self) -> Option<RenderMovieFrame> {
        None
    }
    fn cleanup(&mut self) -> bool {
        *self = Self::default();
        false
    }
}

#[test]
fn private_drivers_keep_independent_waits_and_pages() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let make = || EngineHost::new(Vfs::new(root, root)).with_movie_driver(Box::<Probe>::default());
    let mut a = make();
    let mut b = make();
    a.movie_play(b"src/video.rs", true, 0, 0, 0, 0);
    assert!(a.movie_is_playing());
    assert!(!b.movie_is_playing());
    b.movie_texture_play(b"src/video.rs", true, 100, 300);
    assert_ne!(b.movie_frame_update(), 0);
    assert!(!b.movie_is_playing());
    b.movie_texture_stop();
    assert_eq!(b.movie_frame_update(), 0);
    assert!(a.movie_is_playing());
    a.movie_cleanup_present();
    assert!(!a.movie_is_playing());
}
