use crate::engine_controls::{
    AudioControls, CoordinateMode, DialogControls, EngineControls, ExternalControls,
    GraphicsControls, IntegerConversion, IntegerParse, LicenseMode, NumericProfile,
    PlatformContainment, PlatformControls, PlatformMouseMove, ScreenControls, StringCase,
    TextControls, VoiceControls, VoiceMarker,
};
use formats::save::SavLayout;
pub const INTERNAL_H: u32 = 576;
pub const INTERNAL_W: u32 = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameplayFlags {
    pub title_extra_shown_flag: u32,
    pub ending_unlock_flags: &'static [u32],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameProfile {
    pub bin_name: &'static str,
    pub title: &'static str,
    pub internal_w: u32,
    pub internal_h: u32,
    pub sav: SavLayout,
    pub arc_priority: Option<&'static [&'static str]>,
    pub preload_scripts: &'static [&'static str],
    pub entry_script: &'static str,
    pub entry_label: &'static str,
    pub hot_reset_hash: u32,
    pub default_rct_key_hash: u32,
    pub gameplay_flags: Option<GameplayFlags>,
    pub controls: EngineControls,
}

/// 启动/资源层档案的静态数据记录（无 IO，常量档案与 `PROFILES` 的唯一数据源）。
/// 修改/新增游戏只维护数据表与 `profiles/*.toml`；TOML 用于运行时加载与外部扩展。
#[derive(Debug, Clone, Copy)]
pub struct ProfileRecord {
    pub bin_name: &'static str,
    pub title: &'static str,
    pub internal_w: u32,
    pub internal_h: u32,
    pub sav: SavLayout,
    pub save_generation: u8,
    pub arc_priority: Option<&'static [&'static str]>,
    pub preload_scripts: &'static [&'static str],
    pub entry_script: &'static str,
    pub entry_label: &'static str,
    pub hot_reset_hash: u32,
    pub default_rct_key_hash: u32,
    pub gameplay_flags: Option<GameplayFlags>,
}

/// save 版本→存档布局表（102=V102，103=V103，104=V104/FD，105=V105/RURI）。
pub const fn layout_for_generation(save_generation: u8) -> SavLayout {
    match save_generation {
        102 => SavLayout::V102,
        104 => SavLayout::FD,
        105 => SavLayout::RURI,
        _ => SavLayout::OWARUSEKAI,
    }
}

const RECORD_OWARUSEKAI: ProfileRecord = ProfileRecord {
    bin_name: "owarusekai",
    title: "The end of the world, and happy birthday",
    internal_w: INTERNAL_W,
    internal_h: INTERNAL_H,
    sav: SavLayout::OWARUSEKAI,
    save_generation: 103,
    arc_priority: None,
    preload_scripts: &["pic", "yazlib"],
    entry_script: "start",
    entry_label: "$init@GLOBAL",
    hot_reset_hash: 0x3857_9896,
    default_rct_key_hash: 0x9CAC_E44B,
    gameplay_flags: Some(GameplayFlags {
        title_extra_shown_flag: 0xF675_D029,
        ending_unlock_flags: &[
            0x3999_6E89, 0x926D_4255, 0x748D_613E, 0x425C_1C5C, 0xE0CA_AF5B,
        ],
    }),
};

const RECORD_RURI: ProfileRecord = ProfileRecord {
    bin_name: "ruri",
    title: "ルリのかさね ～いもうと物語り～",
    internal_w: 1280,
    internal_h: 720,
    sav: SavLayout::RURI,
    save_generation: 105,
    arc_priority: Some(
        &["update", "fastdata", "scenario", "data", "slowdata", "stream", "voice"],
    ),
    preload_scripts: &["pic", "yazlib"],
    entry_script: "start",
    entry_label: "$init@GLOBAL",
    hot_reset_hash: 0x3857_9896,
    default_rct_key_hash: 0x9CAC_E44B,
    gameplay_flags: None,
};

const RECORD_PARADISE: ProfileRecord = ProfileRecord {
    bin_name: "paradise",
    title: "終わる世界と双子座のパラダイス",
    internal_w: INTERNAL_W,
    internal_h: INTERNAL_H,
    sav: SavLayout::FD,
    save_generation: 104,
    arc_priority: Some(
        &["update", "fastdata", "scenario", "data", "slowdata", "stream", "voice"],
    ),
    preload_scripts: &["pic", "yazlib"],
    entry_script: "start",
    entry_label: "$init@GLOBAL",
    hot_reset_hash: 0x3857_9896,
    default_rct_key_hash: 0x9CAC_E44B,
    gameplay_flags: None,
};

pub const PROFILE_RECORDS: [ProfileRecord; 3] =
    [RECORD_OWARUSEKAI, RECORD_RURI, RECORD_PARADISE];

pub static PROFILES: [GameProfile; 3] = [
    GameProfile::from_record(RECORD_OWARUSEKAI),
    GameProfile::from_record(RECORD_RURI),
    GameProfile::from_record(RECORD_PARADISE),
];

pub struct ProfileTable {
    pub profiles: Vec<GameProfile>,
}

impl ProfileTable {
    pub fn get(&self, id: &str) -> Option<&GameProfile> {
        self.profiles.iter().find(|profile| profile.bin_name == id)
    }
}

/// 内嵌档案 TOML（`crates/engine/profiles/*.toml`），`GameProfile::load_table()` 解析。
const EMBEDDED_PROFILE_SOURCES: [&str; 3] = [
    include_str!("../profiles/owarusekai.toml"),
    include_str!("../profiles/ruri.toml"),
    include_str!("../profiles/paradise.toml"),
];

/// 静态档案访问（与 `GameProfile::OWARUSEKAI/RURI/PARADISE` 同源）。
pub fn profiles() -> &'static [GameProfile] {
    &PROFILES
}

impl GameProfile {
    pub const fn from_record(record: ProfileRecord) -> Self {
        Self {
            bin_name: record.bin_name,
            title: record.title,
            internal_w: record.internal_w,
            internal_h: record.internal_h,
            sav: record.sav,
            arc_priority: record.arc_priority,
            preload_scripts: record.preload_scripts,
            entry_script: record.entry_script,
            entry_label: record.entry_label,
            hot_reset_hash: record.hot_reset_hash,
            default_rct_key_hash: record.default_rct_key_hash,
            gameplay_flags: record.gameplay_flags,
            controls: EngineControls::defaults_for_generation(record.save_generation),
        }
    }
    pub const fn save_generation(&self) -> u8 {
        self.controls.save_generation
    }
    /// 返回覆写逻辑画布分辨率后的档案副本（不改行为代际与存档布局）。
    pub const fn with_dimensions(mut self, internal_w: u32, internal_h: u32) -> Self {
        self.internal_w = internal_w;
        self.internal_h = internal_h;
        self
    }
    /// 返回覆写 ARC 卷挂载优先级后的档案副本。
    pub const fn with_arc_priority(
        mut self,
        arc_priority: Option<&'static [&'static str]>,
    ) -> Self {
        self.arc_priority = arc_priority;
        self
    }
    /// 清除特定作品私有的通关标志配置，用于通用目录推导结果。
    pub const fn without_gameplay_flags(mut self) -> Self {
        self.gameplay_flags = None;
        self
    }
    pub const OWARUSEKAI: GameProfile = GameProfile::from_record(RECORD_OWARUSEKAI);
    pub const RURI: GameProfile = GameProfile::from_record(RECORD_RURI);
    pub const PARADISE: GameProfile = GameProfile::from_record(RECORD_PARADISE);

    /// 解析内嵌 TOML 档案表（与静态常量由单测校验一致）。
    pub fn load_table() -> Result<ProfileTable, String> {
        let mut table = ProfileTable {
            profiles: Vec::new(),
        };
        for source in EMBEDDED_PROFILE_SOURCES {
            table.profiles.extend(Self::parse_profiles(source)?);
        }
        Ok(table)
    }

    /// 解析 `[game.<id>]` / `[game.<id>.controls]` 外部档案文本。
    pub fn parse_profiles(source: &str) -> Result<Vec<GameProfile>, String> {
        let root: toml::Value = source
            .parse()
            .map_err(|error| format!("profile toml: {error}"))?;
        let games = root
            .get("game")
            .and_then(toml::Value::as_table)
            .ok_or_else(|| "profile toml: missing [game] table".to_string())?;
        let mut out = Vec::with_capacity(games.len());
        for (id, value) in games {
            let Some(table) = value.as_table() else {
                return Err(format!("profile toml: [game.{id}] must be a table"));
            };
            out.push(Self::parse_game(id, table)?);
        }
        Ok(out)
    }

    fn parse_game(id: &str, table: &toml::Table) -> Result<GameProfile, String> {
        let mut reader = TomlReader::new(format!("game.{id}"), table.clone());
        let bin_name = leak_str(
            &reader
                .string("bin_name")?
                .unwrap_or_else(|| id.to_owned()),
        );
        let title = leak_str(
            &reader
                .string("title")?
                .ok_or_else(|| format!("game.{id}: missing title"))?,
        );
        let internal_w = reader.required_u32("internal_w")?;
        let internal_h = reader.required_u32("internal_h")?;
        let sav_name = reader.string("sav")?;
        let generation = reader.optional_u32("save_generation")?;
        let (sav, save_generation) = match (sav_name, generation) {
            (Some(name), Some(generation)) => (parse_sav_layout(&name)?, generation as u8),
            (Some(name), None) => {
                let layout = parse_sav_layout(&name)?;
                (layout, generation_for_layout(&layout))
            }
            (None, Some(generation)) => (layout_for_generation(generation as u8), generation as u8),
            (None, None) => (SavLayout::OWARUSEKAI, 103),
        };
        let arc_priority = match reader.take("arc_priority") {
            None => None,
            Some(toml::Value::Array(items)) => {
                Some(leak_str_slice(items, &format!("game.{id}.arc_priority"))?)
            }
            Some(_) => return Err(format!("game.{id}.arc_priority must be an array")),
        };
        let preload_scripts = match reader.take("preload_scripts") {
            None => &[][..],
            Some(toml::Value::Array(items)) => {
                leak_str_slice(items, &format!("game.{id}.preload_scripts"))?
            }
            Some(_) => return Err(format!("game.{id}.preload_scripts must be an array")),
        };
        let entry_script = leak_str(
            &reader
                .string("entry_script")?
                .ok_or_else(|| format!("game.{id}: missing entry_script"))?,
        );
        let entry_label = leak_str(
            &reader
                .string("entry_label")?
                .ok_or_else(|| format!("game.{id}: missing entry_label"))?,
        );
        let hot_reset_hash = reader.required_u32("hot_reset_hash")?;
        let default_rct_key_hash = reader.required_u32("default_rct_key_hash")?;
        let gameplay_flags = match reader.take("gameplay_flags") {
            None => None,
            Some(toml::Value::Table(flags)) => {
                Some(parse_gameplay_flags(&format!("game.{id}.gameplay_flags"), flags)?)
            }
            Some(_) => return Err(format!("game.{id}.gameplay_flags must be a table")),
        };
        let defaults = EngineControls::defaults_for_generation(save_generation);
        let controls = match reader.take("controls") {
            None => defaults,
            Some(toml::Value::Table(controls)) => {
                parse_controls(defaults, &format!("game.{id}.controls"), controls)?
            }
            Some(_) => return Err(format!("game.{id}.controls must be a table")),
        };
        reader.finish()?;
        Ok(GameProfile {
            bin_name,
            title,
            internal_w,
            internal_h,
            sav,
            arc_priority,
            preload_scripts,
            entry_script,
            entry_label,
            hot_reset_hash,
            default_rct_key_hash,
            gameplay_flags,
            controls,
        })
    }
}

fn leak_str(value: &str) -> &'static str {
    Box::leak(value.to_owned().into_boxed_str())
}

fn leak_str_slice(items: Vec<toml::Value>, context: &str) -> Result<&'static [&'static str], String> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let toml::Value::String(text) = item else {
            return Err(format!("{context} must contain strings"));
        };
        out.push(leak_str(&text));
    }
    Ok(Box::leak(out.into_boxed_slice()))
}

fn parse_sav_layout(value: &str) -> Result<SavLayout, String> {
    if let Some(layout) = SavLayout::ALL
        .into_iter()
        .find(|layout| layout.magic.as_slice().eq_ignore_ascii_case(value.as_bytes()))
    {
        return Ok(layout);
    }
    match value.to_ascii_lowercase().as_str() {
        "v102" | "102" => Ok(SavLayout::V102),
        "v103" | "103" | "owarusekai" => Ok(SavLayout::OWARUSEKAI),
        "v104" | "104" | "fd" => Ok(SavLayout::FD),
        "v105" | "105" | "ruri" => Ok(SavLayout::RURI),
        _ => Err(format!("profile toml: unknown sav layout {value:?}")),
    }
}

fn generation_for_layout(layout: &SavLayout) -> u8 {
    if *layout == SavLayout::V102 {
        102
    } else if *layout == SavLayout::FD {
        104
    } else if *layout == SavLayout::RURI {
        105
    } else {
        103
    }
}

fn parse_gameplay_flags(context: &str, table: toml::Table) -> Result<GameplayFlags, String> {
    let mut reader = TomlReader::new(context, table);
    let title_extra_shown_flag = reader.required_u32("title_extra_shown_flag")?;
    let ending_unlock_flags = match reader.take("ending_unlock_flags") {
        Some(toml::Value::Array(items)) => {
            let mut flags = Vec::with_capacity(items.len());
            for item in items {
                let toml::Value::Integer(value) = item else {
                    return Err(format!("{context}.ending_unlock_flags must contain integers"));
                };
                flags.push(u32::try_from(value).map_err(|_| {
                    format!("{context}.ending_unlock_flags value out of range")
                })?);
            }
            Box::leak(flags.into_boxed_slice()) as &'static [u32]
        }
        Some(_) => return Err(format!("{context}.ending_unlock_flags must be an array")),
        None => &[],
    };
    reader.finish()?;
    Ok(GameplayFlags {
        title_extra_shown_flag,
        ending_unlock_flags,
    })
}

fn parse_controls(
    mut controls: EngineControls,
    context: &str,
    table: toml::Table,
) -> Result<EngineControls, String> {
    let mut reader = TomlReader::new(context, table);
    if let Some(value) = reader.optional_u32("save_generation")? {
        controls.save_generation = u8::try_from(value)
            .map_err(|_| format!("{context}.save_generation out of range"))?;
    }
    if let Some(value) = reader.string("numeric")? {
        controls.numeric = match value.as_str() {
            "x87" => NumericProfile::X87,
            "sse32" => NumericProfile::Sse32,
            _ => return Err(format!("{context}: unknown numeric {value:?}")),
        };
    }
    if let Some(value) = reader.optional_u32("minmax_arguments")? {
        controls.minmax_arguments = u8::try_from(value)
            .map_err(|_| format!("{context}.minmax_arguments out of range"))?;
    }
    if let Some(value) = reader.string("string_case")? {
        controls.string_case = match value.as_str() {
            "cp932" => StringCase::Cp932,
            "latin_fullwidth" => StringCase::LatinFullwidth,
            _ => return Err(format!("{context}: unknown string_case {value:?}")),
        };
    }
    if let Some(value) = reader.string("integer_parse")? {
        controls.integer_parse = match value.as_str() {
            "wrap32" => IntegerParse::Wrap32,
            "saturate32" => IntegerParse::Saturate32,
            _ => return Err(format!("{context}: unknown integer_parse {value:?}")),
        };
    }
    reader.bool("empty_search_absent", &mut controls.empty_search_absent)?;
    reader.bool("case_string_relations", &mut controls.case_string_relations)?;
    reader.bool("string_search_case_sensitive", &mut controls.string_search_case_sensitive)?;
    reader.bool("array_3d_legacy_stride", &mut controls.array_3d_legacy_stride)?;
    reader.bool(
        "ultra_disable_returns_previous",
        &mut controls.ultra_disable_returns_previous,
    )?;
    reader.bool("ultra_fast_mode_available", &mut controls.ultra_fast_mode_available)?;
    if let Some(sub) = reader.subtable("text")? {
        parse_text_controls(&mut controls.text_controls, sub)?;
    }
    if let Some(sub) = reader.subtable("voice")? {
        parse_voice_controls(&mut controls.voice_controls, sub)?;
    }
    if let Some(sub) = reader.subtable("screen")? {
        parse_screen_controls(&mut controls.screen_controls, sub)?;
    }
    if let Some(sub) = reader.subtable("graphics")? {
        parse_graphics_controls(&mut controls.graphics_controls, sub)?;
    }
    if let Some(sub) = reader.subtable("dialog")? {
        parse_dialog_controls(&mut controls.dialog_controls, sub)?;
    }
    if let Some(sub) = reader.subtable("audio")? {
        parse_audio_controls(&mut controls.audio_controls, sub)?;
    }
    if let Some(sub) = reader.subtable("platform")? {
        parse_platform_controls(&mut controls.platform_controls, sub)?;
    }
    if let Some(sub) = reader.subtable("external")? {
        parse_external_controls(&mut controls.external_controls, sub)?;
    }
    if let Some(sub) = reader.subtable("event")? {
        let mut reader = sub;
        reader.bool("release_registers_hook", &mut controls.event_controls.release_registers_hook)?;
        reader.finish()?;
    }
    reader.finish()?;
    Ok(controls)
}

fn parse_text_controls(out: &mut TextControls, mut reader: TomlReader) -> Result<(), String> {
    reader.bool("legacy_font_defaults", &mut out.legacy_font_defaults)?;
    reader.bool("overlay_saves_style", &mut out.overlay_saves_style)?;
    reader.bool("overlay_suppresses_message", &mut out.overlay_suppresses_message)?;
    reader.bool("message_first_line_only", &mut out.message_first_line_only)?;
    reader.bool("uppercase_pause_event", &mut out.uppercase_pause_event)?;
    reader.bool("x_control_event", &mut out.x_control_event)?;
    reader.bool("history_suppresses_message", &mut out.history_suppresses_message)?;
    reader.finish()
}

fn parse_voice_controls(out: &mut VoiceControls, mut reader: TomlReader) -> Result<(), String> {
    if let Some(value) = reader.string("marker")? {
        out.marker = match value.as_str() {
            "prefix" => VoiceMarker::Prefix,
            "exact" => VoiceMarker::Exact,
            "none" => VoiceMarker::None,
            _ => return Err(format!("{}: unknown voice marker {value:?}", reader.context)),
        };
    }
    reader.bool("force_overrides_skip", &mut out.force_overrides_skip)?;
    reader.finish()
}

fn parse_screen_controls(out: &mut ScreenControls, mut reader: TomlReader) -> Result<(), String> {
    if let Some(value) = reader.string("coordinate_mode")? {
        out.coordinate_mode = match value.as_str() {
            "identity" => CoordinateMode::Identity,
            "fixed1000" => CoordinateMode::Fixed1000,
            "double" => CoordinateMode::Double,
            _ => {
                return Err(format!(
                    "{}: unknown coordinate_mode {value:?}", reader.context
                ));
            }
        };
    }
    if let Some(value) = reader.optional_i64("home_direction")? {
        out.home_direction = i8::try_from(value)
            .map_err(|_| format!("{}.home_direction out of range", reader.context))?;
    }
    reader.bool("home_modulo", &mut out.home_modulo)?;
    reader.bool("home_affects_input", &mut out.home_affects_input)?;
    if let Some(value) = reader.string("integer_conversion")? {
        out.integer_conversion = match value.as_str() {
            "x87" => IntegerConversion::X87,
            "sse32" => IntegerConversion::Sse32,
            _ => {
                return Err(format!(
                    "{}: unknown integer_conversion {value:?}", reader.context
                ));
            }
        };
    }
    reader.bool("cursor_reset_sentinel", &mut out.cursor_reset_sentinel)?;
    reader.finish()
}

fn parse_graphics_controls(
    out: &mut GraphicsControls,
    mut reader: TomlReader,
) -> Result<(), String> {
    reader.bool("mulcopy_available", &mut out.mulcopy_available)?;
    reader.bool("optional_mulcopy_coordinates", &mut out.optional_mulcopy_coordinates)?;
    if let Some(value) = reader.optional_u32("extcopy_color_bytes")? {
        if value != 3 && value != 4 {
            return Err(format!(
                "{}.extcopy_color_bytes must be 3 or 4", reader.context
            ));
        }
        out.extcopy_color_bytes = value as u8;
    }
    reader.bool("indexed_extcopy", &mut out.indexed_extcopy)?;
    reader.finish()
}

fn parse_dialog_controls(out: &mut DialogControls, mut reader: TomlReader) -> Result<(), String> {
    reader.bool("reset_playback_modes", &mut out.reset_playback_modes)?;
    reader.bool("reset_error_playback_modes", &mut out.reset_error_playback_modes)?;
    if let Some(value) = reader.optional_u32("warning_retrycancel_flags")? {
        out.warning_retrycancel_flags = u8::try_from(value)
            .map_err(|_| format!("{}.warning_retrycancel_flags out of range", reader.context))?;
    }
    reader.finish()
}

fn parse_audio_controls(out: &mut AudioControls, mut reader: TomlReader) -> Result<(), String> {
    if let Some(value) = reader.take("extensions") {
        let toml::Value::Array(items) = value else {
            return Err(format!("{}.extensions must be an array", reader.context));
        };
        if items.len() != out.extensions.len() {
            return Err(format!(
                "{}.extensions must contain {} entries", reader.context,
                out.extensions.len()
            ));
        }
        for (slot, item) in out.extensions.iter_mut().zip(items) {
            let toml::Value::String(extension) = item else {
                return Err(format!("{}.extensions must contain strings", reader.context));
            };
            if !extension.starts_with('.') {
                return Err(format!(
                    "{}.extensions entry {extension:?} must start with '.'", reader.context
                ));
            }
            *slot = leak_str(&extension);
        }
    }
    reader.finish()
}

fn parse_platform_controls(
    out: &mut PlatformControls,
    mut reader: TomlReader,
) -> Result<(), String> {
    if let Some(value) = reader.string("containment")? {
        out.containment = match value.as_str() {
            "modern_margin_inclusive" => PlatformContainment::ModernMarginInclusive,
            "fixed_offset_inclusive" => PlatformContainment::FixedOffsetInclusive,
            "legacy_exclusive" => PlatformContainment::LegacyExclusive,
            "unavailable" => PlatformContainment::Unavailable,
            _ => {
                return Err(format!(
                    "{}: unknown containment {value:?}", reader.context
                ));
            }
        };
    }
    if let Some(value) = reader.string("mouse_move")? {
        out.mouse_move = match value.as_str() {
            "modern" => PlatformMouseMove::Modern,
            "fixed_plus" => PlatformMouseMove::FixedPlus,
            "fixed_minus" => PlatformMouseMove::FixedMinus,
            "legacy_identity" => PlatformMouseMove::LegacyIdentity,
            _ => return Err(format!("{}: unknown mouse_move {value:?}", reader.context)),
        };
    }
    reader.bool("keyboard_enable_clears_caps", &mut out.keyboard_enable_clears_caps)?;
    reader.finish()
}

fn parse_external_controls(
    out: &mut ExternalControls,
    mut reader: TomlReader,
) -> Result<(), String> {
    if let Some(value) = reader.string("license")? {
        out.license = match value.as_str() {
            "native_constant_zero" => LicenseMode::NativeConstantZero,
            "cryptoapi_user_license" => LicenseMode::CryptoApiUserLicense,
            _ => return Err(format!("{}: unknown license {value:?}", reader.context)),
        };
    }
    reader.finish()
}

struct TomlReader {
    context: String,
    table: toml::Table,
}

impl TomlReader {
    fn new(context: impl Into<String>, table: toml::Table) -> Self {
        Self {
            context: context.into(),
            table,
        }
    }
    fn take(&mut self, key: &str) -> Option<toml::Value> {
        self.table.remove(key)
    }
    fn bool(&mut self, key: &str, out: &mut bool) -> Result<(), String> {
        match self.table.remove(key) {
            None => Ok(()),
            Some(toml::Value::Boolean(value)) => {
                *out = value;
                Ok(())
            }
            Some(_) => Err(format!("{}.{key} must be a bool", self.context)),
        }
    }
    fn string(&mut self, key: &str) -> Result<Option<String>, String> {
        match self.table.remove(key) {
            None => Ok(None),
            Some(toml::Value::String(value)) => Ok(Some(value)),
            Some(_) => Err(format!("{}.{key} must be a string", self.context)),
        }
    }
    fn optional_i64(&mut self, key: &str) -> Result<Option<i64>, String> {
        match self.table.remove(key) {
            None => Ok(None),
            Some(toml::Value::Integer(value)) => Ok(Some(value)),
            Some(_) => Err(format!("{}.{key} must be an integer", self.context)),
        }
    }
    fn optional_u32(&mut self, key: &str) -> Result<Option<u32>, String> {
        match self.optional_i64(key)? {
            None => Ok(None),
            Some(value) => u32::try_from(value)
                .map(Some)
                .map_err(|_| format!("{}.{key} out of range", self.context)),
        }
    }
    fn required_u32(&mut self, key: &str) -> Result<u32, String> {
        self.optional_u32(key)?
            .ok_or_else(|| format!("{}: missing {key}", self.context))
    }
    fn subtable(&mut self, key: &str) -> Result<Option<TomlReader>, String> {
        match self.table.remove(key) {
            None => Ok(None),
            Some(toml::Value::Table(table)) => Ok(Some(TomlReader::new(
                format!("{}.{key}", self.context),
                table,
            ))),
            Some(_) => Err(format!("{}.{key} must be a table", self.context)),
        }
    }
    fn finish(self) -> Result<(), String> {
        if let Some((key, _)) = self.table.into_iter().next() {
            return Err(format!("{}: unknown key {key}", self.context));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_toml_profiles_match_constants() {
        let table = GameProfile::load_table().expect("embedded profiles parse");
        for expected in [
            &GameProfile::OWARUSEKAI,
            &GameProfile::RURI,
            &GameProfile::PARADISE,
        ] {
            let parsed = table
                .get(expected.bin_name)
                .unwrap_or_else(|| panic!("missing {}", expected.bin_name));
            assert_eq!(parsed, expected);
            assert!(profiles().iter().any(|profile| profile == expected));
        }
        assert_eq!(profiles().len(), 3);
        assert_eq!(PROFILE_RECORDS.len(), 3);
    }

    #[test]
    fn game_profiles_follow_generation_controls() {
        let owari = &GameProfile::OWARUSEKAI;
        assert_eq!(owari.save_generation(), 103);
        assert_eq!(owari.controls, EngineControls::defaults_for_generation(103));
        assert!(owari.controls.text_controls.legacy_font_defaults);
        assert_eq!(owari.controls.numeric, NumericProfile::X87);
        assert_eq!(owari.controls.string_case, StringCase::Cp932);
        assert_eq!(owari.controls.screen_controls.coordinate_mode, CoordinateMode::Identity);
        assert_eq!(owari.controls.audio_controls.extensions, [".wav", ".ogg"]);
        assert_eq!(owari.controls.dialog_controls.warning_retrycancel_flags, 37);
        assert_eq!(owari.sav, SavLayout::OWARUSEKAI);

        let paradise = &GameProfile::PARADISE;
        assert_eq!(paradise.save_generation(), 104);
        assert_eq!(paradise.controls, EngineControls::defaults_for_generation(104));
        assert!(!paradise.controls.text_controls.legacy_font_defaults);
        assert_eq!(paradise.controls.numeric, NumericProfile::X87);
        assert_eq!(paradise.controls.string_case, StringCase::Cp932);
        assert_eq!(paradise.controls.screen_controls.coordinate_mode, CoordinateMode::Double);
        assert_eq!(paradise.controls.audio_controls.extensions, [".wav", ".ogg"]);
        assert_eq!(paradise.controls.dialog_controls.warning_retrycancel_flags, 37);
        assert_eq!(paradise.sav, SavLayout::FD);

        let ruri = &GameProfile::RURI;
        assert_eq!(ruri.save_generation(), 105);
        assert_eq!(ruri.controls, EngineControls::defaults_for_generation(105));
        assert!(!ruri.controls.text_controls.legacy_font_defaults);
        assert_eq!(ruri.controls.numeric, NumericProfile::Sse32);
        assert_eq!(ruri.controls.string_case, StringCase::LatinFullwidth);
        assert_eq!(ruri.controls.screen_controls.coordinate_mode, CoordinateMode::Double);
        assert_eq!(ruri.controls.audio_controls.extensions, [".wav", ".ogg"]);
        assert_eq!(ruri.controls.dialog_controls.warning_retrycancel_flags, 37);
        assert_eq!(ruri.sav, SavLayout::RURI);

        for profile in profiles() {
            assert_eq!(profile.sav, layout_for_generation(profile.save_generation()));
        }
        assert_eq!(layout_for_generation(102), SavLayout::V102);
        assert_eq!(layout_for_generation(103), SavLayout::OWARUSEKAI);
        assert_eq!(layout_for_generation(104), SavLayout::FD);
        assert_eq!(layout_for_generation(105), SavLayout::RURI);
        assert_eq!(layout_for_generation(0), SavLayout::OWARUSEKAI);
    }

    #[test]
    fn parse_profiles_reads_controls_overrides() {
        let source = r#"
[game.demo]
bin_name = "demo"
title = "Demo"
internal_w = 1280
internal_h = 720
sav = "MajiroSavV1.102"
save_generation = 105
preload_scripts = ["pic"]
entry_script = "start"
entry_label = "$init@GLOBAL"
hot_reset_hash = 0x38579896
default_rct_key_hash = 0x9CACE44B

[game.demo.controls]
numeric = "sse32"
string_case = "cp932"
array_3d_legacy_stride = true

[game.demo.controls.audio]
extensions = [".ogg", ".wav"]

[game.demo.controls.dialog]
warning_retrycancel_flags = 53
reset_playback_modes = false

[game.demo.controls.screen]
coordinate_mode = "fixed1000"
home_direction = -1

[game.demo.controls.graphics]
extcopy_color_bytes = 3
indexed_extcopy = false
"#;
        let parsed = GameProfile::parse_profiles(source).expect("parse overrides");
        assert_eq!(parsed.len(), 1);
        let demo = &parsed[0];
        assert_eq!(demo.bin_name, "demo");
        assert_eq!(demo.sav, SavLayout::V102);
        assert_eq!(demo.save_generation(), 105);
        assert_eq!(demo.arc_priority, None);
        assert_eq!(demo.preload_scripts, &["pic"]);
        assert_eq!(demo.gameplay_flags, None);
        let defaults = EngineControls::defaults_for_generation(105);
        assert_eq!(demo.controls.numeric, NumericProfile::Sse32);
        assert_eq!(demo.controls.string_case, StringCase::Cp932);
        assert_eq!(demo.controls.integer_parse, defaults.integer_parse);
        assert!(demo.controls.array_3d_legacy_stride);
        assert!(demo.controls.case_string_relations);
        assert_eq!(demo.controls.audio_controls.extensions, [".ogg", ".wav"]);
        assert_eq!(demo.controls.dialog_controls.warning_retrycancel_flags, 53);
        assert!(!demo.controls.dialog_controls.reset_playback_modes);
        assert!(demo.controls.dialog_controls.reset_error_playback_modes);
        assert_eq!(
            demo.controls.screen_controls.coordinate_mode,
            CoordinateMode::Fixed1000
        );
        assert_eq!(demo.controls.screen_controls.home_direction, -1);
        assert_eq!(
            demo.controls.screen_controls.integer_conversion,
            defaults.screen_controls.integer_conversion
        );
        assert_eq!(
            demo.controls.platform_controls,
            defaults.platform_controls
        );
        assert_eq!(
            demo.controls.external_controls,
            defaults.external_controls
        );
        assert_eq!(
            demo.controls.voice_controls,
            defaults.voice_controls
        );
        assert_eq!(demo.controls.graphics_controls.extcopy_color_bytes, 3);
        assert!(!demo.controls.graphics_controls.indexed_extcopy);
        assert_eq!(
            demo.controls.graphics_controls.optional_mulcopy_coordinates,
            defaults.graphics_controls.optional_mulcopy_coordinates
        );
    }

    #[test]
    fn parse_profiles_rejects_invalid_graphics_profile() {
        let source = r#"
[game.bad]
title = "Bad"
internal_w = 1024
internal_h = 576
entry_script = "start"
entry_label = "$init@GLOBAL"
hot_reset_hash = 1
default_rct_key_hash = 2

[game.bad.controls.graphics]
extcopy_color_bytes = 5
"#;
        let error = GameProfile::parse_profiles(source).unwrap_err();
        assert!(error.contains("extcopy_color_bytes"), "{error}");
    }

    #[test]
    fn parse_profiles_rejects_unknown_controls_and_keys() {
        let source = r#"
[game.bad]
title = "Bad"
internal_w = 1024
internal_h = 576
entry_script = "start"
entry_label = "$init@GLOBAL"
hot_reset_hash = 1
default_rct_key_hash = 2

[game.bad.controls]
unknown_switch = true
"#;
        let error = GameProfile::parse_profiles(source).unwrap_err();
        assert!(error.contains("unknown key unknown_switch"), "{error}");
        let missing = GameProfile::parse_profiles("[game.bad]\ntitle = \"Bad\"\n").unwrap_err();
        assert!(missing.contains("missing"), "{missing}");
    }
}
