//! Public-API round-trip coverage for the save/system-save format layer.
//!
//! Writes synthetic saves through the public constructors and checks
//! byte-stable write -> read -> write cycles across `SavLayout::ALL`, plus the
//! metadata, description-patch and error paths.

use formats::save::{
    patch_sav_description_with_layout, read_mss, read_readmarks, read_sav, read_sav_meta_with_layout,
    read_sav_with_layout, write_mss, write_readmarks, write_sav, write_sav_with_layout,
    ArrayPayload, ComplexPayload, MssFile, ReadmarkRecord, SavFile, SavHeader, SavLayout,
    SaveError, ScriptStateEntry, SerValue, Thumbnail, MAGIC_MSS,
};
use std::sync::Arc;

fn expected_cstr(bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    if out.last() != Some(&0) {
        out.push(0);
    }
    out
}

fn sample_save(layout: &SavLayout) -> SavFile {
    let mut header = SavHeader::new(layout);
    header.description[..13].copy_from_slice(b"REMAJIRO 0001");
    for (index, byte) in header.header_gap.iter_mut().enumerate() {
        *byte = (index % 251) as u8;
    }
    for (index, byte) in header.audio_blob.iter_mut().enumerate() {
        *byte = (index % 241) as u8;
    }
    header.text_first_render = 1;
    header.thumb_w = 2;
    header.thumb_h = 2;
    for (index, byte) in header.text_state_blob.iter_mut().enumerate() {
        *byte = (index % 239) as u8;
    }
    let mut first = ScriptStateEntry::default();
    first.name[..10].copy_from_slice(b"START.MJO\0");
    first.ip_offset = 0x1234;
    first.refs = [1, 2, 3];
    first.frame_count = 7;
    first.extra_offsets = [10, 20, 30, 40, 50];
    let mut second = ScriptStateEntry::default();
    second.name[..8].copy_from_slice(b"LIB.MJO\0");
    second.ip_offset = 0x40;
    let thumbnail = Thumbnail {
        width: 2,
        height: 2,
        pixels_bgr: vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120],
        pixels_extra: (layout.thumb_pixel_size == 4).then(|| vec![1, 2, 3, 4]),
    };
    SavFile {
        header,
        thumbnail: Some(thumbnail),
        script_state: vec![first, second],
        global_slot_heads: vec![0x11, 0x22, 0x33, 0x44, 0x55],
        thread_slot_heads: vec![0x66],
        local_slot_heads: vec![0x77, 0x88],
        globals: vec![
            SerValue::Int(-7),
            SerValue::Float(3.25),
            SerValue::String(Arc::from(&b"\x83\x65\x83\x58\x83\x67"[..])),
            SerValue::Array(Arc::new(ArrayPayload {
                dims: [2, 1, 1],
                cells: vec![9, -11],
            })),
            SerValue::Complex(Arc::new(ComplexPayload {
                dims: [2, 1, 1],
                entries: vec![Some(Arc::from(&b"cell-0"[..])), None],
            })),
        ],
        thread_globals: vec![SerValue::Int(5)],
        locals: vec![
            SerValue::Float(-0.5),
            SerValue::String(Arc::from(&b"local\0"[..])),
        ],
    }
}

#[test]
fn sav_round_trips_byte_stable_across_all_public_layouts() {
    assert!(SavLayout::ALL.len() >= 3);
    for layout in SavLayout::ALL {
        let source = sample_save(&layout);
        let mut file = source.clone();
        let first = write_sav_with_layout(&mut file, &layout).expect("write save");
        assert_eq!(&first[..15], &layout.magic[..]);
        assert_eq!(SavLayout::for_magic(&first), Some(layout));
        assert_eq!(SavLayout::detect(&first), Some(layout));

        let parsed = read_sav_with_layout(&first, &layout).expect("read save");
        assert_eq!(parsed.header.description, source.header.description);
        assert_eq!(parsed.header.header_gap, source.header.header_gap);
        assert_eq!(parsed.header.audio_blob, source.header.audio_blob);
        assert_eq!(parsed.header.text_first_render, 1);
        assert_eq!(parsed.header.text_state_blob, source.header.text_state_blob);
        assert_eq!(parsed.header.global_count, 5);
        assert_eq!(parsed.header.thread_count, 1);
        assert_eq!(parsed.header.local_count, 2);
        assert_eq!(parsed.script_state.len(), 2);
        assert_eq!(parsed.script_state[0].ip_offset, 0x1234);
        assert_eq!(parsed.script_state[0].refs, [1, 2, 3]);
        assert_eq!(parsed.script_state[0].frame_count, 7);
        assert_eq!(parsed.script_state[0].extra_offsets, [10, 20, 30, 40, 50]);
        assert_eq!(parsed.script_state[1].ip_offset, 0x40);
        assert_eq!(parsed.global_slot_heads, vec![0x11, 0x22, 0x33, 0x44, 0x55]);
        assert_eq!(parsed.thread_slot_heads, vec![0x66]);
        assert_eq!(parsed.local_slot_heads, vec![0x77, 0x88]);
        assert_eq!(parsed.globals.len(), 5);
        assert!(matches!(parsed.globals[0], SerValue::Int(-7)));
        assert!(matches!(parsed.globals[1], SerValue::Float(f) if f == 3.25));
        match &parsed.globals[2] {
            SerValue::String(bytes) => {
                assert_eq!(&bytes[..], expected_cstr(b"\x83\x65\x83\x58\x83\x67"))
            }
            other => panic!("unexpected global[2]: {other:?}"),
        }
        match &parsed.globals[3] {
            SerValue::Array(array) => {
                assert_eq!(array.dims, [2, 1, 1]);
                assert_eq!(array.cells, vec![9, -11]);
            }
            other => panic!("unexpected global[3]: {other:?}"),
        }
        match &parsed.globals[4] {
            SerValue::Complex(complex) => {
                assert_eq!(complex.dims, [2, 1, 1]);
                assert_eq!(complex.entries[0].as_deref(), Some(&b"cell-0\0"[..]));
                assert!(complex.entries[1].is_none());
            }
            other => panic!("unexpected global[4]: {other:?}"),
        }
        assert!(matches!(parsed.thread_globals[0], SerValue::Int(5)));
        assert!(matches!(parsed.locals[0], SerValue::Float(f) if f == -0.5));
        match &parsed.locals[1] {
            SerValue::String(bytes) => assert_eq!(&bytes[..], b"local\0"),
            other => panic!("unexpected locals[1]: {other:?}"),
        }
        let thumbnail = parsed.thumbnail.as_ref().expect("thumbnail present");
        let source_thumb = source.thumbnail.as_ref().unwrap();
        assert_eq!((thumbnail.width, thumbnail.height), (2, 2));
        assert_eq!(thumbnail.pixels_bgr, source_thumb.pixels_bgr);
        assert_eq!(thumbnail.pixels_extra, source_thumb.pixels_extra);

        let (meta, meta_thumb) = read_sav_meta_with_layout(&first, &layout).expect("meta");
        assert_eq!(meta.script_count, 1);
        assert_eq!((meta.thumb_w, meta.thumb_h), (2, 2));
        assert_eq!(meta.global_count, 5);
        let meta_thumb = meta_thumb.expect("meta thumbnail");
        assert_eq!(meta_thumb.pixels_bgr, source_thumb.pixels_bgr);
        assert_eq!(meta_thumb.pixels_extra, source_thumb.pixels_extra);

        let mut again = parsed;
        let second = write_sav_with_layout(&mut again, &layout).expect("rewrite save");
        assert_eq!(first, second, "layout {:?} must be byte-stable", layout.magic);

        if layout == SavLayout::OWARUSEKAI {
            let mut default_written = source.clone();
            assert_eq!(write_sav(&mut default_written).unwrap(), first);
            assert_eq!(read_sav(&first).unwrap().globals.len(), 5);
        } else {
            // Other layouts are shorter than the 1.103 header (Truncated) or
            // carry a different magic (BadMagic) when read as the default.
            for error in [
                read_sav(&first).unwrap_err(),
                read_sav_with_layout(&first, &SavLayout::OWARUSEKAI).unwrap_err(),
            ] {
                assert!(
                    matches!(error, SaveError::BadMagic { .. } | SaveError::Truncated { .. }),
                    "unexpected default-layout error for {:?}: {error:?}",
                    layout.magic
                );
            }
        }
    }
}

#[test]
fn description_patch_and_layout_errors_use_public_paths() {
    let layout = SavLayout::V102;
    let mut file = sample_save(&layout);
    let mut bytes = write_sav_with_layout(&mut file, &layout).expect("write v102 save");
    patch_sav_description_with_layout(&mut bytes, b"CHAPTER 2", &layout).expect("patch");
    let (meta, _) = read_sav_meta_with_layout(&bytes, &layout).expect("meta");
    let end = meta.description.iter().position(|&b| b == 0).unwrap();
    assert_eq!(&meta.description[..end], b"CHAPTER 2");
    let parsed = read_sav_with_layout(&bytes, &layout).expect("read patched");
    let end = parsed.header.description.iter().position(|&b| b == 0).unwrap();
    assert_eq!(&parsed.header.description[..end], b"CHAPTER 2");

    let long = vec![b'x'; 200];
    patch_sav_description_with_layout(&mut bytes, &long, &layout).expect("patch long");
    let (meta, _) = read_sav_meta_with_layout(&bytes, &layout).expect("meta long");
    assert_eq!(&meta.description[..127], &b"x".repeat(127)[..]);
    assert_eq!(meta.description[127], 0);

    let mut short = bytes[..layout.header_size - 1].to_vec();
    assert!(matches!(
        patch_sav_description_with_layout(&mut short, b"x", &layout),
        Err(SaveError::Truncated { .. })
    ));
    assert!(matches!(
        read_sav_with_layout(&short, &layout),
        Err(SaveError::Truncated { .. })
    ));
    assert!(matches!(
        read_sav_meta_with_layout(&short, &layout),
        Err(SaveError::Truncated { .. })
    ));

    let mut truncated_tail = bytes.clone();
    truncated_tail.pop();
    assert!(matches!(
        read_sav_with_layout(&truncated_tail, &layout),
        Err(SaveError::SectionSizeMismatch { .. })
    ));

    let mut padded = bytes.clone();
    if padded.len() < SavLayout::OWARUSEKAI.header_size {
        padded.resize(SavLayout::OWARUSEKAI.header_size, 0);
    }
    match read_sav_with_layout(&padded, &SavLayout::OWARUSEKAI).unwrap_err() {
        SaveError::BadMagic { expected, actual } => {
            assert_eq!(expected, SavLayout::OWARUSEKAI.magic);
            assert_eq!(&actual[..15], &layout.magic[..]);
        }
        other => panic!("expected BadMagic, got {other:?}"),
    }

    assert_eq!(SavLayout::detect(b"not a save file"), None);
    assert_eq!(SavLayout::for_magic(b"MajiroSavV9.999"), None);
}

#[test]
fn system_save_and_readmarks_round_trip_through_public_types() {
    let mut system = MssFile {
        keys: vec![0xAAAA_0001, 0xAAAA_0002],
        values: vec![
            SerValue::Int(123),
            SerValue::String(Arc::from(&b"hello"[..])),
        ],
        header_tail: Vec::new(),
    };
    system.set_picture_hashes([0x1111_2222, 0x3333_4444]);
    let bytes = write_mss(&mut system).expect("write system save");
    assert_eq!(&bytes[..15], &MAGIC_MSS[..]);
    let parsed = read_mss(&bytes).expect("read system save");
    assert_eq!(parsed.keys, system.keys);
    assert_eq!(
        parsed.picture_hashes().collect::<Vec<_>>(),
        vec![0x1111_2222, 0x3333_4444]
    );
    match (&parsed.values[0], &parsed.values[1]) {
        (SerValue::Int(value), SerValue::String(text)) => {
            assert_eq!(*value, 123);
            assert_eq!(&text[..], b"hello\0");
        }
        other => panic!("unexpected system values: {other:?}"),
    }
    let mut rewritten = parsed;
    assert_eq!(write_mss(&mut rewritten).unwrap(), bytes);

    let mut record = ReadmarkRecord {
        name: [0u8; 128],
        bit_count: 40,
        data: vec![0xFF; 5 + 16],
    };
    record.name[..9].copy_from_slice(b"START.MJO");
    let records = vec![record];
    let readmark_bytes = write_readmarks(&records).expect("write readmarks");
    let parsed_records = read_readmarks(&readmark_bytes).expect("read readmarks");
    assert_eq!(parsed_records, records);
    assert_eq!(write_readmarks(&parsed_records).unwrap(), readmark_bytes);
}
