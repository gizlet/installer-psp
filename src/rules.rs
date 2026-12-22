//! Loading and grouping bundled `rules/asset-rules.json` definitions.

use crate::text::Lang;
use raylib_sys::Color;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Relative POSIX path inside the package passed to `assets.scan`.
pub const RELATIVE_RULES_PATH: &str = "rules/asset-rules.json";

const DEFAULT_ACCENT: Color = Color { r: 59, g: 130, b: 246, a: 255 };

fn default_kind() -> String {
    "file".to_string()
}

#[derive(Clone, Debug, Deserialize)]
pub struct RulesFile {
    pub schema: u32,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub titles: BTreeMap<String, String>,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub accent: String,
    #[serde(default)]
    pub entries: Vec<RuleEntry>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RuleEntry {
    #[serde(default)]
    pub repo: String,
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    pub asset: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub detect: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotSpec {
    pub asset: String,
    pub kind: String,
}

/// One grouped game row (merging multi-slot entries sharing `(repo, id)` such as NAOMI `rom` + `bios`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameEntry {
    pub repo: String,
    pub id: String,
    pub name: String,
    pub names: BTreeMap<String, String>,
    pub slots: Vec<SlotSpec>,
}

impl GameEntry {
    pub fn display_name(&self, lang: Lang) -> &str {
        let fallback = if self.name.is_empty() { &self.id } else { &self.name };
        lang.pick_map(fallback, &self.names)
    }

    /// Secondary subtitle name (e.g. English name when showing Chinese) if distinct.
    pub fn secondary_name(&self, lang: Lang) -> Option<&str> {
        let primary = self.display_name(lang);
        match lang {
            Lang::Zh if !self.name.is_empty() && self.name != primary => Some(&self.name),
            Lang::En => self.names.get("zh-CN").map(String::as_str).filter(|s| !s.is_empty() && *s != primary),
            _ => None,
        }
    }

    /// Index of the primary slot (preferring `rom`, `gamedata`, or `game`) for display paths.
    pub fn primary_slot_index(&self) -> usize {
        self.slots.iter().position(|s| matches!(s.asset.as_str(), "rom" | "gamedata" | "game")).unwrap_or(0)
    }
}

#[derive(Clone, Debug)]
pub struct Catalog {
    pub slug: String,
    pub title: String,
    pub titles: BTreeMap<String, String>,
    pub subtitle: String,
    pub accent: Color,
    pub games: Vec<GameEntry>,
    pub source_path: Option<PathBuf>,
}

impl Catalog {
    pub fn localized_title(&self, lang: Lang) -> &str {
        let fallback = if self.title.is_empty() { "Store Installer" } else { &self.title };
        lang.pick_map(fallback, &self.titles)
    }

    /// Resolves and loads `rules/asset-rules.json` from `INSTALLER_RULES`, `GIZLET_APP_DIR`,
    /// the executable's package root (`exe/../..`), or the current working directory.
    pub fn load_default() -> Result<Self, String> {
        let candidates = candidate_paths();
        let mut tried = Vec::new();
        for path in candidates {
            if path.is_file() {
                return Self::load_from_path(&path);
            }
            tried.push(path.display().to_string());
        }
        Err(format!("could not find {RELATIVE_RULES_PATH} (checked: {})", tried.join(", ")))
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        let mut catalog = Self::from_json_str(&text)?;
        catalog.source_path = Some(path.to_path_buf());
        Ok(catalog)
    }

    pub fn from_json_str(text: &str) -> Result<Self, String> {
        let raw: RulesFile = serde_json::from_str(text).map_err(|e| format!("invalid rules JSON: {e}"))?;
        if raw.schema != 1 {
            return Err(format!("unsupported rules schema {}; expected 1", raw.schema));
        }

        let mut games: Vec<GameEntry> = Vec::new();
        let mut index_by_key: HashMap<(String, String), usize> = HashMap::new();

        for entry in raw.entries {
            let key = (entry.repo.clone(), entry.id.clone());
            let slot = SlotSpec { asset: entry.asset, kind: entry.kind };
            if let Some(&idx) = index_by_key.get(&key) {
                let existing = &mut games[idx];
                if existing.name.is_empty() && !entry.name.is_empty() {
                    existing.name = entry.name;
                }
                for (k, v) in entry.names {
                    existing.names.entry(k).or_insert(v);
                }
                if !existing.slots.iter().any(|s| s.asset == slot.asset) {
                    existing.slots.push(slot);
                }
            } else {
                let idx = games.len();
                index_by_key.insert(key, idx);
                games.push(GameEntry {
                    repo: entry.repo,
                    id: entry.id,
                    name: entry.name,
                    names: entry.names,
                    slots: vec![slot],
                });
            }
        }

        Ok(Catalog {
            slug: raw.slug,
            title: raw.title,
            titles: raw.titles,
            subtitle: raw.subtitle,
            accent: parse_hex_color(&raw.accent).unwrap_or(DEFAULT_ACCENT),
            games,
            source_path: None,
        })
    }

    /// Returns a fallback empty catalog when the rules file failed to load, so the UI can still render an error.
    pub fn empty_fallback() -> Self {
        Self {
            slug: "installer".into(),
            title: "Store Installer".into(),
            titles: BTreeMap::from([("zh-CN".into(), "商店安装器".into())]),
            subtitle: String::new(),
            accent: DEFAULT_ACCENT,
            games: Vec::new(),
            source_path: None,
        }
    }

    /// Collects all unique characters across titles, subtitle, and game names for `rayui` font seeding.
    pub fn seed_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&self.title);
        for v in self.titles.values() {
            out.push_str(v);
        }
        out.push_str(&self.subtitle);
        for g in &self.games {
            out.push_str(&g.name);
            for v in g.names.values() {
                out.push_str(v);
            }
        }
        out
    }
}

pub fn candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(explicit) = std::env::var_os("INSTALLER_RULES").filter(|v| !v.is_empty()) {
        out.push(PathBuf::from(explicit));
    }
    if let Some(app_dir) = std::env::var_os("GIZLET_APP_DIR").filter(|v| !v.is_empty()) {
        out.push(PathBuf::from(app_dir).join(RELATIVE_RULES_PATH));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(pkg_root) = exe.parent().and_then(Path::parent) {
            out.push(pkg_root.join(RELATIVE_RULES_PATH));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        out.push(cwd.join(RELATIVE_RULES_PATH));
    }
    out
}

pub fn parse_hex_color(s: &str) -> Option<Color> {
    let hex = s.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color { r, g, b, a: 255 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_multi_slot_entries_by_repo_and_id() {
        let json = r##"{
            "schema": 1,
            "slug": "naomi",
            "title": "NAOMI Installer",
            "titles": { "zh-CN": "NAOMI 安装器" },
            "subtitle": "Sega NAOMI Arcade",
            "accent": "#4a628a",
            "entries": [
                {
                    "repo": "gizlet.io/idy/naomi-alien-front",
                    "id": "io.gizlet.naomi.alien-front",
                    "name": "Alien Front",
                    "names": { "zh-CN": "异形前线" },
                    "asset": "rom",
                    "kind": "file",
                    "detect": []
                },
                {
                    "repo": "gizlet.io/idy/naomi-alien-front",
                    "id": "io.gizlet.naomi.alien-front",
                    "name": "Alien Front",
                    "names": { "zh-CN": "异形前线" },
                    "asset": "bios",
                    "kind": "file",
                    "detect": []
                },
                {
                    "repo": "gizlet.io/idy/naomi-cosmic-smash",
                    "id": "io.gizlet.naomi.cosmic-smash",
                    "name": "Cosmic Smash",
                    "names": { "zh-CN": "宇宙壁球" },
                    "asset": "rom",
                    "kind": "file",
                    "detect": []
                }
            ]
        }"##;
        let catalog = Catalog::from_json_str(json).unwrap();
        assert_eq!(catalog.slug, "naomi");
        assert_eq!(catalog.accent, Color { r: 0x4a, g: 0x62, b: 0x8a, a: 255 });
        assert_eq!(catalog.games.len(), 2);
        assert_eq!(catalog.games[0].id, "io.gizlet.naomi.alien-front");
        assert_eq!(catalog.games[0].slots.len(), 2);
        assert_eq!(catalog.games[0].slots[0].asset, "rom");
        assert_eq!(catalog.games[0].slots[1].asset, "bios");
        assert_eq!(catalog.games[0].display_name(Lang::Zh), "异形前线");
        assert_eq!(catalog.games[0].secondary_name(Lang::Zh), Some("Alien Front"));
        assert_eq!(catalog.games[1].slots.len(), 1);
    }

    #[test]
    fn rejects_unsupported_schema() {
        let err = Catalog::from_json_str(r#"{"schema": 2, "entries": []}"#).unwrap_err();
        assert!(err.contains("unsupported rules schema 2"), "{err}");
    }

    #[test]
    fn loads_bundled_rules_fixture() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("rules/asset-rules.json");
        if path.is_file() {
            let catalog = Catalog::load_from_path(&path).unwrap();
            assert!(!catalog.title.is_empty());
            assert!(!catalog.games.is_empty());
        }
    }
}
