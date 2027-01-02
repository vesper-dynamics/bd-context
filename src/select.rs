//! Rank only known evidence shapes. Arbitrary arrays may be ordered records.
use crate::{CleanStats, Error};
use serde_json::{Value, json};
use std::cmp::Reverse;

/// Bounded vocabulary from the current question and optional task focus.
pub struct Focus {
    terms: Vec<String>,
    follow_up: bool,
    process_count: Option<usize>,
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && w.len() <= 64)
        .map(str::to_lowercase)
}

impl Focus {
    /// Prefer question terms. An explicit task can supply additional subjects.
    pub fn new(question: &str, topic: &str) -> Self {
        let mut terms = Vec::new();
        let mut follow_up = question
            .trim()
            .trim_end_matches('?')
            .eq_ignore_ascii_case("why");
        let mut after_top = false;
        let mut process_count = None;
        for (index, word) in words(question).take(96).enumerate() {
            if after_top {
                process_count = word
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n > 0)
                    .map(|n| n.min(10));
            }
            after_top = word == "top";
            if matches!(
                word.as_str(),
                "it" | "they"
                    | "them"
                    | "that"
                    | "those"
                    | "these"
                    | "its"
                    | "their"
                    | "previous"
                    | "again"
                    | "instead"
                    | "above"
            ) || (index == 0 && matches!(word.as_str(), "continue" | "and" | "also"))
            {
                follow_up = true;
            }
        }
        for word in words(question).chain(words(topic)).take(160) {
            if (word.len() < 3 && !word.bytes().all(|b| b.is_ascii_digit()))
                || matches!(
                    word.as_str(),
                    "what"
                        | "which"
                        | "there"
                        | "are"
                        | "the"
                        | "this"
                        | "that"
                        | "they"
                        | "them"
                        | "can"
                        | "you"
                        | "with"
                        | "for"
                        | "and"
                        | "show"
                        | "why"
                        | "how"
                        | "does"
                        | "from"
                        | "have"
                        | "about"
                        | "please"
                        | "would"
                        | "could"
                        | "your"
                        | "was"
                        | "has"
                        | "use"
                )
                || terms.contains(&word)
            {
                continue;
            }
            terms.push(word);
            if terms.len() == 32 {
                break;
            }
        }
        Self {
            terms,
            follow_up,
            process_count,
        }
    }

    fn score(&self, text: &str) -> u32 {
        let mut seen = 0_u32;
        for word in words(text).take(512) {
            if let Some(i) = self.terms.iter().position(|t| *t == word) {
                seen |= 1 << i;
            }
        }
        seen.count_ones()
    }

    /// Keep the latest finding and the most relevant earlier finding,
    /// breaking ties by recency. Preserve the user's chronology.
    pub fn findings<'a>(&self, notes: &'a [String]) -> Vec<&'a str> {
        let Some((latest, prior)) = notes.split_last() else {
            return Vec::new();
        };
        prior
            .iter()
            .max_by_key(|note| self.score(note))
            .into_iter()
            .chain([latest])
            .map(String::as_str)
            .collect()
    }

    /// Return at most two exchange indices in time order. Resolve a short
    /// follow-up against the most recent pair even without lexical overlap.
    pub fn exchanges<'a>(&self, pairs: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<usize> {
        let mut ranked: Vec<_> = pairs
            .enumerate()
            .map(|(i, (q, a))| (2 * self.score(q) + self.score(a), i))
            .collect();
        if self.follow_up
            && let Some(last) = ranked.last_mut()
        {
            last.0 = u32::MAX;
        }
        ranked.retain(|(score, _)| *score > 0);
        ranked.sort_unstable_by_key(|item| Reverse(*item));
        let mut selected: Vec<_> = ranked.into_iter().take(2).map(|(_, i)| i).collect();
        selected.sort_unstable();
        selected
    }

    /// Rank known collections before applying the byte ceiling. Keep
    /// selected records intact as a set instead of removing their tails.
    pub fn compact(
        &self,
        item: &Value,
        cap: usize,
        bytes: usize,
    ) -> Result<(Value, CleanStats), Error> {
        let mut data = item.clone();
        let ranked = self.select(&mut data, cap);
        if ranked && data.to_string().len() > bytes {
            self.select(&mut data, 3);
        }
        // read_file already provides numbered lines. Preserve the original
        // coordinates, mark gaps, and never scramble a diff or plain text.
        if data["start_line"].is_number()
            && data["end_line"].is_number()
            && let Some(text) = data["content"].as_str()
            && text.len() > bytes / 2
        {
            let mut lines: Vec<_> = text.lines().enumerate().collect();
            let count = lines.len();
            lines.sort_by_cached_key(|(i, line)| (Reverse(self.score(line)), *i));
            let mut kept = Vec::new();
            let mut room = bytes / 2;
            for row in lines {
                if row.1.len() < room {
                    room -= row.1.len() + 1;
                    kept.push(row);
                }
            }
            if !kept.is_empty() && kept.len() < count {
                kept.sort_unstable_by_key(|row| row.0);
                let lost = count - kept.len();
                let excerpt = kept
                    .into_iter()
                    .map(|(_, line)| line)
                    .collect::<Vec<_>>()
                    .join("\n");
                data["content"] = json!(excerpt);
                data["omitted_lines"] = json!(lost);
                data["partial"] = json!(true);
                data["truncated"] = json!(true);
            }
        }
        crate::compact::compact(&data, bytes, ranked)
    }

    /// Select representative rows without changing their original order.
    /// Keep severity and frequency anchors for the journal, headers and
    /// leaders for process rankings, and exact path/line pairs for search.
    /// Returns true if any of the known collection shapes were present.
    pub fn select(&self, value: &mut Value, cap: usize) -> bool {
        let mut known = false;
        let mut removed = 0;
        for (pointer, kind) in [
            ("/events", "events"),
            ("/data/not_active", "service"),
            ("/data/unknown", "service"),
            ("/observation/data/not_active", "service"),
            ("/observation/data/unknown", "service"),
            ("/matches", "matches"),
            ("/data/events", "events"),
            ("/observation/data/events", "events"),
            ("/data/rss_kib", "process"),
            ("/data/cpu_percent", "process"),
            ("/observation/data/rss_kib", "process"),
            ("/observation/data/cpu_percent", "process"),
        ] {
            let Some(rows) = value.pointer_mut(pointer).and_then(Value::as_array_mut) else {
                continue;
            };
            known = true;
            // Preserve rank when asked for a specific top N. A header
            // consumes one row and a process match must not reorder it.
            if kind == "process"
                && let Some(n) = self.process_count
            {
                let keep = (n + 1).min(rows.len());
                removed += rows.len() - keep;
                rows.truncate(keep);
                continue;
            }
            if rows.len() <= cap.max(3) {
                continue;
            }
            let frequent = (kind == "events")
                .then(|| {
                    rows.iter()
                        .enumerate()
                        .max_by_key(|(i, row)| {
                            (row["count"].as_u64().unwrap_or_default(), Reverse(*i))
                        })
                        .map(|(i, _)| i)
                })
                .flatten();
            let mut ranks: Vec<_> = rows
                .iter()
                .enumerate()
                .map(|(i, row)| {
                    let anchor = (kind == "events" && (i == 0 || Some(i) == frequent))
                        || (kind == "process" && i < 2);
                    let text = row
                        .as_str()
                        .or_else(|| row["message"].as_str())
                        .or_else(|| row["text"].as_str())
                        .unwrap_or("");
                    (Reverse(anchor), Reverse(self.score(text)), i)
                })
                .collect();
            ranks.sort_unstable();
            let mut indices: Vec<_> = ranks
                .into_iter()
                .take(cap.max(3))
                .map(|(_, _, i)| i)
                .collect();
            indices.sort_unstable();
            removed += rows.len() - indices.len();
            *rows = indices.into_iter().map(|i| rows[i].take()).collect();
        }
        if removed > 0 {
            value["partial"] = json!(true);
            value["omitted_entries"] = json!(
                removed.saturating_add(value["omitted_entries"].as_u64().unwrap_or(0) as usize)
            );
        }
        known
    }
}
