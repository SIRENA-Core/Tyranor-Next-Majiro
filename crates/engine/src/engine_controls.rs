//! 引擎行为档案：按 majiro-emulator `player/runtime/majiro_engine.lua` 的无 EXE 推导规则，
//! 把引擎代际差异数据化。本轮只做数据化；标 TODO 的字段尚未接入 VM/渲染/输入。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericProfile {
    X87,
    Sse32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringCase {
    Cp932,
    LatinFullwidth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegerParse {
    Wrap32,
    Saturate32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceMarker {
    Prefix,
    Exact,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinateMode {
    Identity,
    Fixed1000,
    Double,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegerConversion {
    X87,
    Sse32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformContainment {
    ModernMarginInclusive,
    FixedOffsetInclusive,
    LegacyExclusive,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformMouseMove {
    Modern,
    FixedPlus,
    FixedMinus,
    LegacyIdentity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LicenseMode {
    NativeConstantZero,
    CryptoApiUserLicense,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextControls {
    /// `$console_font`/`$fontout_font` 缺省尺寸用 legacy 20/10/25。TODO: text 模块。
    pub legacy_font_defaults: bool,
    /// overlay 文本块覆盖 console 样式。TODO: text 模块。
    pub overlay_saves_style: bool,
    /// overlay 显示时抑制 message 层。TODO: text 模块。
    pub overlay_suppresses_message: bool,
    /// message 只显示首行。TODO: text 模块。
    pub message_first_line_only: bool,
    /// pause 事件名大写。TODO: text 事件。
    pub uppercase_pause_event: bool,
    /// 'x' 控制字符触发事件。TODO: text 解析。
    pub x_control_event: bool,
    /// history 显示时抑制 message。TODO: text 模块。
    pub history_suppresses_message: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceControls {
    /// voice 跳过标记：`##` 前缀 / 仅 `##nw##` / 无。TODO: voice 路由。
    pub marker: VoiceMarker,
    /// force 参数覆盖 fast-skip。TODO: voice 路由。
    pub force_overrides_skip: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenControls {
    /// 屏幕坐标换算模式。TODO: screen/input。
    pub coordinate_mode: CoordinateMode,
    /// 屏幕 home 方向 ±1。TODO: screen。
    pub home_direction: i8,
    /// home 坐标取模。TODO: screen。
    pub home_modulo: bool,
    /// 输入坐标受 home 平移。TODO: input。
    pub home_affects_input: bool,
    /// 浮点→整数转换语义。TODO: screen。
    pub integer_conversion: IntegerConversion,
    /// `$mouse_move(-10000)` 作为 reset sentinel。TODO: input。
    pub cursor_reset_sentinel: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphicsControls {
    /// `$grp_mulcopy` 可用（无 API 证据时按可用处理）。TODO: syscalls/pixels。
    pub mulcopy_available: bool,
    /// `$grp_mulcopy` 允许 6..8 参。TODO: syscalls。
    pub optional_mulcopy_coordinates: bool,
    /// extcopy 写入通道数 3(BGR24)/4(RGBA32)。已接线：`adapter::grp_extcopy`。
    /// emulator 不按代际区分，缺省 `controls.color_bytes or 4`（`majiro_syscalls.lua:634-636`）；
    /// 原版按可执行体探测 `color_bytes`/`indexed_extcopy`（`original_graphics_remaining.py:extcopy_profile`），
    /// 需要时由档案 TOML 覆盖。
    pub extcopy_color_bytes: u8,
    /// 8-bit 目标页 extcopy 走调色板语义（false 时直接跳过，`majiro_pixels.cpp:1236`）。
    /// emulator 缺省 true（`indexed_extcopy==false and 0 or 1`）。
    pub indexed_extcopy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogControls {
    /// 普通对话框关闭后重置播放模式。TODO: dialogs/VM。
    pub reset_playback_modes: bool,
    /// 错误对话框关闭后重置播放模式。TODO: dialogs/VM。
    pub reset_error_playback_modes: bool,
    /// `$dialog_warning_retrycancel` 的 Win32 flags。TODO: dialogs/VM。
    pub warning_retrycancel_flags: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioControls {
    /// 音频扩展解析顺序（默认 `.wav`→`.ogg`）。已接线：`AudioBackend`。
    pub extensions: [&'static str; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformControls {
    /// 光标 containment 判定模式。TODO: input/platform。
    pub containment: PlatformContainment,
    /// `$mouse_move` 坐标换算模式。TODO: input/platform。
    pub mouse_move: PlatformMouseMove,
    /// `$keybd_enable` 时清除 CAPS。TODO: input/platform。
    pub keyboard_enable_clears_caps: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExternalControls {
    /// `$license` 行为。TODO: external。
    pub license: LicenseMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventControls {
    /// 事件 release 是否先清寄存器 hook。TODO: vm 事件。
    pub release_registers_hook: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineControls {
    /// 存档代际（102/103 legacy，104/105 modern），也供文本/数值开关使用。
    pub save_generation: u8,
    /// 数值语义 x87/sse32。TODO: vm 浮点。
    pub numeric: NumericProfile,
    /// `$min`/`$max` 参数个数（0=多参现代，2=旧双参）。TODO: math syscalls。
    pub minmax_arguments: u8,
    /// 字符串大小写折叠。TODO: value/strings。
    pub string_case: StringCase,
    /// 整数字符串解析溢出语义。TODO: `$atoi`/`conv`。
    pub integer_parse: IntegerParse,
    /// `$strstr` 空串查找返回 -1（absent）。TODO: strmath。
    pub empty_search_absent: bool,
    /// 字符串关系比较是否忽略大小写。TODO: strmath。
    pub case_string_relations: bool,
    /// 字符串查找是否区分大小写。TODO: strmath。
    pub string_search_case_sensitive: bool,
    /// 3D 数组旧步长布局。TODO: vm arrays。
    pub array_3d_legacy_stride: bool,
    /// `$ultra_fast_disable` 返回先前的 allowed 值。TODO: fast/ultra。
    pub ultra_disable_returns_previous: bool,
    /// 注册 ultra fast syscall 族。TODO: settings/VM。
    pub ultra_fast_mode_available: bool,
    pub text_controls: TextControls,
    pub voice_controls: VoiceControls,
    pub screen_controls: ScreenControls,
    pub graphics_controls: GraphicsControls,
    pub dialog_controls: DialogControls,
    pub audio_controls: AudioControls,
    pub platform_controls: PlatformControls,
    pub external_controls: ExternalControls,
    pub event_controls: EventControls,
}

impl Default for EngineControls {
    fn default() -> Self {
        Self::defaults_for_generation(103)
    }
}

impl EngineControls {
    /// 无 EXE 证据时的缺省推导（`majiro_engine.lua:57-109`，features 为空）。
    /// 按该脚本来讲 save<104 隐含 ARC<3，故 `wide = modern`、`fixed = false`。
    /// 103: legacy 档案；104: modern/x87/cp932；105: modern/sse32/latin_fullwidth。
    pub const fn defaults_for_generation(save: u8) -> Self {
        let modern = save >= 104;
        let wide = modern;
        let fixed = false;
        let coordinate = if modern {
            CoordinateMode::Double
        } else {
            CoordinateMode::Identity
        };
        let marker = if wide || fixed {
            VoiceMarker::Exact
        } else {
            VoiceMarker::None
        };
        Self {
            save_generation: save,
            numeric: if save >= 105 {
                NumericProfile::Sse32
            } else {
                NumericProfile::X87
            },
            minmax_arguments: if wide {
                0
            } else {
                2
            },
            string_case: if save >= 105 {
                StringCase::LatinFullwidth
            } else {
                StringCase::Cp932
            },
            integer_parse: if save >= 105 {
                IntegerParse::Saturate32
            } else {
                IntegerParse::Wrap32
            },
            empty_search_absent: save < 105,
            case_string_relations: wide,
            string_search_case_sensitive: false,
            array_3d_legacy_stride: false,
            ultra_disable_returns_previous: wide || fixed,
            ultra_fast_mode_available: false,
            text_controls: TextControls {
                legacy_font_defaults: !modern,
                overlay_saves_style: wide,
                overlay_suppresses_message: wide,
                message_first_line_only: !modern,
                uppercase_pause_event: modern,
                x_control_event: true,
                history_suppresses_message: true,
            },
            voice_controls: VoiceControls {
                marker,
                force_overrides_skip: wide,
            },
            screen_controls: ScreenControls {
                coordinate_mode: coordinate,
                home_direction: if modern { 1 } else { -1 },
                home_modulo: !modern,
                home_affects_input: modern,
                integer_conversion: IntegerConversion::Sse32,
                cursor_reset_sentinel: true,
            },
            graphics_controls: GraphicsControls {
                mulcopy_available: true,
                optional_mulcopy_coordinates: wide,
                extcopy_color_bytes: 4,
                indexed_extcopy: true,
            },
            dialog_controls: DialogControls {
                reset_playback_modes: wide,
                reset_error_playback_modes: wide,
                warning_retrycancel_flags: 37,
            },
            audio_controls: AudioControls {
                extensions: [".wav", ".ogg"],
            },
            platform_controls: PlatformControls {
                containment: if modern {
                    PlatformContainment::ModernMarginInclusive
                } else if fixed {
                    PlatformContainment::FixedOffsetInclusive
                } else {
                    PlatformContainment::LegacyExclusive
                },
                mouse_move: if modern {
                    PlatformMouseMove::Modern
                } else if fixed {
                    PlatformMouseMove::FixedMinus
                } else {
                    PlatformMouseMove::LegacyIdentity
                },
                keyboard_enable_clears_caps: false,
            },
            external_controls: ExternalControls {
                license: if save >= 105 {
                    LicenseMode::NativeConstantZero
                } else {
                    LicenseMode::CryptoApiUserLicense
                },
            },
            event_controls: EventControls {
                release_registers_hook: false,
            },
        }
    }

    /// 无 EXE、也无存档签名时的 ARC 版本兜底：ARC v3 → save 105，其余 → save 103。
    pub const fn from_archive_version(archive_version: u8) -> Self {
        let save = if archive_version >= 3 { 105 } else { 103 };
        Self::defaults_for_generation(save)
    }

    /// 从 `MajiroSavV1.10x` 签名兜底推导（`majiro_engine.lua:61`）。
    pub fn from_save_magic(magic: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(magic.get(..15)?).ok()?;
        let version: u8 = text.strip_prefix("MajiroSavV1.")?.parse().ok()?;
        Some(Self::defaults_for_generation(version))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_103_is_legacy_and_105_is_sse32() {
        let legacy = EngineControls::defaults_for_generation(103);
        assert_eq!(legacy.save_generation, 103);
        assert_eq!(legacy.numeric, NumericProfile::X87);
        assert_eq!(legacy.minmax_arguments, 2);
        assert_eq!(legacy.string_case, StringCase::Cp932);
        assert_eq!(legacy.integer_parse, IntegerParse::Wrap32);
        assert!(legacy.empty_search_absent);
        assert!(!legacy.case_string_relations);
        assert!(!legacy.ultra_disable_returns_previous);
        assert!(!legacy.ultra_fast_mode_available);
        assert!(legacy.text_controls.legacy_font_defaults);
        assert!(!legacy.text_controls.overlay_saves_style);
        assert!(!legacy.text_controls.overlay_suppresses_message);
        assert!(legacy.text_controls.message_first_line_only);
        assert!(!legacy.text_controls.uppercase_pause_event);
        assert!(legacy.text_controls.x_control_event);
        assert!(legacy.text_controls.history_suppresses_message);
        assert_eq!(legacy.voice_controls.marker, VoiceMarker::None);
        assert!(!legacy.voice_controls.force_overrides_skip);
        assert_eq!(legacy.screen_controls.coordinate_mode, CoordinateMode::Identity);
        assert_eq!(legacy.screen_controls.home_direction, -1);
        assert!(legacy.screen_controls.home_modulo);
        assert!(!legacy.screen_controls.home_affects_input);
        assert_eq!(legacy.screen_controls.integer_conversion, IntegerConversion::Sse32);
        assert!(legacy.screen_controls.cursor_reset_sentinel);
        assert!(legacy.graphics_controls.mulcopy_available);
        assert!(!legacy.graphics_controls.optional_mulcopy_coordinates);
        assert_eq!(legacy.graphics_controls.extcopy_color_bytes, 4);
        assert!(legacy.graphics_controls.indexed_extcopy);
        assert!(!legacy.dialog_controls.reset_playback_modes);
        assert!(!legacy.dialog_controls.reset_error_playback_modes);
        assert_eq!(legacy.dialog_controls.warning_retrycancel_flags, 37);
        assert_eq!(legacy.audio_controls.extensions, [".wav", ".ogg"]);
        assert_eq!(legacy.platform_controls.containment, PlatformContainment::LegacyExclusive);
        assert_eq!(legacy.platform_controls.mouse_move, PlatformMouseMove::LegacyIdentity);
        assert!(!legacy.platform_controls.keyboard_enable_clears_caps);
        assert_eq!(legacy.external_controls.license, LicenseMode::CryptoApiUserLicense);
        assert!(!legacy.event_controls.release_registers_hook);

        let modern = EngineControls::defaults_for_generation(104);
        assert_eq!(modern.save_generation, 104);
        assert_eq!(modern.numeric, NumericProfile::X87);
        assert_eq!(modern.minmax_arguments, 0);
        assert_eq!(modern.string_case, StringCase::Cp932);
        assert_eq!(modern.integer_parse, IntegerParse::Wrap32);
        assert!(modern.empty_search_absent);
        assert!(modern.case_string_relations);
        assert!(modern.ultra_disable_returns_previous);
        assert!(!modern.ultra_fast_mode_available);
        assert!(!modern.text_controls.legacy_font_defaults);
        assert!(modern.text_controls.overlay_saves_style);
        assert!(modern.text_controls.overlay_suppresses_message);
        assert!(!modern.text_controls.message_first_line_only);
        assert!(modern.text_controls.uppercase_pause_event);
        assert_eq!(modern.voice_controls.marker, VoiceMarker::Exact);
        assert!(modern.voice_controls.force_overrides_skip);
        assert_eq!(modern.screen_controls.coordinate_mode, CoordinateMode::Double);
        assert_eq!(modern.screen_controls.home_direction, 1);
        assert!(!modern.screen_controls.home_modulo);
        assert!(modern.screen_controls.home_affects_input);
        assert!(modern.graphics_controls.optional_mulcopy_coordinates);
        assert_eq!(modern.graphics_controls.extcopy_color_bytes, 4);
        assert!(modern.graphics_controls.indexed_extcopy);
        assert!(modern.dialog_controls.reset_playback_modes);
        assert!(modern.dialog_controls.reset_error_playback_modes);
        assert_eq!(modern.dialog_controls.warning_retrycancel_flags, 37);
        assert_eq!(modern.audio_controls.extensions, [".wav", ".ogg"]);
        assert_eq!(modern.platform_controls.containment, PlatformContainment::ModernMarginInclusive);
        assert_eq!(modern.platform_controls.mouse_move, PlatformMouseMove::Modern);
        assert_eq!(modern.external_controls.license, LicenseMode::CryptoApiUserLicense);

        let latest = EngineControls::defaults_for_generation(105);
        assert_eq!(latest.numeric, NumericProfile::Sse32);
        assert_eq!(latest.minmax_arguments, 0);
        assert_eq!(latest.string_case, StringCase::LatinFullwidth);
        assert_eq!(latest.integer_parse, IntegerParse::Saturate32);
        assert!(!latest.empty_search_absent);
        assert!(latest.case_string_relations);
        assert!(latest.ultra_disable_returns_previous);
        assert_eq!(latest.voice_controls.marker, VoiceMarker::Exact);
        assert!(latest.graphics_controls.optional_mulcopy_coordinates);
        assert_eq!(latest.graphics_controls.extcopy_color_bytes, 4);
        assert!(latest.graphics_controls.indexed_extcopy);
        assert_eq!(latest.screen_controls.coordinate_mode, CoordinateMode::Double);
        assert_eq!(latest.audio_controls.extensions, [".wav", ".ogg"]);
        assert_eq!(latest.dialog_controls.warning_retrycancel_flags, 37);
        assert_eq!(latest.external_controls.license, LicenseMode::NativeConstantZero);
    }

    #[test]
    fn archive_and_save_magic_fallbacks_follow_engine_lua() {
        assert_eq!(EngineControls::from_archive_version(3), EngineControls::defaults_for_generation(105));
        assert_eq!(EngineControls::from_archive_version(2), EngineControls::defaults_for_generation(103));
        assert_eq!(EngineControls::from_archive_version(1), EngineControls::defaults_for_generation(103));
        for (magic, save) in [
            (&b"MajiroSavV1.102"[..], 102u8),
            (&b"MajiroSavV1.103"[..], 103),
            (&b"MajiroSavV1.104"[..], 104),
            (&b"MajiroSavV1.105"[..], 105),
        ] {
            assert_eq!(
                EngineControls::from_save_magic(magic),
                Some(EngineControls::defaults_for_generation(save))
            );
        }
        assert_eq!(EngineControls::from_save_magic(b"MajiroSysV1.100"), None);
        assert_eq!(EngineControls::from_save_magic(b"short"), None);
    }
}
