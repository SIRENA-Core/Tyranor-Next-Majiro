use engine::{profile::GameProfile, storage::MemoryStore, EngineHost, Vfs};
use shell::CoreSession;
use std::{path::PathBuf, sync::Arc, time::Duration};
use vm::host::Host;

#[test]
fn missing_script_is_recoverable() {
    let mut host = EngineHost::new(Vfs::from_memory(vec![]).unwrap());
    host.set_save_store(Arc::new(MemoryStore::new()));
    assert!(CoreSession::bootstrap(host, &GameProfile::OWARUSEKAI, 100).is_err());
}

#[test]
fn active_clock_is_per_host() {
    let mut host = EngineHost::new(Vfs::from_memory(vec![]).unwrap());
    for ms in [0, 25, 25, 52] {
        host.set_active_time(Duration::from_millis(ms));
        host.begin_scheduler_tick();
        assert_eq!(host.get_timestamp(), ms as i32);
    }
}

#[test]
#[ignore = "MAJIRO_ROOT and MAJIRO_FONT"]
fn real_core() {
    let root = PathBuf::from(std::env::var_os("MAJIRO_ROOT").unwrap());
    let font = PathBuf::from(std::env::var_os("MAJIRO_FONT").unwrap());
    let profile = shell::profile::resolve_game_profile("auto", &root, &root.join("savedata"));
    let mut vfs = Vfs::new(&root, &root);
    if let Some(priority) = profile.arc_priority {
        vfs = vfs.with_arc_priority(priority);
    }
    let mut host = EngineHost::with_profile(vfs, Some(&font), None, &profile).unwrap();
    host.set_save_store(Arc::new(MemoryStore::new()));
    let mut core = CoreSession::bootstrap(host, &profile, 1_000_000).unwrap();
    let mut count = 0;
    let mut sprites = 0;
    for tick in 0..180 {
        if tick % 30 == 29 {
            core.on_input(vm::host::Input::Click { x: 100, y: 100 });
        }
        let (outcome, frame) = core.advance(Duration::from_millis(tick * 33)).unwrap();
        if let Some(frame) = frame {
            count += 1;
            sprites += frame.quads.len();
            assert!(frame.display_page.is_some());
        }
        if outcome.exit {
            break;
        }
    }
    eprintln!(
        "{}x{} frames={count} sprites={sprites}",
        profile.internal_w, profile.internal_h
    );
    assert!(count > 1);
}

#[test]
#[ignore = "MAJIRO_ROOT and MAJIRO_FONT with an interactive story"]
fn dialogue_redraw_does_not_change_native_scene() {
    use vm::host::Input;
    let root = PathBuf::from(std::env::var_os("MAJIRO_ROOT").unwrap());
    let font = PathBuf::from(std::env::var_os("MAJIRO_FONT").unwrap());
    let profile = shell::profile::resolve_game_profile("auto", &root, &root.join("savedata"));
    let mut vfs = Vfs::new(&root, &root);
    if let Some(priority) = profile.arc_priority {
        vfs = vfs.with_arc_priority(priority);
    }
    let mut host = EngineHost::with_profile(vfs, Some(&font), None, &profile)
        .unwrap()
        .with_dialogue_capture();
    host.set_save_store(Arc::new(MemoryStore::new()));
    let mut core = CoreSession::bootstrap(host, &profile, 1_000_000).unwrap();
    let mut last = 0;
    let mut pages = 0;
    for tick in 0..360 {
        match tick % 30 {
            28 => core.on_input(Input::PointerMove { x: 260, y: 515 }),
            29 => core.on_input(Input::Click { x: 260, y: 515 }),
            _ => {}
        }
        core.advance(Duration::from_millis(tick * 33)).unwrap();
        let Some(line) = core.dialogue().cloned() else {
            continue;
        };
        if line.sequence == last {
            continue;
        }
        assert!(line.sequence > last && !line.text.trim().is_empty());
        last = line.sequence;
        let before = core.presented_pixels().unwrap();
        let (_, translated) = core.dialogue_frame(Some("Local test"), true).unwrap();
        assert!(translated.unwrap() != before);
        assert!(core.dialogue() == Some(&line));
        assert!(core.presented_pixels().unwrap() == before);
        assert!(core.dialogue_frame(None, true).unwrap().1.unwrap() == before);
        pages += 1;
        if pages >= 3 {
            break;
        }
    }
    eprintln!("dialogue pages {pages}");
    assert!(pages >= 2);
}

#[test]
#[ignore = "MAJIRO_ROOT and MAJIRO_FONT with a native save point"]
fn checkpoint_story() {
    use vm::host::Input;
    let root = PathBuf::from(std::env::var_os("MAJIRO_ROOT").unwrap());
    let font = PathBuf::from(std::env::var_os("MAJIRO_FONT").unwrap());
    let profile = shell::profile::resolve_game_profile("auto", &root, &root.join("savedata"));
    let open = || {
        let mut vfs = Vfs::new(&root, &root);
        if let Some(priority) = profile.arc_priority {
            vfs = vfs.with_arc_priority(priority);
        }
        let mut host = EngineHost::with_profile(vfs, Some(&font), None, &profile)
            .unwrap()
            .with_dialogue_capture();
        host.set_save_store(Arc::new(MemoryStore::new()));
        host
    };
    let mut core = CoreSession::bootstrap(open(), &profile, 1_000_000).unwrap();
    assert!(core.checkpoint().unwrap().is_none());
    let mut saved = false;
    let mut last = None;
    let mut expected = None;
    let mut restored = None;
    for tick in 0..850 {
        match tick % 30 {
            28 => core.on_input(Input::PointerMove { x: 260, y: 515 }),
            29 => core.on_input(Input::Click { x: 260, y: 515 }),
            _ => {}
        }
        let elapsed = Duration::from_millis(tick * 33);
        core.advance(elapsed).unwrap();
        let Some(line) = core.dialogue().cloned() else {
            continue;
        };
        if saved {
            if last.as_ref() != Some(&line.text) {
                if expected.is_none() {
                    expected = Some(line.text);
                    core = restored.take().unwrap();
                } else {
                    eprintln!(
                        "continued at {tick}, matches next {}",
                        expected.as_ref() == Some(&line.text)
                    );
                    assert!(expected.as_ref() == Some(&line.text));
                    return;
                }
            }
        } else if line.sequence >= 5 {
            let Some(data) = core.checkpoint().unwrap() else {
                continue;
            };
            eprintln!("checkpoint {} bytes tick {tick}", data.len());
            let pixels = core.presented_pixels().unwrap();
            let mut fresh =
                CoreSession::from_checkpoint(open(), &profile, 1_000_000, elapsed, &data).unwrap();
            assert!(fresh.checkpoint().unwrap().is_some());
            assert!(fresh.dialogue() == Some(&line));
            assert!(fresh.presented_pixels().unwrap() == pixels);
            let (_, translated) = fresh.dialogue_frame(Some("Local"), true).unwrap();
            assert!(translated.unwrap() != pixels);
            assert!(fresh.presented_pixels().unwrap() == pixels);
            last = Some(line.text);
            restored = Some(fresh);
            saved = true;
        }
    }
    panic!("no restored story progression, saved={saved}");
}
