//! Normalize untrusted text before encoding. Only observation fields undergo
//! credential filtering and whitespace compaction. An explicit command keeps
//! its quoting, horizontal spacing and line structure.
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// Aggregate effects, never the input or removed text.
#[derive(Default, Clone, Copy, Debug)]
pub struct CleanStats {
    /// Controls, formatting characters and redundant whitespace removed.
    pub stripped_chars: usize,
    /// Number of strings shortened to fit a byte ceiling.
    pub clipped_strings: usize,
    /// Number of matched credentials replaced in automatic observations.
    pub redacted_tokens: usize,
}

impl std::ops::AddAssign for CleanStats {
    fn add_assign(&mut self, rhs: Self) {
        self.stripped_chars += rhs.stripped_chars;
        self.clipped_strings += rhs.clipped_strings;
        self.redacted_tokens += rhs.redacted_tokens;
    }
}

fn escape(c: char, chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    const LIMIT: usize = 256;
    match c {
        '[' | '\u{9b}' => {
            for _ in 0..LIMIT {
                if chars.peek().is_some_and(|&ch| ch == '\n') {
                    break;
                }
                let Some(ch) = chars.next() else {
                    break;
                };
                if ('@'..='~').contains(&ch) {
                    break;
                }
            }
        }
        ']' | 'P' | '^' | '_' | 'X' | '\u{90}' | '\u{98}' | '\u{9d}'..='\u{9f}' => {
            for _ in 0..LIMIT {
                if chars.peek().is_some_and(|&ch| ch == '\n') {
                    break;
                }
                let Some(ch) = chars.next() else {
                    break;
                };
                if matches!(ch, '\x07' | '\u{9c}') {
                    break;
                }
                if ch == '\x1b' && chars.next_if_eq(&'\\').is_some() {
                    break;
                }
            }
        }
        ' '..='/' => {
            let mut count = 0;
            while count < LIMIT && chars.next_if(|c| (' '..='/').contains(c)).is_some() {
                count += 1;
            }
            if count < LIMIT && !chars.peek().is_some_and(|&ch| ch == '\n') {
                chars.next();
            }
        }
        _ => {}
    }
}

fn clip(s: &mut String, max: usize, stats: &mut CleanStats) {
    if s.len() > max {
        s.truncate(s.floor_char_boundary(max));
        stats.clipped_strings += 1;
    }
}

/// Remove terminal sequences and invisible controls. Keep tabs, line breaks
/// and explicit user text, including strings resembling credentials.
pub fn clean_text(input: &str, max_bytes: Option<usize>) -> (String, CleanStats) {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => {
                if let Some(code) = chars.next() {
                    escape(code, &mut chars)
                }
            }
            '\u{90}' | '\u{98}' | '\u{9b}' | '\u{9d}'..='\u{9f}' => escape(c, &mut chars),
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push('\n');
            }
            '\n' | '\t' => out.push(c),
            '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{200b}'..='\u{200d}'
            | '\u{feff}'
            | '\u{e0000}'..='\u{e007f}' => {}
            _ if c.is_control() => {}
            _ => out.push(c),
        }
    }
    let mut stats = CleanStats {
        stripped_chars: input.chars().count() - out.chars().count(),
        ..Default::default()
    };
    if let Some(limit) = max_bytes {
        clip(&mut out, limit, &mut stats);
    }
    (out, stats)
}

// Match after removing stealth characters, before clipping. A missing end
// marker is normal when a reader reaches its source limit inside a PEM block.
static SECRETS: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?s:-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z))",
        r"|(?i:authorization\s*:\s*bearer\s+)[^\s,;]+",
        r"|(?:ghp_|gho_|github_pat_|sk-proj-|sk-ant-)[A-Za-z0-9_-]{8,}",
        r"|AIza[A-Za-z0-9_-]{35}",
        r"|(?i:[?&](?:password|token)=)[^&\s#]+"
    ))
});

fn observation(s: &str, stats: &mut CleanStats) -> String {
    let Ok(regex) = SECRETS.as_ref() else {
        stats.redacted_tokens += 1;
        return "[REDACTED]".into();
    };
    let redacted = regex.replace_all(s, |_: &regex::Captures<'_>| {
        stats.redacted_tokens += 1;
        "[REDACTED]"
    });
    let mut blanks = 0;
    let mut out = String::new();
    for line in redacted.split_inclusive('\n') {
        let text = line.trim_end();
        if text.is_empty() {
            blanks += 1;
        } else {
            blanks = 0;
        }
        if blanks <= 2 {
            out.push_str(text);
            if line.ends_with('\n') {
                out.push('\n');
            }
        }
    }
    stats.stripped_chars += redacted.chars().count() - out.chars().count();
    out
}

/// Normalize a caller-owned tree. A leaf limit also enables observation masking.
pub(crate) fn walk(value: &mut Value, limit: Option<usize>, stats: &mut CleanStats) {
    match value {
        Value::String(s) => {
            let (mut text, delta) = clean_text(s, None);
            *stats += delta;
            if let Some(limit) = limit {
                text = observation(&text, stats);
                clip(&mut text, limit, stats);
            }
            *s = text;
        }
        Value::Array(rows) => {
            for row in rows {
                walk(row, limit, stats)
            }
        }
        Value::Object(map) => {
            for field in map.values_mut() {
                walk(field, limit, stats)
            }
        }
        _ => {}
    }
}

/// Clean automatic observation values recursively. Keys are schema names.
/// An explicit command or task must use [clean_text] instead.
pub fn clean_value(value: &Value, max_leaf_bytes: usize) -> (Value, CleanStats) {
    let mut clean = value.clone();
    let mut stats = CleanStats::default();
    walk(&mut clean, Some(max_leaf_bytes), &mut stats);
    (clean, stats)
}
