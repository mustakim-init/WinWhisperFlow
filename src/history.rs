use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const MAX_HISTORY: usize = 100;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HistoryEntry {
    pub action: String,
    pub text: String,
    pub timestamp: String,
    pub ts: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub language: String,
    #[serde(skip)]
    pub confidence: f64,
}

pub fn action_label(action: &str) -> String {
    match action {
        "typed" => "Typed".into(),
        "copied" => "Copied".into(),
        "both" => "Typed + copied".into(),
        "[Typed]" => "Typed".into(),
        "[Copied]" => "Copied".into(),
        "[Typed+Copied]" => "Typed + copied".into(),
        other => other.trim().to_string(),
    }
}

pub fn load_from(path: &Path) -> Vec<HistoryEntry> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut entries: Vec<HistoryEntry> = serde_json::from_str(&text).unwrap_or_default();
    entries.truncate(MAX_HISTORY);
    entries
}

pub fn load() -> Vec<HistoryEntry> {
    load_from(&crate::paths::history_path())
}

pub fn save_to(path: &Path, entries: &[HistoryEntry]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(entries).unwrap_or_else(|_| "[]".into());
    let tmp = path.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4().simple()));
    if let Err(e) = fs::write(&tmp, json) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

pub fn save(entries: &[HistoryEntry]) {
    let _ = save_to(&crate::paths::history_path(), entries);
}

pub fn add(entries: &mut Vec<HistoryEntry>, mut entry: HistoryEntry) {
    entry.action = action_label(&entry.action);
    entries.insert(0, entry);
    entries.truncate(MAX_HISTORY);
}

pub fn remove(entries: &mut Vec<HistoryEntry>, ts: &str, text: &str) -> bool {
    let before = entries.len();
    if let Some(pos) = entries.iter().position(|e| e.ts == ts && e.text == text) {
        entries.remove(pos);
        return entries.len() < before;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> HistoryEntry {
        HistoryEntry {
            action: "typed".into(),
            text: text.into(),
            timestamp: "2026-01-01 10:00".into(),
            ts: format!("ts-{text}"),
            source: "mic".into(),
            language: "en".into(),
            confidence: 0.9,
        }
    }

    #[test]
    fn add_prepends_caps_and_labels() {
        let mut list = Vec::new();
        for i in 0..(MAX_HISTORY + 5) {
            add(&mut list, entry(&format!("t{i}")));
        }
        assert_eq!(list.len(), MAX_HISTORY);
        assert_eq!(list[0].text, format!("t{}", MAX_HISTORY + 4));
        assert_eq!(list[0].action, "Typed");
    }

    #[test]
    fn remove_matches_ts_and_text() {
        let mut list = vec![entry("a"), entry("b")];
        assert!(!remove(&mut list, "ts-a", "wrong"));
        assert!(remove(&mut list, "ts-a", "a"));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].text, "b");
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("wwf-hist-{}", uuid::Uuid::new_v4()));
        let path = dir.join("history.json");
        let list = vec![entry("hello")];
        save_to(&path, &list).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].text, "hello");
        assert_eq!(loaded[0].language, "en");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_actions_map_and_unknown_actions_survive() {
        assert_eq!(action_label("[Typed+Copied]"), "Typed + copied");
        assert_eq!(action_label("[Copied]"), "Copied");
        assert_eq!(action_label("Pasted"), "Pasted");
    }

    #[test]
    fn load_truncates_to_max_history() {
        let dir = std::env::temp_dir().join(format!("wwf-hist-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.json");
        let list: Vec<HistoryEntry> = (0..MAX_HISTORY + 20)
            .map(|i| entry(&format!("t{i}")))
            .collect();
        fs::write(&path, serde_json::to_string(&list).unwrap()).unwrap();
        assert_eq!(load_from(&path).len(), MAX_HISTORY);
        let _ = fs::remove_dir_all(&dir);
    }
}
