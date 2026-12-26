use super::*;
use engine::storage::{MemoryStore, SaveStore};
use formats::save::*;
use std::{sync::Arc, time::Duration};

fn section<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (prefix, tail) = input.split_at_checked(4)?;
    let size = u32::from_le_bytes(prefix.try_into().ok()?) as usize;
    let (data, tail) = tail.split_at_checked(size)?;
    *input = tail;
    Some(data)
}

impl CoreSession {
    /// Self-contained native checkpoint and original presentation, only at
    /// script-provided save points. No filesystem writes or scheduler steps.
    pub fn checkpoint(&self) -> Result<Option<Vec<u8>>, String> {
        let Some((save, mut system, marks)) = self.vm.embedded_save() else {
            return Ok(None);
        };
        if self.boot_phase != BootPhase::Game {
            return Ok(None);
        }
        let Some(view) = self.host.checkpoint_view() else {
            return Ok(None);
        };
        self.host.checkpoint_system(&mut system);
        let mut out = b"MJC1".to_vec();
        out.extend(crc32(self.vm.script_code(self.start_script_idx)).to_le_bytes());
        let error = |e: SaveError| e.to_string();
        for bytes in [
            write_sav_with_layout(&mut save.clone(), &self.profile.sav).map_err(error)?,
            write_mss(&mut system).map_err(error)?,
            write_readmarks(&marks).map_err(error)?,
            view,
        ] {
            out.extend(
                u32::try_from(bytes.len())
                    .map_err(|_| "checkpoint too large")?
                    .to_le_bytes(),
            );
            if out.len() + bytes.len() > 128 * 1024 * 1024 {
                return Err("checkpoint too large".into());
            }
            out.extend(bytes);
        }
        Ok(Some(out))
    }

    /// Stage a fresh session. Run only the game's initialization entry to pin
    /// callbacks/resources. HOT_RESET and story execution wait for advance().
    pub fn from_checkpoint(
        mut host: EngineHost,
        profile: &GameProfile,
        budget: usize,
        elapsed: Duration,
        bytes: &[u8],
    ) -> Result<Self, String> {
        let bad = "invalid Majiro checkpoint";
        if bytes.len() > 128 * 1024 * 1024 {
            return Err(bad.into());
        }
        let mut data = bytes.strip_prefix(b"MJC1").ok_or(bad)?;
        let (entry, tail) = data.split_at_checked(4).ok_or(bad)?;
        data = tail;
        let native = section(&mut data).ok_or(bad)?;
        let system = section(&mut data).ok_or(bad)?;
        let marks = section(&mut data).ok_or(bad)?;
        let view = section(&mut data).ok_or(bad)?;
        if !data.is_empty() || SavLayout::detect(native) != Some(profile.sav) {
            return Err(bad.into());
        }
        let save = read_sav_with_layout(native, &profile.sav).map_err(|e| e.to_string())?;
        read_mss(system).map_err(|e| e.to_string())?;
        read_readmarks(marks).map_err(|e| e.to_string())?;
        let store = Arc::new(MemoryStore::new());
        store.write("majiro_system.mss", system)?;
        store.write("majiro_readmark.mss", marks)?;
        host.set_save_store(store);
        let mut core = Self::bootstrap(host, profile, budget)?;
        if entry != crc32(core.vm.script_code(core.start_script_idx)).to_le_bytes() {
            return Err(bad.into());
        }
        core.host.set_active_time(elapsed);
        core.vm.set_schedule_wall_slice(None);
        for _ in 0..256 {
            if core.boot_phase != BootPhase::Init {
                break;
            }
            let outcome = core.drive(|_, _| {}, true)?;
            if outcome.exit {
                return Err(bad.into());
            }
        }
        if core.boot_phase != BootPhase::Game {
            return Err("initialization did not complete".into());
        }
        core.vm
            .restore_embedded_save(core.host.as_mut(), save)
            .map_err(|e| e.to_string())?;
        core.host.restore_checkpoint_view(view).ok_or(bad)?;
        core.post_load_refresh_pending = true;
        Ok(core)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn section_bounds_and_trailing_bytes() {
        assert!(section(&mut &[0, 0, 0][..]).is_none());
        assert!(section(&mut &[255; 4][..]).is_none());
        let mut input = &[1, 0, 0, 0, 5, 6][..];
        assert_eq!(section(&mut input), Some(&[5][..]));
        assert_eq!(input, &[6]);
    }
}
