/// 字符串大小写折叠策略（emulator `string_case`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringCase {
    /// 旧 CRT 语义：额外折叠 CP932 扩展区的希腊/西里尔字母，并按码元比较。
    Cp932,
    /// 现代语义：仅 ASCII 与全角拉丁字母折叠，按 CP932 字节序比较。
    LatinFullwidth,
}

/// 整数字符串解析溢出策略（emulator `integer_parse`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegerParse {
    Wrap32,
    Saturate32,
}

/// VM 侧行为开关，由引擎档案构造后通过 `Vm::set_controls` 注入。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VmControls {
    pub string_case: StringCase,
    pub string_search_case_sensitive: bool,
    pub empty_search_absent: bool,
    pub integer_parse: IntegerParse,
    pub minmax_arguments: u8,
    pub ultra_fast_mode_available: bool,
    pub ultra_disable_returns_previous: bool,
}

impl Default for VmControls {
    /// legacy（emulator save=103、无额外 API 证据）默认档案。
    fn default() -> Self {
        Self {
            string_case: StringCase::Cp932,
            string_search_case_sensitive: false,
            empty_search_absent: true,
            integer_parse: IntegerParse::Wrap32,
            minmax_arguments: 2,
            ultra_fast_mode_available: false,
            ultra_disable_returns_previous: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_matches_emulator_legacy_profile() {
        let controls = VmControls::default();
        assert_eq!(controls.string_case, StringCase::Cp932);
        assert!(!controls.string_search_case_sensitive);
        assert!(controls.empty_search_absent);
        assert_eq!(controls.integer_parse, IntegerParse::Wrap32);
        assert_eq!(controls.minmax_arguments, 2);
        assert!(!controls.ultra_fast_mode_available);
        assert!(!controls.ultra_disable_returns_previous);
    }
}
