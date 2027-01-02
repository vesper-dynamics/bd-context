//! Single-pass local retrieval. Retain a ranked page and the current line,
//! never the whole source. Coverage and display clipping are separate facts.
use regex::{Regex, RegexBuilder};
use std::{
    io::{self, BufRead},
    time::{Duration, Instant},
};

/// A line predicate compiled once for a bounded scan.
pub enum Query {
    /// Case-sensitive substring.
    Literal(String),
    /// Compiled regular expression applied to one line at a time.
    Pattern(Regex),
    /// Ordered subsequence with ASCII case folding.
    Fuzzy(String),
    /// Multi-term search expression over a physical line.
    Filter(bd_search::Query),
}

/// Byte coordinates for bounded lookaround. These refer to one version
/// of a single file and are never serialized into provider requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    /// First byte of the original line relative to the source.
    pub offset: u64,
    /// Match position in bytes relative to that line.
    pub anchor: usize,
}

/// Maximum buffered bytes per physical record, including the newline.
pub const RECORD_LIMIT: usize = 65536;

/// A ranked match retained from the scanned region.
#[derive(Debug, PartialEq)]
pub struct Hit {
    /// Local lookaround coordinates, absent on synthetic inspector rows.
    pub location: Option<Location>,
    /// One-based source line or request-local row number.
    pub line: u64,
    /// Possibly clipped text around the match. Treat as untrusted data.
    pub excerpt: String,
    /// Observed copies represented by this candidate while retained, including itself.
    pub represented: u64,
    /// Word similarity for explicit threshold queries. Local display only.
    pub similarity: Option<u8>,
    pub(crate) whole: bool,
    pub(crate) score: usize,
}

/// A bounded selection plus coverage of the underlying read.
#[derive(Default, Debug)]
pub struct Page {
    pub(crate) fuzzy: bool,
    /// Retained candidates. A page may contain fewer hits than observed matches.
    pub hits: Vec<Hit>,
    /// First one-based line eligible to match.
    pub from_line: u64,
    /// Bytes consumed, including any prefix and skipped records.
    pub scanned: u64,
    /// Count before ranking and excerpt clipping.
    pub matches: u64,
    /// Complete records rejected as binary, invalid UTF-8 or oversized.
    pub skipped: u64,
    /// Whether the reader reported EOF. Also check [skipped](Self::skipped).
    pub reached_end: bool,
}

impl Query {
    /// Compile a literal, regex, fuzzy or filter query. Reject an unknown mode, an
    /// empty or oversized term, or a regex that fails bounded compilation.
    pub fn new(mode: &str, term: &str) -> Result<Self, &'static str> {
        if term.is_empty() || term.len() > 256 {
            return Err("provide a 1–256 byte query");
        }
        match mode {
            "literal" => Ok(Self::Literal(term.into())),
            "regex" => RegexBuilder::new(term)
                .size_limit(1 << 20)
                .dfa_size_limit(1 << 20)
                .build()
                .map(Self::Pattern)
                .map_err(|_| "invalid or oversized regex"),
            "filter" => bd_search::Query::parse(term)
                .map(Self::Filter)
                .map_err(bd_search::QueryError::message),
            "fuzzy" => Ok(Self::Fuzzy(term.to_ascii_lowercase())),
            _ => Err("expected literal, regex, fuzzy or filter"),
        }
    }
    /// Return a ranking cost and the byte boundary at which to anchor the
    /// excerpt. Display clipping must not drop a late match on a long line.
    fn locate(&self, line: &str) -> Option<bd_search::Match> {
        let (cost, anchor) = match self {
            Self::Literal(s) => (0, line.find(s)?),
            Self::Pattern(r) => (0, r.find(line)?.start()),
            Self::Filter(filter) => return filter.find(line),
            Self::Fuzzy(term) => return fuzzy_match(term, line),
        };
        Some(bd_search::Match {
            cost,
            anchor,
            similarity: None,
        })
    }

    /// Stop at the byte/time limit, with a maximum 64 KiB per physical line.
    /// Oversized or binary records never count as negative matches.
    pub fn scan(&self, reader: impl BufRead, limit: u64, timeout: Duration) -> io::Result<Page> {
        self.scan_from(reader, 1, limit, timeout)
    }

    /// The offset is a physical, one-based source line. Read the prefix under
    /// the same I/O limits so a large offset cannot bypass the scan budget.
    pub fn scan_from(
        &self,
        reader: impl BufRead,
        from_line: u64,
        limit: u64,
        timeout: Duration,
    ) -> io::Result<Page> {
        self.search(reader, from_line, limit, timeout, None)
    }

    /// The objective affects ranking only. Keep the original match predicate,
    /// coverage accounting, and source line numbering identical to a local scan.
    ///
    /// # Errors
    /// Propagates reader errors. Time and byte limits return a partial page.
    /// A blocking reader must enforce its own I/O deadlines.
    pub fn search(
        &self,
        mut reader: impl BufRead,
        from_line: u64,
        limit: u64,
        timeout: Duration,
        objective: Option<&str>,
    ) -> io::Result<Page> {
        let mut focus = crate::ranking::Focus::new(objective);
        let mut page = Page {
            fuzzy: matches!(self, Self::Fuzzy(_) | Self::Filter(_)),
            from_line: from_line.max(1),
            ..Page::default()
        };
        let start = Instant::now();
        let mut bytes = Vec::new();
        let mut overflow = false;
        let mut number = 0;
        while page.scanned < limit && start.elapsed() < timeout {
            let buf = reader.fill_buf()?;
            let eof = buf.is_empty();
            if eof && bytes.is_empty() && !overflow {
                page.reached_end = true;
                break;
            }
            let take = buf.len().min((limit - page.scanned) as usize);
            let chunk = &buf[..take];
            let length = chunk
                .iter()
                .position(|b| *b == b'\n')
                .map_or(take, |i| i + 1);
            let complete = eof || chunk[..length].ends_with(b"\n");
            if bytes.len() + length > RECORD_LIMIT {
                overflow = true
            }
            if !overflow {
                bytes.extend_from_slice(&chunk[..length])
            }
            reader.consume(length);
            page.scanned += length as u64;
            if !complete {
                continue;
            }
            number += 1;
            if let Ok(line) = std::str::from_utf8(&bytes)
                && !overflow
                && !bytes.contains(&0)
            {
                let line = line.trim_end_matches(['\n', '\r']);
                if number >= page.from_line
                    && let Some(found) = self.locate(line)
                {
                    page.matches += 1;
                    let offset = page.scanned - bytes.len() as u64;
                    focus.consider(&mut page, number, line, found, offset);
                }
            } else {
                page.skipped += 1
            }
            bytes.clear();
            overflow = false;
            if eof {
                page.reached_end = true;
                break;
            }
        }
        focus.finish(&mut page);
        Ok(page)
    }
}

/// Keep up to 240 Unicode scalars around a byte anchor, adding an ellipsis
/// at each clipped end. A byte inside a character rounds down.
pub fn excerpt(line: &str, start: usize) -> String {
    // Keep room for 48 characters of context before the first matched byte.
    // When the line fits in full, retain it regardless of match position.
    if line.chars().nth(240).is_none() {
        return line.to_owned();
    }
    let offset = line[..line.floor_char_boundary(start)]
        .char_indices()
        .rev()
        .nth(47)
        .map_or(0, |(i, _)| i);
    let mut out = String::new();
    if offset > 0 {
        out.push('…');
    }
    let mut chars = line[offset..].chars();
    out.extend(chars.by_ref().take(240));
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

use bd_search::fuzzy_match;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn scans_across_boundaries_and_reports_partial_coverage() {
        let raw = format!(
            "{}\n{}late ERROR",
            "x".repeat(66000),
            "error\n".repeat(1000)
        );
        let q = Query::new("regex", "(?i)error").unwrap();
        let page = q
            .scan(
                BufReader::with_capacity(17, raw.as_bytes()),
                100000,
                Duration::from_secs(3),
            )
            .unwrap();
        assert_eq!(
            (
                page.matches,
                page.hits.len(),
                page.skipped,
                page.reached_end
            ),
            (1001, 16, 1, true)
        );
        let page = q.scan(raw.as_bytes(), 100, Duration::from_secs(1)).unwrap();
        assert!(!page.reached_end);
    }

    #[test]
    fn long_unicode_lines_retain_late_matches() {
        let raw = format!("{}NX-274", "中".repeat(18000));
        for mode in ["literal", "regex", "fuzzy"] {
            let page = Query::new(mode, "NX-274")
                .unwrap()
                .scan(raw.as_bytes(), 65536, Duration::from_secs(1))
                .unwrap();
            assert!(page.hits[0].excerpt.starts_with('…'));
            assert!(page.hits[0].excerpt.ends_with("NX-274"));
        }
    }

    #[test]
    fn exact_scan_samples_both_boundaries_and_can_refocus() {
        let raw = "event\n".repeat(100);
        let q = Query::new("literal", "event").unwrap();
        let page = q
            .scan_from(raw.as_bytes(), 30, 4096, Duration::from_secs(1))
            .unwrap();
        assert_eq!(page.matches, 71);
        assert_eq!(page.hits[0].line, 30);
        assert_eq!(page.hits[7].line, 37);
        assert_eq!(page.hits[8].line, 93);
        assert_eq!(page.hits[8].location.unwrap().offset, 92 * 6);
        assert_eq!(page.hits[15].line, 100);
    }

    #[test]
    fn fuzzy_ranks_late_exact_match_first() {
        let raw = format!("{}abc", "a b c\n".repeat(60));
        let page = Query::new("fuzzy", "ABC")
            .unwrap()
            .scan(raw.as_bytes(), 1024, Duration::from_secs(1))
            .unwrap();
        assert_eq!(page.hits[0].line, 61);
    }
}
