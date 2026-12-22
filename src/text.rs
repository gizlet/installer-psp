//! Bilingual Simplified Chinese and English UI strings + font glyph seed.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

impl Lang {
    /// Parses a BCP-47 language tag (e.g. `zh-CN`, `zh-TW`, `en`, `en-US`).
    pub fn from_code(code: &str) -> Lang {
        let lower = code.trim().to_ascii_lowercase();
        if lower.starts_with("en") {
            Lang::En
        } else if lower.starts_with("zh") || lower.is_empty() {
            Lang::Zh
        } else {
            Lang::En
        }
    }

    /// Reads `GIZLET_LANG`; defaults to Chinese unless English (or another non-zh locale) is requested.
    pub fn detect() -> Lang {
        match std::env::var("GIZLET_LANG") {
            Ok(v) => Self::from_code(&v),
            Err(_) => Lang::Zh,
        }
    }

    pub fn toggle(self) -> Lang {
        match self {
            Lang::Zh => Lang::En,
            Lang::En => Lang::Zh,
        }
    }

    pub fn pick<'a>(self, zh: &'a str, en: &'a str) -> &'a str {
        match self {
            Lang::Zh => zh,
            Lang::En => en,
        }
    }

    /// Picks a localized string from a `zh-CN`/`zh-TW`/`ja` map with fallback to `default`.
    pub fn pick_map<'a>(self, default: &'a str, localized: &'a BTreeMap<String, String>) -> &'a str {
        match self {
            Lang::Zh => localized
                .get("zh-CN")
                .or_else(|| localized.get("zh"))
                .or_else(|| localized.get("zh-TW"))
                .map(String::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(default),
            Lang::En => {
                if !default.trim().is_empty() {
                    default
                } else {
                    localized.values().next().map(String::as_str).unwrap_or("")
                }
            }
        }
    }
}

/// All Chinese glyphs and punctuation drawn by the interface so `rayui`
/// rasterizes them ahead of the first frame without runtime stalls.
pub const SEED: &str = concat!(
    "安装器全部可已未找到启动批量刷新索引筛选切换语言退出文件存储卷检测到请按",
    "缺少权限系统应用详情中开启儿童模式受限主机服务离线演示模式",
    "正在后台下载队列排队等待确认扫描本地游戏资源目录路径压缩包",
    "就绪缺资源离线不可用启动失败成功取消空间不足部分匹配需要",
    "当前没有匹配任何项条目规则清单为空无挂载外置卡片盘",
    "款个共件第页项·—–…×→●⚠✓（）：，。！？/+-%0123456789",
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_tags_and_toggles() {
        assert_eq!(Lang::from_code("zh-CN"), Lang::Zh);
        assert_eq!(Lang::from_code("zh-TW"), Lang::Zh);
        assert_eq!(Lang::from_code("en"), Lang::En);
        assert_eq!(Lang::from_code("en-US"), Lang::En);
        assert_eq!(Lang::Zh.toggle(), Lang::En);
        assert_eq!(Lang::En.toggle(), Lang::Zh);
    }

    #[test]
    fn picks_localized_map_entries() {
        let mut map = BTreeMap::new();
        map.insert("zh-CN".to_string(), "魂斗罗".to_string());
        assert_eq!(Lang::Zh.pick_map("Contra", &map), "魂斗罗");
        assert_eq!(Lang::En.pick_map("Contra", &map), "Contra");
    }
}
