use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const MAX_HISTORY: usize = 5000;
pub const DEFAULT_HISTORY_LIMIT: usize = 200;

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
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub audio_path: Option<String>,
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

fn within_retention(entry: &HistoryEntry, cutoff: Option<DateTime<Utc>>) -> bool {
    let Some(cutoff) = cutoff else {
        return true;
    };
    match DateTime::parse_from_rfc3339(&entry.ts) {
        Ok(t) => t.with_timezone(&Utc) >= cutoff,
        Err(_) => true,
    }
}

/// Drop expired non-favourite entries and cap non-favourites to `limit`
/// (favourites are always kept, up to `MAX_HISTORY` total).
pub fn prune(
    entries: &mut Vec<HistoryEntry>,
    limit: usize,
    retention_days: u64,
    now: DateTime<Utc>,
) {
    let cutoff = if retention_days == 0 {
        None
    } else {
        Some(now - Duration::days(retention_days.min(3650) as i64))
    };
    entries.retain(|e| e.favorite || within_retention(e, cutoff));
    let limit = limit.clamp(1, MAX_HISTORY);
    let mut kept_non_fav = 0usize;
    entries.retain(|e| {
        if e.favorite {
            true
        } else {
            kept_non_fav += 1;
            kept_non_fav <= limit
        }
    });
    entries.truncate(MAX_HISTORY);
}

pub fn load_from(path: &Path) -> Vec<HistoryEntry> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut entries: Vec<HistoryEntry> = serde_json::from_str(&text).unwrap_or_default();
    entries.truncate(MAX_HISTORY);
    entries
}

pub fn load_with(path: &Path, limit: usize, retention_days: u64) -> Vec<HistoryEntry> {
    let mut entries = load_from(path);
    let before = entries.len();
    prune(&mut entries, limit, retention_days, Utc::now());
    if entries.len() != before {
        let _ = save_to(path, &entries);
    }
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

pub fn add(entries: &mut Vec<HistoryEntry>, mut entry: HistoryEntry, limit: usize) {
    entry.action = action_label(&entry.action);
    entries.insert(0, entry);
    prune(entries, limit, 0, Utc::now());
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
            favorite: false,
            audio_path: None,
        }
    }

    fn dated(text: &str, ts: &str) -> HistoryEntry {
        HistoryEntry {
            ts: ts.into(),
            ..entry(text)
        }
    }

    #[test]
    fn add_prepends_caps_and_labels() {
        let mut list = Vec::new();
        for i in 0..25 {
            add(&mut list, entry(&format!("t{i}")), 20);
        }
        assert_eq!(list.len(), 20);
        assert_eq!(list[0].text, "t24");
        assert_eq!(list[0].action, "Typed");
    }

    #[test]
    fn favorites_are_kept_above_limit() {
        let mut list = Vec::new();
        let mut fav = entry("keep me");
        fav.favorite = true;
        add(&mut list, fav, 5);
        for i in 0..10 {
            add(&mut list, entry(&format!("t{i}")), 5);
        }
        assert_eq!(list.len(), 6, "1 favourite + 5 recent");
        assert!(list.iter().any(|e| e.text == "keep me"));
    }

    #[test]
    fn retention_prunes_old_non_favorites() {
        let now = DateTime::parse_from_rfc3339("2026-12-30T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut list = vec![
            dated("fresh", "2026-12-29T12:00:00Z"),
            dated("old", "2026-12-01T12:00:00Z"),
            {
                let mut e = dated("old fav", "2026-12-01T12:00:00Z");
                e.favorite = true;
                e
            },
            dated("bad ts", "not-a-date"),
        ];
        prune(&mut list, 100, 7, now);
        let texts: Vec<&str> = list.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, vec!["fresh", "old fav", "bad ts"]);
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
        let mut e = entry("hello");
        e.favorite = true;
        e.audio_path = Some("recordings/a.wav".into());
        let list = vec![e];
        save_to(&path, &list).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].text, "hello");
        assert_eq!(loaded[0].language, "en");
        assert!(loaded[0].favorite);
        assert_eq!(loaded[0].audio_path.as_deref(), Some("recordings/a.wav"));
        let _ = fs::remove_dir_all(&dir);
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

    #[test]
    fn legacy_actions_map_and_unknown_actions_survive() {
        assert_eq!(action_label("[Typed+Copied]"), "Typed + copied");
        assert_eq!(action_label("[Copied]"), "Copied");
        assert_eq!(action_label("Pasted"), "Pasted");
    }
}
