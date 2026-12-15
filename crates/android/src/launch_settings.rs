use serde_json::{Map, Value};

/// 宿主语言选择，取值与 TYN `SETTINGS_JSON.gameLanguage` 一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameLanguage {
    Auto,
    Ja,
    ZhCn,
}

impl GameLanguage {
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "auto" => Some(Self::Auto),
            "ja" => Some(Self::Ja),
            "zh-CN" => Some(Self::ZhCn),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Ja => "ja",
            Self::ZhCn => "zh-CN",
        }
    }
}

/// TYN 启动设置（`SETTINGS_JSON` + 旧版 `language` extra）的解析结果。
///
/// 当前 Majiro 宿主只有主音量能映射到引擎（`vm::host::Host::set_*_master_volume`，见
/// [`LaunchSettings::master_volumes`]）；文字速度、开关与 quickBar 没有对应的引擎字段，
/// 仅保留解析结果供日志/文档，不写入游戏设置文件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSettings {
    pub game_language: GameLanguage,
    pub text_speed: Option<u8>,
    pub read_text_speed: Option<u8>,
    pub auto_speed: Option<u8>,
    pub bgm_volume: Option<u8>,
    pub voice_volume: Option<u8>,
    pub se_volume: Option<u8>,
    pub stop_voice_on_advance: Option<bool>,
    pub screen_effects: Option<bool>,
    pub sprite_animation: Option<bool>,
    pub quick_bar: Option<bool>,
}

/// 解析 TYN 启动设置；任何坏输入都不阻止启动，只记日志并回退默认值。
pub fn parse(json: &str, legacy_language: &str) -> LaunchSettings {
    let values = match serde_json::from_str::<Map<String, Value>>(json) {
        Ok(values) => values,
        Err(error) => {
            eprintln!("[SETTINGS] ignoring invalid or missing SETTINGS_JSON: {error}");
            Map::new()
        }
    };
    let reader = Reader { values };
    let game_language = resolve_language(&reader, legacy_language);
    LaunchSettings {
        game_language,
        text_speed: reader.percent("textSpeed"),
        read_text_speed: reader.percent("readTextSpeed"),
        auto_speed: reader.percent("autoSpeed"),
        bgm_volume: reader.percent("bgmVolume"),
        voice_volume: reader.percent("voiceVolume"),
        se_volume: reader.percent("seVolume"),
        stop_voice_on_advance: reader.boolean("stopVoiceOnAdvance"),
        screen_effects: reader.boolean("screenEffects"),
        sprite_animation: reader.boolean("spriteAnimation"),
        quick_bar: reader.boolean("quickBar"),
    }
}

impl LaunchSettings {
    pub fn game_language(&self) -> GameLanguage {
        self.game_language
    }

    /// 0..100 的百分比音量换算为宿主 0..1000（乘 10）；返回 (bgm, voice, se)，
    /// 仅当对应字段有效出现时为 `Some`。
    pub fn master_volumes(&self) -> (Option<i32>, Option<i32>, Option<i32>) {
        let scale = |value: Option<u8>| value.map(|percent| i32::from(percent) * 10);
        (
            scale(self.bgm_volume),
            scale(self.voice_volume),
            scale(self.se_volume),
        )
    }
}

// 旧版非空且合法的 language 优先于 SETTINGS_JSON；其余 legacy 值无效，回落到 JSON 值。
fn resolve_language(reader: &Reader, legacy_language: &str) -> GameLanguage {
    if !legacy_language.is_empty() {
        match GameLanguage::from_tag(legacy_language) {
            Some(language) => return language,
            None => {
                eprintln!("[SETTINGS] ignoring invalid legacy language {legacy_language:?}")
            }
        }
    }
    match reader.values.get("gameLanguage") {
        None => {
            eprintln!("[SETTINGS] gameLanguage missing; using auto");
            GameLanguage::Auto
        }
        Some(value) => match value.as_str().and_then(GameLanguage::from_tag) {
            Some(language) => language,
            None => {
                eprintln!("[SETTINGS] ignoring invalid SETTINGS_JSON field gameLanguage");
                GameLanguage::Auto
            }
        },
    }
}

struct Reader {
    values: Map<String, Value>,
}

impl Reader {
    fn field<T>(&self, key: &str, parse: impl FnOnce(&Value) -> Option<T>) -> Option<T> {
        let value = self.values.get(key)?;
        let result = parse(value);
        if result.is_none() {
            eprintln!("[SETTINGS] ignoring invalid SETTINGS_JSON field {key}");
        }
        result
    }

    // 越界整数按启动协议 clamp；超出 i64 的正 u64 按 100 处理，其他类型（小数/字符串等）忽略。
    fn percent(&self, key: &str) -> Option<u8> {
        self.field(key, |value| match value.as_i64() {
            Some(number) => Some(number.clamp(0, 100) as u8),
            None => value.is_u64().then_some(100),
        })
    }

    fn boolean(&self, key: &str) -> Option<bool> {
        self.field(key, Value::as_bool)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_settings_are_parsed() {
        let settings = parse(
            r#"{
            "gameLanguage":"zh-CN","textSpeed":78,"readTextSpeed":19,"autoSpeed":100,
            "bgmVolume":25,"voiceVolume":62,"seVolume":0,"stopVoiceOnAdvance":true,
            "screenEffects":false,"spriteAnimation":false,"quickBar":false,
            "unknownField":{"keep":"ignored"}
        }"#,
            "",
        );
        assert_eq!(settings.game_language(), GameLanguage::ZhCn);
        assert_eq!(settings.game_language.as_str(), "zh-CN");
        assert_eq!(settings.text_speed, Some(78));
        assert_eq!(settings.read_text_speed, Some(19));
        assert_eq!(settings.auto_speed, Some(100));
        assert_eq!(settings.bgm_volume, Some(25));
        assert_eq!(settings.voice_volume, Some(62));
        assert_eq!(settings.se_volume, Some(0));
        assert_eq!(settings.stop_voice_on_advance, Some(true));
        assert_eq!(settings.screen_effects, Some(false));
        assert_eq!(settings.sprite_animation, Some(false));
        assert_eq!(settings.quick_bar, Some(false));
        assert_eq!(settings.master_volumes(), (Some(250), Some(620), Some(0)));
    }

    #[test]
    fn legacy_language_precedes_json_when_valid() {
        let json = r#"{"gameLanguage":"ja"}"#;
        assert_eq!(parse(json, "auto").game_language(), GameLanguage::Auto);
        assert_eq!(parse(json, "zh-CN").game_language(), GameLanguage::ZhCn);
        assert_eq!(
            parse(json, "fr").game_language(),
            GameLanguage::Ja,
            "invalid legacy language falls back to JSON"
        );
        assert_eq!(
            parse(r#"{"gameLanguage":"zh-CN"}"#, "fr").game_language(),
            GameLanguage::ZhCn
        );
        assert_eq!(
            parse(r#"{"gameLanguage":"fr"}"#, "fr").game_language(),
            GameLanguage::Auto
        );
        assert_eq!(parse("{}", "ja").game_language(), GameLanguage::Ja);
        assert_eq!(parse("{}", "").game_language(), GameLanguage::Auto);
        assert_eq!(parse("{}", "fra").game_language(), GameLanguage::Auto);
    }

    #[test]
    fn missing_values_default_safely() {
        let settings = parse("{}", "");
        assert_eq!(settings.game_language(), GameLanguage::Auto);
        assert_eq!(settings.text_speed, None);
        assert_eq!(settings.read_text_speed, None);
        assert_eq!(settings.auto_speed, None);
        assert_eq!(settings.bgm_volume, None);
        assert_eq!(settings.voice_volume, None);
        assert_eq!(settings.se_volume, None);
        assert_eq!(settings.stop_voice_on_advance, None);
        assert_eq!(settings.screen_effects, None);
        assert_eq!(settings.sprite_animation, None);
        assert_eq!(settings.quick_bar, None);
        assert_eq!(settings.master_volumes(), (None, None, None));
    }

    #[test]
    fn out_of_range_integers_are_clamped() {
        let settings = parse(
            r#"{"textSpeed":101,"readTextSpeed":-1,"autoSpeed":-9223372036854775808,
            "bgmVolume":18446744073709551615,"voiceVolume":-5,"seVolume":1000}"#,
            "",
        );
        assert_eq!(settings.text_speed, Some(100));
        assert_eq!(settings.read_text_speed, Some(0));
        assert_eq!(settings.auto_speed, Some(0));
        assert_eq!(settings.bgm_volume, Some(100));
        assert_eq!(settings.voice_volume, Some(0));
        assert_eq!(settings.se_volume, Some(100));
        assert_eq!(settings.master_volumes(), (Some(1000), Some(0), Some(1000)));
    }

    #[test]
    fn invalid_fields_are_ignored_individually() {
        let settings = parse(
            r#"{"gameLanguage":"fr","textSpeed":50.5,"readTextSpeed":false,"autoSpeed":1.0,
            "bgmVolume":"17","voiceVolume":1e30,"seVolume":50,"stopVoiceOnAdvance":1,
            "screenEffects":null,"spriteAnimation":"true","quickBar":[]}"#,
            "",
        );
        assert_eq!(settings.game_language(), GameLanguage::Auto);
        assert_eq!(settings.text_speed, None);
        assert_eq!(settings.read_text_speed, None);
        assert_eq!(settings.auto_speed, None);
        assert_eq!(settings.bgm_volume, None);
        assert_eq!(settings.voice_volume, None);
        assert_eq!(settings.se_volume, Some(50));
        assert_eq!(settings.stop_voice_on_advance, None);
        assert_eq!(settings.screen_effects, None);
        assert_eq!(settings.sprite_animation, None);
        assert_eq!(settings.quick_bar, None);
        assert_eq!(settings.master_volumes(), (None, None, Some(500)));
    }

    #[test]
    fn malformed_json_is_treated_as_empty_object() {
        for malformed in [
            "",
            "[]",
            "null",
            "{",
            "{\"quickBar\":false} trailing",
            "\"text\"",
        ] {
            let settings = parse(malformed, "");
            assert_eq!(settings.game_language(), GameLanguage::Auto, "{malformed:?}");
            assert_eq!(settings.quick_bar, None, "{malformed:?}");
            assert_eq!(settings.se_volume, None, "{malformed:?}");
        }
    }

    #[test]
    fn language_tags_round_trip() {
        for language in [GameLanguage::Auto, GameLanguage::Ja, GameLanguage::ZhCn] {
            assert_eq!(GameLanguage::from_tag(language.as_str()), Some(language));
        }
        assert_eq!(GameLanguage::from_tag("zh-cn"), None);
        assert_eq!(GameLanguage::from_tag(""), None);
    }
}
