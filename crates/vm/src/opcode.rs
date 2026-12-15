include!("opcode_names.inc");

fn lookup_name(table: &[(u32, &'static str)], hash: u32) -> Option<&'static str> {
    table
        .binary_search_by_key(&hash, |(known, _)| *known)
        .ok()
        .map(|index| table[index].1)
}
pub fn syscall_name(hash: u32) -> Option<&'static str> {
    lookup_name(SYSCALL_NAMES, hash)
}
pub fn function_name(hash: u32) -> Option<&'static str> {
    lookup_name(FUNCTION_NAMES, hash)
}
pub fn variable_name(hash: u32) -> Option<&'static str> {
    lookup_name(VARIABLE_NAMES, hash)
}
pub fn callback_name(hash: u32) -> Option<&'static str> {
    lookup_name(CALLBACK_NAMES, hash)
}
pub fn group_name(hash: u32) -> Option<&'static str> {
    lookup_name(GROUP_NAMES, hash)
}
pub fn lookup_inner_opcode(hash: u32) -> Option<&'static str> {
    INNER_VM_TABLE
        .binary_search_by_key(&hash, |(h, _, _)| *h)
        .ok()
        .map(|i| INNER_VM_TABLE[i].2)
}
pub fn is_valid_outer_opcode(opcode: u16) -> bool {
    OUTER_OPCODE_NAMES
        .binary_search_by_key(&opcode, |(code, _, _, _)| *code)
        .is_ok()
}
pub fn outer_opcode_name(opcode: u16) -> &'static str {
    OUTER_OPCODE_NAMES
        .binary_search_by_key(&opcode, |(code, _, _, _)| *code)
        .ok()
        .map(|index| OUTER_OPCODE_NAMES[index].1)
        .unwrap_or("INVALID")
}
pub fn opcode_size(opcode: u16) -> usize {
    match opcode {
        2048 => 6,
        2049 => 0,
        2050 => 10,
        2051 => 6,
        2063 => 12,
        2064 => 12,
        2089 => 0,
        2091 => 2,
        2092 => 6,
        2093 => 6,
        2094 => 6,
        2095 => 2,
        2096 => 6,
        2097 => 6,
        2098 => 6,
        2099 => 6,
        2100 => 8,
        2101 => 8,
        2102 => 0,
        2103 => 10,
        2104 | 2105 | 2107 | 2108 | 2109 | 2115 | 2117 | 2119 => 6,
        2106 => 4,
        2110 | 2111 | 2113 | 2116 | 2118 => 2,
        2114 => 0,
        2128 => 0,
        2112 => 0,
        400 | 401 | 408 | 416 | 417 | 424 | 425 => 2,
        _ if (0x1B0..=0x260).contains(&opcode) => 10,
        _ if (0x270..=0x320).contains(&opcode) => 10,
        _ if (256..=399).contains(&opcode) => 2,
        _ if is_valid_outer_opcode(opcode) => 2,
        _ => 0,
    }
}
pub fn instruction_size(code: &[u8], ip: usize) -> Option<usize> {
    if ip.checked_add(2)? > code.len() {
        return None;
    }
    let opcode = u16::from_le_bytes([code[ip], code[ip + 1]]);
    let read_count = || {
        if ip.checked_add(4)? > code.len() {
            None
        } else {
            Some(u16::from_le_bytes([code[ip + 2], code[ip + 3]]) as usize)
        }
    };
    let len = match opcode {
        0x801 | 0x829 | 0x836 | 0x840 | 0x842 => 4usize.checked_add(read_count()?)?,
        0x850 => 4usize.checked_add(4usize.checked_mul(read_count()?)?)?,
        _ => opcode_size(opcode),
    };
    if len == 0 || ip.checked_add(len)? > code.len() { None } else { Some(len) }
}
static INNER_VM_DIAGNOSTIC_NAMES: &[(u32, &str, &str)] = &[
    (0x008ACBC0, "(inline)", "INPUT_WAIT_MASK"),
    (0x00D696CC, "sub_4031E0", "VM_STR_COUNT_CSV"),
    (0x01B4517C, "sprite_xmodify_define", "SPRITE_XMODIFY_DEFINE"),
    (0x02026AC6, "sub_443BB0", "$is_talk_male"),
    (0x053FAC99, "sub_422C90", "$grp_reverse"),
    (0x05D6ED69, "sub_448630", "MUSIC_AUX_STOP"),
    (0x05EA6E4D, "sub_420AB0", "TEXT_FIRST_LINE_STRING"),
    (0x06906970, "sub_4023D0", "$strleft$"),
    (0x0692314A, "sub_40F260", "$get_nanido"),
    (0x06B3C8AC, "sub_41EB00", "VM_TEXT_SET_FONT"),
    (0x078A756E, "sub_40FDE0", "REGISTER_HOST_FUNC"),
    (0x098399F2, "sub_41A340", "VM_FONT_CACHE_LOAD"),
    (0x09C43040, "sub_425750", "OP_09C43040"),
    (0x0BEF00DB, "sub_44B870", "SOUND_CH_WAIT"),
    (0x0C070535, "sub_448020", "MUSIC_STOP"),
    (0x0C93FCB4, "sub_443C80", "$set_effectspeed"),
    (0x0D389C2F, "sub_404180", "$strtime$"),
    (0x0DC634C4, "sub_447860", "MUSIC_PLAY_DUAL"),
    (0x109CA5DB, "sub_402580", "$atoi"),
    (0x111BD910, "sub_443B70", "$get_effectspeed"),
    (0x1204D7E8, "(inline)", "INPUT_WAIT_FOUR_RELEASE"),
    (0x1295BBDA, "sub_40FE70", "REGISTER_HOST_FUNC_HEAD"),
    (0x134D5585, "sub_402090", "PUSH_NESTED_DEFAULT"),
    (0x1576CCEC, "sub_4017F0", "$dialog_ask_okcancel"),
    (0x15EEDEAA, "sub_448150", "MUSIC_FADEOUT"),
    (0x160176BE, "sub_403730", "$get_variable$"),
    (0x163C0878, "sub_43E620", "$set_mouse_capture_left"),
    (0x171AEE22, "sub_424730", "SET_VIEWPORT_OFFSET"),
    (0x19FC7CC7, "sub_44B100", "VOICE_CH_FADE"),
    (0x1BB47604, "sub_42B840", "SAVE_MARK_READY"),
    (0x1D93FD7E, "sub_44AD10", "$sound4_wait"),
    (0x1E24E1B6, "sub_4103F0", "$exec_func"),
    (0x1F57B724, "sub_401F40", "$dim_create$#"),
    (0x201D3D29, "sub_448EF0", "SOUND_NODE_A_SET_VOLUME"),
    (0x2075C300, "sub_43CD10", "VM_GET_KEY_STATE"),
    (0x221C2CC2, "sub_425480", "MOVIE_CLEANUP_PRESENT"),
    (0x22C23FA2, "sub_444050", "$is_font_setup_fuchidori"),
    (0x2399D761, "sub_401B10", "SET_FRONTBUFFER"),
    (0x23D5D11D, "sub_43F9F0", "VM_TILE_PATH_CHECK"),
    (0x2539D212, "sub_402720", "VM_FILE_READLINE_INT"),
    (0x25401A1F, "sub_402450", "$strright$"),
    (0x25D92502, "sub_420970", "TEXT_RECORD_STRING"),
    (0x2626FE02, "sub_448050", "MUSIC_PAUSE"),
    (0x265E07D7, "sub_4500B0", "$sprite_get_page"),
    (0x266A3C79, "sub_403400", "VM_STR_TOUPPER"),
    (0x26DC6566, "sub_44A530", "SOUND_NODE_D_PLAY_DUAL"),
    (0x29098EC0, "sub_4257B0", "OP_29098EC0"),
    (0x29F1AC40, "sub_40FD60", "$do_event_single"),
    (0x2B10081B, "sub_44B810", "SOUND_CH_GET_STAT"),
    (0x2CB1BC41, "sub_41F310", "TEXT_POSITION_BACK"),
    (0x2E861C51, "sub_449860", "SOUND_NODE_B_FADEOUT"),
    (0x30636D6E, "sub_423560", "VM_GRP_EXTCOPY"),
    (0x30FA2A29, "sub_41F520", "$console_setzerotime"),
    (0x32D0236C, "sub_4485A0", "$voice"),
    (0x3513EE87, "sub_443FF0", "$is_font_setup_anti"),
    (0x35A89417, "sub_41AA40", "VM_FONT_RENDER"),
    (0x3670B283, "sub_426890", "CURSOR_INSIDE_CLIENT"),
    (0x3704C919, "(inline)", "CTX_TRANSITION_ALL"),
    (0x39AE7891, "sub_44A100", "SOUND_NODE_C_FADEOUT"),
    (0x3B1D5537, "vmh_sprite_xmodify_set", "SPRITE_XMODIFY_SET"),
    (0x3C84073C, "(inline)", "WIN_GETKEYSTATE_SHIFT"),
    (0x3D053317, "sub_401D60", "$min"),
    (0x3E11F2C5, "sub_401B00", "$get_frontbuffer"),
    (0x3F34D519, "vm_sprite_set_smooth_animation", "SPRITE_SMOOTH_ANIMATION"),
    (0x3FE05B39, "sub_403230", "VM_STR_GET_CSV_FIELD"),
    (0x40258A56, "sub_44E8B0", "SPRITE_MOVE_WAIT"),
    (0x403960F8, "sub_41EA30", "VM_TEXT_CONFIGURE"),
    (0x4133D7A9, "sub_420A70", "$histbuff_enable"),
    (0x42D7C922, "sub_403C00", "FILE_DROP_ACCEPT"),
    (0x42F6FDDF, "(inline)", "SCHEDULER_DELTA_NORMALIZE"),
    (0x4311CFA6, "sub_449990", "SOUND_NODE_C_PLAY_DUAL"),
    (0x44BC7555, "(inline)", "INPUT_SUPPRESSION_CLEAR"),
    (0x45815F6D, "sub_402500", "VM_STR_ICOMPARE"),
    (0x45ACD4A7, "sub_42ECA0", "$ultra_fast_disable"),
    (0x4604B9AF, "sub_44B300", "VOICE_CH_GET_FILENAME"),
    (0x461EA516, "(inline)", "CTX_SET_FINALIZER"),
    (0x4662E95D, "(inline)", "WAIT_FRAME"),
    (0x4694366A, "(inline)", "VM_CRC32_LOWER"),
    (0x46B18379, "sub_401CA0", "$rand!"),
    (0x46B28FEF, "sub_448720", "$voice_fade"),
    (0x4A02D664, "sub_44F270", "$sprite_priority_high"),
    (0x4AFC6E20, "sub_403B50", "$set_wallpaper"),
    (0x4B306C5C, "sub_411A10", "$set_fast_mode_force"),
    (0x4C310B4B, "sub_422360", "VM_GRP_POINT_GET"),
    (0x4C99B0EA, "sub_42B140", "$get_current_info$"),
    (0x4D849AA6, "sub_42B950", "SAVE_DIALOG_RESTORE"),
    (0x4E1EB9D0, "sub_43CD60", "$areaevent_reset"),
    (0x4EA2D1FC, "sub_4463D0", "$all_setup_dialog"),
    (0x4EF903F3, "(inline)", "CTX_TERMINATE"),
    (0x4F62152A, "sub_4034E0", "VM_STR_WILDCARD_COMPARE"),
    (0x4F6367B3, "sub_448100", "MUSIC_FADE_VOLUME"),
    (0x4FA8483F, "sub_424780", "$grp_zoom"),
    (0x507F22C6, "sub_4209D0", "TEXT_RECORD_VALUE_A"),
    (0x50846AD3, "sub_442350", "$set_mouse_capture_mid"),
    (0x52819912, "sprite_animate_define_aligned", "SPRITE_ANIMATE_DEFINE_ALIGNED"),
    (0x539B07BC, "sub_423BA0", "$pic_len_x"),
    (0x55232561, "sub_4029F0", "VM_FILE_READLINE"),
    (0x5548EF5E, "sub_44F690", "$sprite_priority_high_single"),
    (0x5785A054, "sub_449030", "SOUND_NODE_A_WAIT"),
    (0x57AD7635, "sub_44A170", "SOUND_NODE_C_WAIT"),
    (0x57EFA275, "sub_422180", "$page_create_file_withalfa"),
    (0x57F6310D, "sub_41A6D0", "VM_FONT_LOCATE"),
    (0x59180BBB, "sub_41ED50", "TEXT_ESCAPE_PROCESS"),
    (0x5A981E41, "sub_44B020", "VOICE_CH_STOP"),
    (0x5B87A41D, "sub_41F5A0", "$console_is_on"),
    (0x5BF8F175, "sub_4490A0", "AUDIO_NODE_A_FILENAME"),
    (0x5C4020E6, "sub_4490D0", "AUDIO_NODE_A_FLAG"),
    (0x5C9761C5, "sub_43F070", "OP_5C9761C5"),
    (0x5C9ED743, "sub_41F540", "$console_resetzerotime"),
    (0x5F7FFD3B, "sub_401860", "MSGBOX_YESNO_DEFAULT_NO"),
    (0x5FDCCCEE, "sub_41EAA0", "VM_TEXT_SET_COLORS"),
    (0x60085FA4, "(inline)", "INPUT_SUPPRESSION_SET"),
    (0x6008BEBB, "sub_402CE0", "$file_read_line$"),
    (0x619DE833, "sub_403AC0", "$is_report_no_pic"),
    (0x62442EC6, "sub_442010", "OP_62442EC6"),
    (0x63B8CB23, "sub_402650", "$file_puts"),
    (0x649CFC79, "sub_4473D0", "$voice_is_exist"),
    (0x6501CC30, "sub_443CB0", "$set_mojispeed"),
    (0x65D3B77C, "sub_4019E0", "$dialog_error_yesno"),
    (0x661AFB43, "sprite_rotate", "SPRITE_ROTATE"),
    (0x6621F84D, "sub_41F340", "TEXT_POSITION_PREVIOUS"),
    (0x67444F84, "sub_401790", "$dialog_ask_ok"),
    (0x68EF2987, "sprite_is_moving", "SPRITE_IS_MOVING"),
    (0x69073588, "sub_44F050", "$sprite_priority_low"),
    (0x6B4A7873, "sprite_get_pos_x", "SPRITE_GET_POS_X"),
    (0x6CFC884A, "sub_401D20", "$max"),
    (0x6E080825, "sub_41F4F0", "$console_next_wipe"),
    (0x6E83677A, "sub_4035E0", "$get_variable"),
    (0x6EAEC2A0, "sub_443D50", "$set_voicevolume"),
    (0x6F384A3D, "vmh_sprite_ymodify_define", "SPRITE_YMODIFY_DEFINE"),
    (0x6F5689E4, "sub_4255D0", "$movie_texture_play"),
    (0x6F769889, "sub_402550", "$itoa$"),
    (0x708B0256, "sub_449410", "SOUND_NODE_B_PLAY"),
    (0x718EF651, "sub_4102E0", "SCENE_JUMP_LOAD"),
    (0x721FA5B7, "sub_44DB60", "$sprite_push"),
    (0x735C88F1, "sub_444020", "$is_font_setup_shadow"),
    (0x76EE6C90, "sub_40FD20", "CALL_BY_NAME"),
    (0x77527EF5, "sub_44A150", "AUDIO_NODE_STATUS"),
    (0x777AA894, "sub_449010", "$sound_stat"),
    (0x78A31C03, "sub_425730", "$movie_texture"),
    (0x7B0E970D, "sub_44DFE0", "SPRITE_CLIP"),
    (0x7B657BAB, "sub_44B790", "SOUND_CH_FADEOUT"),
    (0x7C3B36C5, "sub_42B7C0", "$save_disable"),
    (0x7D8B2C41, "sub_41A320", "OP_7D8B2C41"),
    (0x7F918815, "sub_448F40", "$sound_pan"),
    (0x7FCF3C82, "sub_4020C0", "$dim_copy#"),
    (0x801D7AF9, "sub_448660", "MUSIC_AUX_SET_VOLUME"),
    (0x824D124F, "sub_420A00", "TEXT_RECORD_VALUE_B"),
    (0x82FD765B, "sub_420AD0", "VM_TEXT_GET_FONT_SIZE"),
    (0x838DE99B, "sub_449FE0", "SOUND_NODE_C_STOP"),
    (0x8424CF12, "sub_44B3B0", "SOUND_CH_PLAY"),
    (0x884949E0, "sub_44A850", "SOUND_NODE_D_PLAY"),
    (0x88B4B26C, "sub_41F290", "TEXT_POSITION_COUNT"),
    (0x8CFC4573, "sub_420AC0", "TEXT_ACCUMULATED_STRING"),
    (0x8E8167F2, "sub_44ADD0", "VOICE_CH_PLAY"),
    (0x8EB881EF, "sub_44B250", "VOICE_CH_WAIT"),
    (0x8F905B3F, "sub_44B170", "VOICE_CH_FADEOUT"),
    (0x90816C6E, "sub_41A7B0", "FONTOUT_SET_COLORS"),
    (0x90D5298A, "sub_448530", "VOICE_AUX_PLAY"),
    (0x925B75D2, "vm_audio_get_flag", "AUDIO_NODE_D_FLAG"),
    (0x926C13E5, "sub_448FC0", "SOUND_NODE_A_FADEOUT"),
    (0x95E3A441, "sub_44AD80", "AUDIO_NODE_D_FILENAME"),
    (0x95FF28F2, "sub_4439C0", "FONT_SELECT_FACE"),
    (0x99A5DE25, "sub_42B530", "PICTURE_HASH_REGISTERED"),
    (0x9AC11F47, "vm_sprite_make_mosaic", "GRP_MAKE_MOSAIC"),
    (0x9CABFDF3, "sub_44B720", "SOUND_CH_FADE"),
    (0x9FB53FBE, "(inline)", "CTX_IS_REGISTERED"),
    (0xA589DBD1, "sub_447E90", "MUSIC_SNAPSHOT"),
    (0xA62AA5EB, "(inline)", "NATIVE_MODE_PENDING"),
    (0xA65B03AE, "sub_44B6D0", "SOUND_CH_SET_PAN"),
    (0xA93C9856, "sub_40FF00", "REMOVE_HOST_FUNC"),
    (0xAC796720, "sub_424620", "GRP_MODIFY_COPY"),
    (0xAE47892F, "sub_44B1F0", "VOICE_CH_GET_STAT"),
    (0xB0C8F550, "sub_402530", "VM_STR_LEN"),
    (0xB0CE081A, "sub_420960", "TEXT_RECORD_COUNT"),
    (0xB5A1E3C9, "sub_41EBF0", "VM_TEXT_RENDER_ALT"),
    (0xB7E3E81C, "sub_4022E0", "SET_CLICK_SUPPRESSION_MASK"),
    (0xBA383010, "vmh_sprite_ymodify_set", "SPRITE_YMODIFY_SET"),
    (0xBBF35806, "sub_4209A0", "TEXT_RECORD_VOICE"),
    (0xC29B30E3, "sub_44EA40", "SPRITE_ANIMATE_DEFINE"),
    (0xC32E286F, "(inline)", "DEBUG_SOURCE_PATH"),
    (0xC438BA98, "sub_42B650", "SAVE_FINISH_COMMAND"),
    (0xC9B362D0, "sub_44AB80", "SOUND_NODE_D_STOP"),
    (0xCB665AC0, "sub_44B080", "VOICE_CH_SET_VOL"),
    (0xD011FF32, "sub_448070", "MUSIC_RESUME"),
    (0xD1F672C7, "sub_4487F0", "BGM_AUX_WAIT_ONE_TICK"),
    (0xD4590BD3, "(inline)", "SET_CURSOR_POS"),
    (0xD6333B3C, "sub_4026F0", "VM_FILE_CLOSE"),
    (0xDACA10AF, "sub_403C50", "OPEN_HTTP"),
    (0xDD2056F6, "(inline)", "READMARK_HAS_SCRIPT"),
    (0xDE1E2ED0, "sub_4490F0", "SOUND_NODE_B_PLAY_DUAL"),
    (0xDF644F85, "sub_4018D0", "VM_MSGBOX_ERROR_CONDITIONAL"),
    (0xDFCF9F75, "sub_44B5F0", "SOUND_CH_STOP"),
    (0xDFDBA8E4, "sub_44EB80", "SPRITE_ANIMATE_ADD"),
    (0xE0AA2F52, "sub_449970", "AUDIO_NODE_B_FLAG"),
    (0xE186D19A, "sub_41A850", "FONTOUT_SET_STYLE"),
    (0xE3605CFA, "sub_4254B0", "MOVIE_APPLY_CONFIG"),
    (0xE4E3B40D, "sub_402680", "VM_FILE_OPEN"),
    (0xE712FEC1, "sub_449940", "AUDIO_NODE_B_FILENAME"),
    (0xE8A6A59F, "sub_402F50", "VM_FILE_READLINE_RAW"),
    (0xE9E5564D, "sub_44ABB0", "SOUND_NODE_D_SET_VOLUME"),
    (0xEBB5886C, "sub_43EA70", "MAHJONG_SORT_HAND"),
    (0xED84E320, "sub_449CB0", "SOUND_NODE_C_PLAY"),
    (0xF03A9A01, "sub_44A1E0", "AUDIO_NODE_C_FILENAME"),
    (0xF1097A07, "sub_4487C0", "VOICE_AUX_GET_STAT"),
    (0xF1F8A206, "sub_41EBD0", "VM_TEXT_SET_POSITION"),
    (0xF3679C34, "sub_4011E0", "DEBUG_LOG_STACK"),
    (0xF7824B92, "sub_44A210", "AUDIO_NODE_C_FLAG"),
    (0xF86FC950, "sub_447F00", "MUSIC_RESTORE"),
    (0xF8D8925B, "(inline)", "MUSIC_GET_STATUS"),
    (0xF9705332, "sub_4239F0", "VM_PAGE_SET_ANTIDATA"),
    (0xF9D7B692, "sub_44B650", "SOUND_CH_SET_VOL"),
];
pub static INNER_VM_TABLE: std::sync::LazyLock<Vec<(u32, &'static str, &'static str)>> = std::sync::LazyLock::new(||
{
    let mut table = Vec::with_capacity(439);
    for &hash in crate::exec::handlers::INNER_ROUTE_GROUPS
        .iter()
        .flat_map(|group| group.iter())
    {
        if matches!(hash, 0x102B6437 | 0xEDEFB0E0) {
            continue;
        }
        match INNER_VM_DIAGNOSTIC_NAMES
            .binary_search_by_key(&hash, |(known, _, _)| *known)
        {
            Ok(index) => table.push(INNER_VM_DIAGNOSTIC_NAMES[index]),
            Err(_) => match syscall_name(hash) {
                Some(name) => table.push((hash, name, name)),
                None => {
                    let name = Box::leak(format!("OP_{hash:08X}").into_boxed_str());
                    table.push((hash, "(routed)", name));
                }
            },
        }
    }
    table.sort_unstable_by_key(|(hash, _, _)| *hash);
    table.dedup_by_key(|(hash, _, _)| *hash);
    debug_assert_eq!(table.len(), 439);
    table
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_name_tables_are_sorted_and_unique() {
        assert_eq!(SYSCALL_NAMES.len(), 450);
        assert_eq!(FUNCTION_NAMES.len(), 355);
        assert_eq!(VARIABLE_NAMES.len(), 485);
        assert_eq!(CALLBACK_NAMES.len(), 59);
        assert_eq!(GROUP_NAMES.len(), 39);
        assert_eq!(OUTER_OPCODE_NAMES.len(), 163);
        for table in [
            SYSCALL_NAMES,
            FUNCTION_NAMES,
            VARIABLE_NAMES,
            CALLBACK_NAMES,
            GROUP_NAMES,
        ] {
            assert!(table.windows(2).all(|pair| pair[0].0 < pair[1].0));
        }
        assert!(OUTER_OPCODE_NAMES.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn new_outer_opcodes_are_registered() {
        let cases = [
            (0x231u16, "stp.add.r"),
            (0x308, "stelemp.shr"),
            (0x310, "stelemp.and"),
            (0x318, "stelemp.xor"),
            (0x320, "stelemp.or"),
        ];
        for (opcode, mnemonic) in cases {
            assert!(is_valid_outer_opcode(opcode), "0x{opcode:03X}");
            assert_eq!(outer_opcode_name(opcode), mnemonic);
            assert_eq!(opcode_size(opcode), 10);
            let mut code = opcode.to_le_bytes().to_vec();
            code.extend_from_slice(&[0u8; 8]);
            assert_eq!(instruction_size(&code, 0), Some(10));
            assert_eq!(instruction_size(&code[..9], 0), None);
        }
        assert!(!is_valid_outer_opcode(0x321));
        assert_eq!(outer_opcode_name(0x321), "INVALID");
        assert_eq!(opcode_size(0x321), 0);
        assert!(!is_valid_outer_opcode(0x234));
        assert_eq!(outer_opcode_name(0x234), "INVALID");
    }

    #[test]
    fn outer_opcode_names_follow_emulator_mnemonics() {
        assert_eq!(outer_opcode_name(0x800), "ldc.i");
        assert_eq!(outer_opcode_name(0x801), "ldstr");
        assert_eq!(outer_opcode_name(0x802), "ld");
        assert_eq!(outer_opcode_name(0x803), "ldc.r");
        assert_eq!(outer_opcode_name(0x80F), "call");
        assert_eq!(outer_opcode_name(0x810), "callp");
        assert_eq!(outer_opcode_name(0x829), "alloca");
        assert_eq!(outer_opcode_name(0x82B), "ret");
        assert_eq!(outer_opcode_name(0x82F), "pop");
        assert_eq!(outer_opcode_name(0x830), "br.case");
        assert_eq!(outer_opcode_name(0x834), "syscall");
        assert_eq!(outer_opcode_name(0x835), "syscallp");
        assert_eq!(outer_opcode_name(0x836), "argcheck");
        assert_eq!(outer_opcode_name(0x837), "ldelem");
        assert_eq!(outer_opcode_name(0x83A), "line");
        assert_eq!(outer_opcode_name(0x83B), "bsel.1");
        assert_eq!(outer_opcode_name(0x83C), "bsel.3");
        assert_eq!(outer_opcode_name(0x83D), "bsel.2");
        assert_eq!(outer_opcode_name(0x83E), "conv.i");
        assert_eq!(outer_opcode_name(0x83F), "conv.r");
        assert_eq!(outer_opcode_name(0x840), "text");
        assert_eq!(outer_opcode_name(0x841), "proc");
        assert_eq!(outer_opcode_name(0x842), "ctrl");
        assert_eq!(outer_opcode_name(0x843), "bsel.x");
        assert_eq!(outer_opcode_name(0x844), "bsel.clr");
        assert_eq!(outer_opcode_name(0x845), "bsel.4");
        assert_eq!(outer_opcode_name(0x846), "bsel.jmp.4");
        assert_eq!(outer_opcode_name(0x847), "bsel.5");
        assert_eq!(outer_opcode_name(0x850), "switch");
        assert_eq!(outer_opcode_name(0x100), "mul.i");
        assert_eq!(outer_opcode_name(0x118), "add.i");
        assert_eq!(outer_opcode_name(0x11A), "add.s");
        assert_eq!(outer_opcode_name(0x1D0), "st.add.i");
        assert_eq!(outer_opcode_name(0x210), "stp.i");
        assert_eq!(outer_opcode_name(0x300), "stelemp.shl");
        assert_eq!(outer_opcode_name(0x15B), "ceq.iarr");
        assert_eq!(outer_opcode_name(0x15C), "ceq.rarr");
        assert_eq!(outer_opcode_name(0x15D), "ceq.sarr");
        assert_eq!(outer_opcode_name(0x163), "cne.iarr");
        assert_eq!(outer_opcode_name(0x164), "cne.rarr");
        assert_eq!(outer_opcode_name(0x165), "cne.sarr");
        for &(opcode, mnemonic, _, _) in OUTER_OPCODE_NAMES {
            assert!(is_valid_outer_opcode(opcode));
            assert_eq!(outer_opcode_name(opcode), mnemonic);
        }
    }

    #[test]
    fn name_lookups_match_emulator_tables() {
        assert_eq!(syscall_name(0xE91B0504), Some("$make_thumbnail"));
        assert_eq!(syscall_name(0x008ACBC0), Some("$mk_wait"));
        assert_eq!(syscall_name(0xFFFF_FFFF), None);
        assert_eq!(function_name(0x90614E54), Some("$CardMode@CARD"));
        assert_eq!(variable_name(0x435C6204), Some("#auto_spr@SYSTEM"));
        assert_eq!(callback_name(0x01CABB35), Some("BACK_PASTE"));
        assert_eq!(group_name(0x1E5F1009), Some("ASK_KIRIPI"));
        assert_eq!(group_name(0x0563320F), Some(""));
        assert_eq!(function_name(0), None);
    }

    #[test]
    fn routed_inner_hashes_prefer_real_names() {
        assert_eq!(INNER_VM_TABLE.len(), 439);
        assert!(INNER_VM_TABLE.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert_eq!(lookup_inner_opcode(0x008ACBC0), Some("INPUT_WAIT_MASK"));
        assert_eq!(lookup_inner_opcode(0x00D696CC), Some("VM_STR_COUNT_CSV"));
        assert_eq!(lookup_inner_opcode(0xB0C8F550), Some("VM_STR_LEN"));
        assert_eq!(lookup_inner_opcode(0x06906970), Some("$strleft$"));
        assert_eq!(lookup_inner_opcode(0x103EDAC0), Some("$sprite_animate_wait"));
        assert_eq!(lookup_inner_opcode(0x5C823701), Some("$strcmp"));
        assert_eq!(lookup_inner_opcode(0xCB8AB2A3), Some("$chr$"));
        assert_eq!(lookup_inner_opcode(0x1E24E1B6), Some("$exec_func"));
        assert_eq!(lookup_inner_opcode(0xFFFF_FFFF), None);
        let mut named = 0;
        for &(hash, _, name) in INNER_VM_TABLE.iter() {
            let placeholder = name.starts_with("OP_") && name.len() == 11;
            if let Some(real) = syscall_name(hash) {
                assert!(
                    !placeholder,
                    "routed hash 0x{hash:08X} should use {real}, got {name}"
                );
            }
            if !placeholder {
                named += 1;
            }
        }
        assert_eq!(named, 426);
    }
}

