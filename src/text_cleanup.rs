//! Cleanup applied to dictated text before it is pasted or saved. Filler and
//! stutter removal are deterministic. Grammar fixing, spoken punctuation
//! commands and list formatting use the local AI text model when it is
//! installed (`crate::smart`), with simple rule-based fallbacks below.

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
        (&["bullet", "point"], "\n• "),
        (&["new", "bullet"], "\n• "),
        (&["next", "bullet"], "\n• "),
        (&["bullet"], "\n• "),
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
        // The speech model often puts its own punctuation around a spoken
        // command word ("Period.", "world. Period"). Find the last real part
        // before the command and a punctuation-only part right after it.
        let prev_non_ws = parts[..i].iter().rposition(|p| !p.text.trim().is_empty());
        let after = last + 1;
        let trailing_punct = after < parts.len()
            && !parts[after].word
            && !parts[after].text.trim().is_empty()
            && parts[after]
                .text
                .trim()
                .chars()
                .all(|c| matches!(c, '.' | ',' | ';' | ':' | '?' | '!' | '…'));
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
            r if r.starts_with('\n') => {
                if let Some(p) = prev {
                    strip_trailing_chars(&mut parts[p].text, &[' ', '\t', ',', '.', ';', ':']);
                }
                if let Some(p) = prev_non_ws {
                    strip_trailing_chars(&mut parts[p].text, &[',', '.', ';', ':', '?', '!', '…']);
                }
                if trailing_punct {
                    parts[after].text.clear();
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
                let strip_set: &[char] = match replacement {
                    "," | ";" | ":" => &[',', ';', ':'],
                    _ => &[',', '.', ';', ':', '?', '!', '…'],
                };
                if let Some(p) = prev_non_ws {
                    strip_trailing_chars(&mut parts[p].text, strip_set);
                }
                if trailing_punct {
                    parts[after].text.clear();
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

fn split_token(tok: &str) -> (&str, &str, &str) {
    let start = tok
        .char_indices()
        .find(|(_, c)| c.is_alphanumeric())
        .map(|(i, _)| i)
        .unwrap_or(tok.len());
    let end = tok
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_alphanumeric())
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(start);
    (&tok[..start], &tok[start..end], &tok[end..])
}

fn token_key(tok: &str) -> String {
    split_token(tok).1.to_lowercase()
}

fn strip_clause_tail(tok: &mut String) {
    while let Some(c) = tok.chars().last() {
        if matches!(c, ',' | ';' | ':') {
            tok.pop();
        } else {
            break;
        }
    }
}

fn token_ends_sentence(tok: &str) -> bool {
    let t = tok.trim_end_matches(|c: char| matches!(c, '"' | '\'' | ')' | ']' | '}' | '”' | '’'));
    t.ends_with('.') || t.ends_with('?') || t.ends_with('!') || t.ends_with('…')
}

/// Words that are almost never said twice on purpose by a speaker who means
/// it, so an immediate double ("the the cat") is a speech or model stutter.
const DOUBLE_STUTTER_WORDS: &[&str] = &[
    "the", "a", "an", "i", "and", "to", "of", "in", "it", "is", "are", "was", "were",
    "we", "you", "he", "she", "they", "but", "for", "on", "with", "at", "this", "my",
    "your", "our", "me", "him", "her", "them", "as", "by", "or", "if", "from", "can",
    "will", "would", "should", "could", "have", "has", "not", "so",
];

/// Remove stutters and repeated words: fragments like "th- th- think" or
/// "th th think", runs of three or more identical words, doubled common
/// function words ("the the"), and a repeated 2-4 word phrase said twice
/// ("I think I think"). Deliberate repeats like "very very good" or "no no"
/// are kept.
pub fn collapse_stutters(text: &str) -> String {
    text.split('\n')
        .map(collapse_stutters_line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn collapse_stutters_line(line: &str) -> String {
    let raw: Vec<&str> = line.split_whitespace().collect();
    if raw.len() < 2 {
        return line.to_string();
    }

    // Pass 1: drop fragments that are repeated right before the full word.
    let mut tokens: Vec<String> = Vec::with_capacity(raw.len());
    let mut i = 0usize;
    while i < raw.len() {
        let (_, core, suffix) = split_token(raw[i]);
        let is_dash_fragment = !core.is_empty() && suffix.starts_with('-');
        if is_dash_fragment {
            let mut j = i + 1;
            let mut all_fragments = true;
            while j < raw.len() {
                let (_, c2, s2) = split_token(raw[j]);
                if !c2.is_empty() && s2.starts_with('-') {
                    j += 1;
                } else {
                    all_fragments = c2.is_empty();
                    break;
                }
            }
            if !all_fragments || j < raw.len() {
                let (_, full_core, _) = split_token(raw[j]);
                let frag = core.to_lowercase();
                let full = full_core.to_lowercase();
                if !full.is_empty() && full.starts_with(&frag) {
                    i = j;
                    continue;
                }
            }
        }
        // "th th think" / "s s sorry": two short repeated pieces before a
        // longer word that starts with them.
        if !core.is_empty() && core.len() <= 3 && i + 2 < raw.len() {
            let (_, c2, _) = split_token(raw[i + 1]);
            let (_, c3, _) = split_token(raw[i + 2]);
            let k1 = core.to_lowercase();
            let k2 = c2.to_lowercase();
            let k3 = c3.to_lowercase();
            if k1 == k2 && k3.len() > k1.len() && k3.starts_with(&k1) {
                i += 2;
                continue;
            }
        }
        tokens.push(raw[i].to_string());
        i += 1;
    }

    // Pass 2: collapse repeated words and repeated short phrases, but never
    // across a sentence break ("No. No. No." and "I think. I think." stay).
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let i_len = tokens.len();
    let mut i = 0usize;
    while i < i_len {
        let key = token_key(&tokens[i]);
        if key.is_empty() {
            out.push(tokens[i].clone());
            i += 1;
            continue;
        }
        let mut count = 1usize;
        while i + count < i_len
            && token_key(&tokens[i + count]) == key
            && !token_ends_sentence(&tokens[i + count - 1])
        {
            count += 1;
        }
        let drop_double = count == 2 && DOUBLE_STUTTER_WORDS.contains(&key.as_str());
        if count >= 3 || drop_double {
            let mut kept = tokens[i].clone();
            let last_tok = &tokens[i + count - 1];
            strip_clause_tail(&mut kept);
            if token_ends_sentence(last_tok) && !token_ends_sentence(&kept) {
                kept.push_str(split_token(last_tok).2);
            }
            out.push(kept);
            i += count;
            continue;
        }
        let mut collapsed_phrase = false;
        for n in (2..=4).rev() {
            if i + 2 * n > i_len {
                continue;
            }
            // Do not merge two separate sentences that happen to repeat.
            if (0..n).any(|k| token_ends_sentence(&tokens[i + k])) {
                continue;
            }
            let mut same = true;
            for k in 0..n {
                let a = token_key(&tokens[i + k]);
                let b = token_key(&tokens[i + n + k]);
                if a.is_empty() || a != b {
                    same = false;
                    break;
                }
            }
            if !same {
                continue;
            }
            // Keep the first phrase; take sentence punctuation from the repeat
            // and drop a dangling comma left by the first copy.
            for k in 0..n {
                out.push(tokens[i + k].clone());
            }
            let last_kept = out.len() - 1;
            let last_dup = &tokens[i + 2 * n - 1];
            let dup_suffix = split_token(last_dup).2.trim().to_string();
            strip_clause_tail(&mut out[last_kept]);
            if token_ends_sentence(last_dup) && !token_ends_sentence(&out[last_kept]) {
                let suffix = if dup_suffix.is_empty() {
                    last_dup.trim_start_matches(|c: char| c.is_alphanumeric() || c == '\'')
                        .to_string()
                } else {
                    dup_suffix
                };
                out[last_kept].push_str(&suffix);
            }
            i += 2 * n;
            collapsed_phrase = true;
            break;
        }
        if collapsed_phrase {
            continue;
        }
        out.push(tokens[i].clone());
        i += 1;
    }
    out.join(" ")
}

fn split_sentences(line: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < line.len() {
        let Some(c) = line[i..].chars().next() else {
            break;
        };
        let clen = c.len_utf8();
        if !matches!(c, '.' | '?' | '!' | '…') {
            i += clen;
            continue;
        }
        // Do not split inside numbers like 3.5.
        if c == '.' {
            let prev_digit = i > 0 && line.as_bytes()[i - 1].is_ascii_digit();
            let next_digit = i + clen < line.len() && line.as_bytes()[i + clen].is_ascii_digit();
            if prev_digit && next_digit {
                i += clen;
                continue;
            }
        }
        // Consume trailing closing quotes/brackets and repeated punctuation.
        let mut end = i + clen;
        while end < line.len() {
            let Some(nc) = line[end..].chars().next() else {
                break;
            };
            if matches!(nc, '.' | '?' | '!' | '…' | '"' | '\'' | ')' | ']' | '}' | '”' | '’') {
                end += nc.len_utf8();
            } else {
                break;
            }
        }
        let has_content = line[start..end].chars().any(|c| c.is_alphanumeric());
        let split = has_content
            && (end >= line.len()
                || line[end..].chars().next().is_some_and(|c| c.is_whitespace()));
        if split {
            let piece = line[start..end].trim();
            if !piece.is_empty() {
                out.push(piece.to_string());
            }
            start = end;
            while start < line.len() {
                let Some(wc) = line[start..].chars().next() else {
                    break;
                };
                if wc.is_whitespace() {
                    start += wc.len_utf8();
                } else {
                    break;
                }
            }
            i = start;
        } else {
            i += clen;
        }
    }
    let tail = line[start..].trim();
    if !tail.is_empty() {
        out.push(tail.to_string());
    }
    out
}

fn strip_list_marker(line: &str) -> &str {
    let t = line.trim();
    if let Some(rest) = t.strip_prefix("• ").or_else(|| t.strip_prefix("- ")).or_else(|| t.strip_prefix("* ")) {
        return rest.trim();
    }
    let bytes = t.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i < bytes.len() && matches!(bytes[i], b'.' | b')') {
        let rest = &t[i + 1..];
        if rest.starts_with(' ') {
            return rest.trim();
        }
    }
    t
}

/// Turn a transcript into a list: one sentence per line, either with bullet
/// dots (`"bullets"`) or sequential numbers (`"numbered"`). Anything else
/// returns the text unchanged. Fallback used only when the local AI model is
/// not available.
pub fn format_output(text: &str, mode: &str) -> String {
    let numbered = match mode {
        "bullets" => false,
        "numbered" => true,
        _ => return text.to_string(),
    };
    let mut items: Vec<String> = Vec::new();
    for line in text.lines() {
        let body = strip_list_marker(line);
        if body.is_empty() {
            continue;
        }
        for sentence in split_sentences(body) {
            items.push(sentence);
        }
    }
    if items.is_empty() {
        return String::new();
    }
    if numbered {
        items
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}. {s}", i + 1))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        items
            .iter()
            .map(|s| format!("• {s}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

const CONTRACTIONS: &[(&str, &str)] = &[
    ("dont", "don't"),
    ("doesnt", "doesn't"),
    ("didnt", "didn't"),
    ("cant", "can't"),
    ("wont", "won't"),
    ("isnt", "isn't"),
    ("arent", "aren't"),
    ("wasnt", "wasn't"),
    ("werent", "weren't"),
    ("havent", "haven't"),
    ("hasnt", "hasn't"),
    ("hadnt", "hadn't"),
    ("couldnt", "couldn't"),
    ("wouldnt", "wouldn't"),
    ("shouldnt", "shouldn't"),
    ("mustnt", "mustn't"),
    ("neednt", "needn't"),
    ("shant", "shan't"),
    ("im", "I'm"),
    ("ive", "I've"),
    ("youre", "you're"),
    ("theyre", "they're"),
    ("weve", "we've"),
    ("youll", "you'll"),
    ("theyll", "they'll"),
    ("itll", "it'll"),
    ("thats", "that's"),
    ("whats", "what's"),
    ("whos", "who's"),
    ("wheres", "where's"),
    ("heres", "here's"),
    ("theres", "there's"),
];

fn match_leading_case(src: &str, replacement: &str) -> String {
    if src.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut ch = replacement.chars();
        match ch.next() {
            Some(first) => first.to_uppercase().collect::<String>() + ch.as_str(),
            None => String::new(),
        }
    } else {
        replacement.to_string()
    }
}

/// Does the next word need "an" instead of "a"? Based on the first sound,
/// not only the first letter ("a user" but "an hour", "an apple").
fn needs_an(next_word_lower: &str) -> bool {
    let w = next_word_lower.trim_matches(|c: char| !c.is_alphanumeric());
    let Some(first) = w.chars().next() else {
        return false;
    };
    const SILENT_H: &[&str] = &["hour", "honest", "honor", "honour", "heir"];
    if SILENT_H.iter().any(|p| w.starts_with(p)) {
        return true;
    }
    if matches!(first, 'a' | 'e' | 'i' | 'o' | 'u') {
        // "an onerous task" and "an oneiric image" keep the vowel sound.
        if w.starts_with("oner") || w.starts_with("oneir") {
            return true;
        }
        // Words that start with a vowel letter but a consonant sound
        // ("a user", "a university", "a European", "a one-time").
        const CONSONANT_SOUND: &[&str] = &[
            "use", "usag", "usur", "usual", "utili", "utensil", "univers", "univ", "unit",
            "unite", "unique", "uniform", "union", "unicorn", "unison", "unilat", "euro",
            "eulog", "euph", "ukulele", "ubiquit", "ure", "uri", "one", "once",
        ];
        if CONSONANT_SOUND.iter().any(|p| w.starts_with(p)) {
            return false;
        }
        return true;
    }
    false
}

/// Simple fallback English grammar fixes (a/an before the right sound, and
/// missing apostrophes in common contractions) used only when the local AI
/// text model is not installed.
pub fn fix_grammar(text: &str) -> String {
    let segs = segments(text);
    let mut out = String::with_capacity(text.len() + 16);
    for (i, seg) in segs.iter().enumerate() {
        if !seg.word {
            out.push_str(&seg.text);
            continue;
        }
        let lower = seg.text.to_lowercase();
        if let Some((_, rep)) = CONTRACTIONS.iter().find(|(k, _)| *k == lower) {
            out.push_str(&match_leading_case(&seg.text, rep));
            continue;
        }
        if lower == "a" || lower == "an" {
            let next_word = segs[i + 1..]
                .iter()
                .find(|s| s.word)
                .map(|s| s.text.to_lowercase());
            if let Some(nx) = next_word {
                let want_an = needs_an(&nx);
                if lower == "a" && want_an {
                    out.push_str(&match_leading_case(&seg.text, "an"));
                    continue;
                }
                if lower == "an" && !want_an {
                    out.push_str(&match_leading_case(&seg.text, "a"));
                    continue;
                }
            }
        }
        out.push_str(&seg.text);
    }
    out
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

/// Full cleanup pipeline for one dictation transcript. When a smart feature
/// is on and the local AI model is installed, the model rewrites the text
/// (grammar, spoken commands, smart list detection). Otherwise the simple
/// rule-based fallbacks run.
pub fn process(text: &str, language: &str, settings: &Settings) -> String {
    let mut out = text.trim().to_string();
    if out.is_empty() {
        return out;
    }
    let mut smart_done = false;
    if settings.cleanup_enabled {
        let lang = language.trim().to_ascii_lowercase();
        let english = lang.is_empty() || lang.starts_with("en");
        if settings.remove_filler_words && english {
            out = remove_fillers(&out);
        }
        if settings.remove_stutters && !out.is_empty() {
            out = collapse_stutters(&out);
        }
        // Spoken commands ("comma", "bulleted", "new line", ...) are exact words,
        // so they are converted first and reliably; the AI model then polishes
        // grammar and detects list structure on the result.
        if settings.spoken_formatting && english && !out.is_empty() {
            out = apply_spoken_formatting(&out);
        }
        if !out.is_empty() && crate::smart::needed(settings) {
            if let Some(smart) = crate::smart::rewrite(&out, language, settings) {
                if !smart.trim().is_empty() {
                    out = smart.trim().to_string();
                    smart_done = true;
                }
            }
        }
        if !smart_done {
            if settings.fix_grammar && english && !out.is_empty() {
                out = fix_grammar(&out);
            }
            if settings.fix_casing && english && !out.is_empty() {
                out = fix_english_casing(&out);
            }
        }
        if !settings.replacements.is_empty() && !out.is_empty() {
            out = apply_replacements(&out, &settings.replacements);
        }
    }
    if !smart_done && !out.is_empty() {
        out = format_output(&out, &settings.output_format);
    }
    out = out.trim().to_string();
    if !out.is_empty()
        && settings.output_format == "plain"
        && settings.append_trailing_space
        && !out.ends_with(char::is_whitespace)
    {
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
    fn stutters_and_repeated_words_are_removed() {
        assert_eq!(collapse_stutters("th- th- think about it"), "think about it");
        assert_eq!(collapse_stutters("th th think about it"), "think about it");
        assert_eq!(collapse_stutters("I I I think so"), "I think so");
        assert_eq!(collapse_stutters("the the cat sat"), "the cat sat");
        assert_eq!(collapse_stutters("I think I think we should go"), "I think we should go");
        assert_eq!(collapse_stutters("very very good"), "very very good");
        assert_eq!(collapse_stutters("no no do not"), "no no do not");
        assert_eq!(collapse_stutters("so so so good"), "so good");
        assert_eq!(collapse_stutters("Check data doc doc doc documentation"), "Check data doc documentation");
        assert_eq!(collapse_stutters("No NO no NO no"), "No");
        // Separate sentences that repeat are left alone.
        assert_eq!(collapse_stutters("No. No. No."), "No. No. No.");
        assert_eq!(collapse_stutters("I think. I think."), "I think. I think.");
        // Punctuation from the repeat is kept; no dangling comma is left.
        assert_eq!(collapse_stutters("I think, I think."), "I think.");
        assert_eq!(collapse_stutters("I think I think."), "I think.");
        // Line breaks are kept.
        assert_eq!(
            collapse_stutters("I I I think.\nNext line."),
            "I think.\nNext line."
        );
    }

    #[test]
    fn grammar_handles_tricky_a_and_an() {
        assert_eq!(fix_grammar("a uninformed person"), "an uninformed person");
        assert_eq!(fix_grammar("an onerous task"), "an onerous task");
        assert_eq!(fix_grammar("a one-time deal"), "a one-time deal");
        assert_eq!(fix_grammar("an university and a idea"), "a university and an idea");
        assert_eq!(fix_grammar("a European city"), "a European city");
    }

    #[test]
    fn grammar_fixes_a_an_and_contractions() {
        assert_eq!(fix_grammar("i dont have a apple"), "i don't have an apple");
        assert_eq!(fix_grammar("a user and an hour"), "a user and an hour");
        assert_eq!(fix_grammar("an cat and a idea"), "a cat and an idea");
        assert_eq!(fix_grammar("Dont forget a umbrella"), "Don't forget an umbrella");
        assert_eq!(fix_grammar("thats what im saying"), "that's what I'm saying");
        let mut s = settings();
        s.fix_casing = false;
        s.remove_filler_words = false;
        s.remove_stutters = false;
        assert_eq!(process("i dont have a apple", "en", &s), "i don't have an apple");
        s.fix_grammar = false;
        assert_eq!(process("i dont have a apple", "en", &s), "i dont have a apple");
    }

    #[test]
    fn output_formatter_makes_lists() {
        assert_eq!(
            format_output("Buy milk. Call mom! Do laundry?", "bullets"),
            "• Buy milk.\n• Call mom!\n• Do laundry?"
        );
        assert_eq!(
            format_output("First step. Second step. Third step.", "numbered"),
            "1. First step.\n2. Second step.\n3. Third step."
        );
        assert_eq!(format_output("3.5 hours is fine", "bullets"), "• 3.5 hours is fine");
        assert_eq!(format_output("keep me", "plain"), "keep me");
        // Multi-byte text (accented letters, ellipsis) must not crash or repeat.
        assert_eq!(
            format_output("Café is nice. Next one. Très bien.", "bullets"),
            "• Café is nice.\n• Next one.\n• Très bien."
        );
        assert_eq!(
            format_output("ééé. A B. C D. … Next item here.", "numbered"),
            "1. ééé.\n2. A B.\n3. C D.\n4. … Next item here."
        );
    }

    #[test]
    fn spoken_bullet_commands_and_format_setting() {
        assert_eq!(
            apply_spoken_formatting("milk bullet point eggs bullet point bread"),
            "milk\n• eggs\n• bread"
        );
        // Speech models often punctuate the command words themselves.
        assert_eq!(
            apply_spoken_formatting("Hello, comma, world. Period. New line. This is a test. Period."),
            "Hello, world.\nThis is a test."
        );
        let mut s = settings();
        s.output_format = "numbered".into();
        assert_eq!(process("First item. Second item.", "en", &s), "1. First item.\n2. Second item.");
        s.output_format = "plain".into();
        s.remove_stutters = false;
        assert_eq!(process("I I I think", "en", &s), "I I I think");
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
