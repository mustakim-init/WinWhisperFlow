//! Deterministic, model-free cleanup applied to dictated text before it is
//! pasted or saved: filler-word removal, spoken punctuation/line breaks,
//! conservative English casing fixes and user word replacements.

use crate::settings::{Replacement, Settings};

const FILLERS: &[&str] = &[
    "um", "umm", "ummm", "uh", "uhh", "uhhh", "erm", "er", "ah", "ahh",
];

struct Seg {
    text: String,
    word: bool,
    start: usize,
    end: usize,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '\'' || c == '-'
}

fn segments(s: &str) -> Vec<Seg> {
    let mut out: Vec<Seg> = Vec::new();
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let is_w = is_word_char(c);
        let start = i;
        let mut end = i + c.len_utf8();
        while let Some(&(j, d)) = chars.peek() {
            if is_word_char(d) == is_w {
                end = j + d.len_utf8();
                chars.next();
            } else {
                break;
            }
        }
        let text = &s[start..end];
        let word = is_w && text.chars().any(|ch| ch.is_alphanumeric());
        out.push(Seg {
            text: text.to_string(),
            word,
            start,
            end,
        });
    }
    out
}

fn is_whitespace_only(s: &str) -> bool {
    !s.is_empty() && s.chars().all(char::is_whitespace)
}

/// Collapse runs of spaces/tabs, remove spaces before punctuation and trim.
fn tidy_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pending_space = false;
    for c in s.chars() {
        if c == ' ' || c == '\t' {
            pending_space = true;
            continue;
        }
        if c == '\n' {
            while out.ends_with(' ') || out.ends_with('\t') {
                out.pop();
            }
            out.push('\n');
            pending_space = false;
            continue;
        }
        let no_space_before = matches!(c, ',' | '.' | '?' | '!' | ';' | ':' | ')' | ']' | '}' | '…');
        if pending_space && !out.is_empty() && !out.ends_with('\n') && !out.ends_with(' ') && !no_space_before {
            out.push(' ');
        }
        pending_space = false;
        out.push(c);
    }
    let trimmed = out.trim().to_string();
    if !trimmed.chars().any(|c| c.is_alphanumeric()) {
        return String::new();
    }
    trimmed
}

fn filler_case_ok(word: &str) -> bool {
    if word.chars().all(|c| !c.is_uppercase()) {
        return true;
    }
    let mut chars = word.chars();
    match chars.next() {
        Some(first) if first.is_uppercase() => chars.all(|c| !c.is_uppercase()),
        _ => false,
    }
}

fn uppercase_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn ends_sentence(s: &str) -> bool {
    match s.trim_end().chars().last() {
        Some('.' | '?' | '!' | '\n') => true,
        None => true,
        _ => false,
    }
}

/// Remove English hesitation sounds ("um", "uh", ...) and the comma/ellipsis
/// that comes with them. Whole words only, and only lowercase or Capitalised
/// forms so "ER", "Uhura" and "uh-huh" are left alone.
pub fn remove_fillers(text: &str) -> String {
    let mut parts = segments(text);
    let mut removed = vec![false; parts.len()];
    let mut transfer_cap_to: Option<usize> = None;
    for i in 0..parts.len() {
        if !parts[i].word {
            continue;
        }
        let lower = parts[i].text.to_lowercase();
        if !FILLERS.contains(&lower.as_str()) || !filler_case_ok(&parts[i].text) {
            continue;
        }
        let starts_sentence = i == 0 || {
            let prev = parts[..i]
                .iter()
                .rev()
                .find(|p| !p.text.trim().is_empty())
                .map(|p| p.text.as_str())
                .unwrap_or("");
            ends_sentence(prev)
        };
        if starts_sentence && parts[i].text.chars().next().is_some_and(|c| c.is_uppercase()) {
            transfer_cap_to = Some(i);
        }
        removed[i] = true;
        // Drop a comma or ellipsis attached right after the filler.
        if i + 1 < parts.len() && !parts[i + 1].word {
            let next = parts[i + 1].text.trim_start();
            let rest = next
                .strip_prefix("...")
                .or_else(|| next.strip_prefix('…'))
                .or_else(|| next.strip_prefix(','))
                .or_else(|| next.strip_prefix('.'))
                .unwrap_or(next);
            if rest.len() != next.len() {
                parts[i + 1].text = rest.to_string();
            }
        }
    }
    if let Some(idx) = transfer_cap_to {
        if let Some(next) = parts[idx + 1..]
            .iter_mut()
            .find(|p| p.word && !p.text.is_empty())
        {
            next.text = uppercase_first(&next.text);
        }
    }
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if removed[i] {
            continue;
        }
        out.push_str(&p.text);
    }
    tidy_spaces(&out)
}

fn strip_trailing_chars(s: &mut String, chars: &[char]) {
    while let Some(c) = s.chars().last() {
        if chars.contains(&c) {
            s.pop();
        } else {
            break;
        }
    }
}

fn strip_leading_chars(s: &mut String, chars: &[char]) {
    let trimmed = s.trim_start_matches(|c| chars.contains(&c)).to_string();
    *s = trimmed;
}

/// Turn whole spoken commands ("new paragraph", "comma", "question mark",
/// "open quote", ...) into punctuation and line breaks.
pub fn apply_spoken_formatting(text: &str) -> String {
    let mut parts = segments(text);
    let commands: &[(&[&str], &str)] = &[
        (&["new", "paragraph"], "\n\n"),
        (&["new", "line"], "\n"),
        (&["line", "break"], "\n"),
        (&["question", "mark"], "?"),
        (&["exclamation", "mark"], "!"),
        (&["exclamation", "point"], "!"),
        (&["full", "stop"], "."),
        (&["open", "quote"], "\u{1}"),
        (&["open", "quotes"], "\u{1}"),
        (&["close", "quote"], "\u{2}"),
        (&["close", "quotes"], "\u{2}"),
        (&["semi", "colon"], ";"),
        (&["newline"], "\n"),
        (&["comma"], ","),
        (&["period"], "."),
        (&["semicolon"], ";"),
        (&["colon"], ":"),
        (&["ellipsis"], "..."),
    ];
    let mut i = 0;
    while i < parts.len() {
        if !parts[i].word {
            i += 1;
            continue;
        }
        let mut matched: Option<(usize, usize, &str)> = None; // (parts consumed, words, replacement)
        for (words, replacement) in commands {
            let mut part_idx = i;
            let mut ok = true;
            for (w_idx, word) in words.iter().enumerate() {
                if part_idx >= parts.len()
                    || !parts[part_idx].word
                    || parts[part_idx].text.to_lowercase() != *word
                {
                    ok = false;
                    break;
                }
                if w_idx + 1 < words.len() {
                    let sep = part_idx + 1;
                    if sep >= parts.len()
                        || parts[sep].word
                        || !is_whitespace_only(&parts[sep].text)
                        || sep + 1 >= parts.len()
                    {
                        ok = false;
                        break;
                    }
                    part_idx += 2;
                }
            }
            if ok {
                matched = Some((part_idx - i + 1, words.len(), replacement));
                break;
            }
        }
        let Some((consumed, _, replacement)) = matched else {
            i += 1;
            continue;
        };
        let last = i + consumed - 1;
        let prev = i.checked_sub(1);
        let next = if last + 1 < parts.len() { Some(last + 1) } else { None };
        match replacement {
            "\u{1}" => {
                // open quote: keep one space before, none after
                if let Some(p) = prev {
                    let t = parts[p].text.trim_end_matches(',').to_string();
                    parts[p].text = t;
                }
                if let Some(n) = next {
                    parts[n].text = parts[n].text.trim_start().to_string();
                }
                parts[i].text = "\"".into();
            }
            "\u{2}" => {
                // close quote: no space before, keep what follows
                if let Some(p) = prev {
                    strip_trailing_chars(&mut parts[p].text, &[' ', '\t', ',', '.', ';', ':']);
                }
                parts[i].text = "\"".into();
            }
            "\n" | "\n\n" => {
                if let Some(p) = prev {
                    strip_trailing_chars(&mut parts[p].text, &[' ', '\t', ',', '.', ';', ':']);
                }
                if let Some(n) = next {
                    strip_leading_chars(&mut parts[n].text, &[' ', '\t', ',', '.', ';', ':']);
                }
                parts[i].text = replacement.to_string();
            }
            _ => {
                if let Some(p) = prev {
                    strip_trailing_chars(&mut parts[p].text, &[' ', '\t', ',', '.', ';', ':']);
                }
                if let Some(n) = next {
                    parts[n].text = parts[n].text.trim_start().to_string();
                }
                let mut rep = replacement.to_string();
                // Add a space after sentence/clause punctuation when a real
                // word follows (skipping over whitespace segments).
                let next_is_word = ((last + 1)..parts.len()).any(|n| {
                    if parts[n].text.trim().is_empty() {
                        false
                    } else {
                        parts[n].word
                    }
                });
                if next_is_word && !matches!(replacement, "\"" | "'") {
                    rep.push(' ');
                }
                parts[i].text = rep;
            }
        }
        for p in parts.iter_mut().take(last + 1).skip(i + 1) {
            p.text.clear();
        }
        i = last + 1;
    }
    let joined: String = parts.iter().map(|p| p.text.as_str()).collect();
    tidy_spaces(&joined)
}

/// Conservative English casing repairs: standalone "i" and its contractions,
/// and lowercase sentence starts.
pub fn fix_english_casing(text: &str) -> String {
    let segs = segments(text);
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut at_sentence_start = true;
    for seg in &segs {
        let seg_end = cursor + seg.text.len();
        if !seg.word {
            out.push_str(&seg.text);
            let has_ws = seg.text.chars().any(char::is_whitespace);
            if seg.text.contains('\n')
                || (has_ws && seg.text.chars().any(|c| matches!(c, '.' | '?' | '!' | '…')))
            {
                at_sentence_start = true;
            }
            cursor = seg_end;
            continue;
        }
        let mut word = seg.text.clone();
        let lower = word.to_lowercase();
        let prev_char = text[..cursor].chars().last();
        let next_char = text[seg_end..].chars().next();
        let in_code = prev_char.is_some_and(|c| matches!(c, '/' | '\\' | '_' | '@' | '=' | ':' | '#'))
            || next_char.is_some_and(|c| matches!(c, '/' | '\\' | '_' | '@' | '=' | ':' | '#'));
        if !in_code {
            let is_pronoun = matches!(lower.as_str(), "i" | "i'm" | "i'll" | "i've" | "i'd");
            if is_pronoun && word.starts_with('i') {
                word = uppercase_first(&word);
            } else if at_sentence_start && word.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            {
                word = uppercase_first(&word);
            }
        }
        out.push_str(&word);
        cursor = seg_end;
        at_sentence_start = false;
    }
    out
}

fn apply_one_replacement(text: &str, heard: &str, write: &str) -> String {
    let words: Vec<String> = heard
        .split_whitespace()
        .map(|w| w.to_lowercase())
        .collect();
    if words.is_empty() {
        return text.to_string();
    }
    let segs = segments(text);
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < segs.len() {
        if !segs[i].word || segs[i].text.to_lowercase() != words[0] {
            i += 1;
            continue;
        }
        let mut ok = true;
        let mut last = i;
        for (w_idx, word) in words.iter().enumerate().skip(1) {
            let sep = last + 1;
            let word_idx = last + 2;
            if sep >= segs.len()
                || word_idx >= segs.len()
                || segs[sep].word
                || !is_whitespace_only(&segs[sep].text)
                || !segs[word_idx].word
                || segs[word_idx].text.to_lowercase() != *word
            {
                ok = false;
                break;
            }
            let _ = w_idx;
            last = word_idx;
        }
        if !ok {
            i += 1;
            continue;
        }
        let start: usize = segs[i].start;
        let end: usize = segs[last].end;
        out.push_str(&text[cursor..start]);
        out.push_str(write);
        cursor = end;
        i = last + 1;
    }
    out.push_str(&text[cursor..]);
    out
}

/// Apply user replacements in order. `heard` matches whole words/phrases
/// ignoring case; `write` is inserted exactly (empty deletes the phrase).
pub fn apply_replacements(text: &str, replacements: &[Replacement]) -> String {
    let mut out = text.to_string();
    for r in replacements {
        if r.heard.trim().is_empty() {
            continue;
        }
        out = apply_one_replacement(&out, &r.heard, &r.write);
    }
    out
}

/// Full cleanup pipeline for one dictation transcript.
pub fn process(text: &str, language: &str, settings: &Settings) -> String {
    let mut out = text.trim().to_string();
    if out.is_empty() {
        return out;
    }
    if settings.cleanup_enabled {
        let lang = language.trim().to_ascii_lowercase();
        let english = lang.is_empty() || lang.starts_with("en");
        if settings.remove_filler_words && english {
            out = remove_fillers(&out);
        }
        if settings.spoken_formatting && english && !out.is_empty() {
            out = apply_spoken_formatting(&out);
        }
        if settings.fix_casing && english && !out.is_empty() {
            out = fix_english_casing(&out);
        }
        if !settings.replacements.is_empty() && !out.is_empty() {
            out = apply_replacements(&out, &settings.replacements);
        }
    }
    out = out.trim().to_string();
    if !out.is_empty() && settings.append_trailing_space && !out.ends_with(char::is_whitespace) {
        out.push(' ');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings::default()
    }

    #[test]
    fn removes_fillers_and_attached_commas() {
        assert_eq!(remove_fillers("Um, hello there"), "Hello there");
        assert_eq!(remove_fillers("hello, um, world"), "hello, world");
        assert_eq!(remove_fillers("so uh I think um it works"), "so I think it works");
        assert_eq!(remove_fillers("well... um, yes"), "well... yes");
        assert_eq!(remove_fillers("um."), "");
    }

    #[test]
    fn filler_removal_keeps_real_words() {
        assert_eq!(remove_fillers("the umbrella is ahead"), "the umbrella is ahead");
        assert_eq!(remove_fillers("ER doctors and Uhura"), "ER doctors and Uhura");
        assert_eq!(remove_fillers("uh-huh that is right"), "uh-huh that is right");
        assert_eq!(remove_fillers("a hmm test"), "a hmm test");
        assert_eq!(remove_fillers("A hmm test"), "A hmm test");
    }

    #[test]
    fn spoken_punctuation_and_line_breaks() {
        assert_eq!(
            apply_spoken_formatting("hello comma world period"),
            "hello, world."
        );
        assert_eq!(
            apply_spoken_formatting("are you ready question mark yes exclamation mark"),
            "are you ready? yes!"
        );
        assert_eq!(
            apply_spoken_formatting("first line new line second line new paragraph third"),
            "first line\nsecond line\n\nthird"
        );
        assert_eq!(
            apply_spoken_formatting("he said open quote hello world close quote period"),
            "he said \"hello world\"."
        );
        assert_eq!(
            apply_spoken_formatting("first semicolon second colon done"),
            "first; second: done"
        );
        assert_eq!(apply_spoken_formatting("a comma b"), "a, b");
    }

    #[test]
    fn casing_fixes_pronoun_and_sentence_start() {
        assert_eq!(fix_english_casing("hello world. i think i'm ready"), "Hello world. I think I'm ready");
        assert_eq!(fix_english_casing("visit example.com/i/Path"), "Visit example.com/i/Path");
        assert_eq!(fix_english_casing("already Good"), "Already Good");
        assert_eq!(fix_english_casing("version 3.5 is out. next step"), "Version 3.5 is out. Next step");
        assert_eq!(fix_english_casing("open docs.rs now"), "Open docs.rs now");
    }

    #[test]
    fn replacements_match_whole_phrases_ignoring_case() {
        let reps = vec![
            Replacement { heard: "jet hub".into(), write: "GitHub".into() },
            Replacement { heard: "open code".into(), write: "OpenCode".into() },
            Replacement { heard: "um".into(), write: "".into() },
        ];
        assert_eq!(apply_replacements("Jet Hub is on open code", &reps), "GitHub is on OpenCode");
        assert_eq!(apply_replacements("jet hubby", &reps), "jet hubby");
        assert_eq!(apply_replacements("Jet, Hub", &reps), "Jet, Hub");
        assert_eq!(apply_replacements("um ok", &reps), " ok");
    }

    #[test]
    fn pipeline_respects_settings() {
        let mut s = settings();
        s.replacements = vec![Replacement { heard: "whisper flow".into(), write: "WinWhisperFlow".into() }];
        s.spoken_formatting = true;
        assert_eq!(
            process("um, whisper flow is ready period", "en", &s),
            "WinWhisperFlow is ready."
        );
        // Non-English dictations skip English-only filler/casing rules.
        assert_eq!(process("um, das ist gut", "de", &s), "um, das ist gut");
        s.cleanup_enabled = false;
        assert_eq!(process("um, whisper flow", "en", &s), "um, whisper flow");
        s.cleanup_enabled = true;
        s.append_trailing_space = true;
        assert_eq!(process("hello", "en", &s), "Hello ");
        s.append_trailing_space = false;
        s.spoken_formatting = false;
        assert_eq!(process("   ", "en", &s), "");
    }
}
