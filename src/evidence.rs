//! Single-pass local retrieval. Retain a ranked page and the current line,
//! never the whole source. Coverage and display clipping are separate facts.
use crate::Error;
use bd_search::fuzzy_match;
use regex::{Regex, RegexBuilder};
use std::{
    io::{self, BufRead},
    time::{Duration, Instant},
};

/// How a search term is interpreted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Case-sensitive substring.
    Literal,
    /// Regular expression applied to one line at a time.
    Regex,
    /// Ordered subsequence with ASCII case folding.
    Fuzzy,
    /// Multi-term search expression over a physical line.
    Filter,
}

impl Mode {
    /// Read the mode a person typed: `literal`, `regex`, `fuzzy` or `filter`.
    pub fn parse(name: &str) -> Result<Self, Error> {
        match name {
            "literal" => Ok(Self::Literal),
            "regex" => Ok(Self::Regex),
            "fuzzy" => Ok(Self::Fuzzy),
            "filter" => Ok(Self::Filter),
            _ => Err(Error::UnknownMode),
        }
    }
}

/// A line predicate compiled once for a bounded scan.
pub struct Query(Predicate);

enum Predicate {
    Literal(String),
    Pattern(Regex),
    Fuzzy(String),
    Filter(bd_search::Query),
}

/// Limits and ranking for one scan.
#[derive(Clone, Copy, Debug)]
pub struct ScanOptions<'a> {
    /// Maximum bytes consumed, including any prefix before `from_line`.
    pub max_bytes: u64,
    /// Maximum time, checked between buffer reads.
    pub timeout: Duration,
    /// First physical, one-based line eligible to match. The prefix is read
    /// under the same limits, so a large offset cannot bypass them.
    pub from_line: u64,
    /// Question that orders the candidates. It never changes which lines match.
    pub objective: Option<&'a str>,
}

impl ScanOptions<'_> {
    /// Scan from the first line without an objective.
    pub const fn new(max_bytes: u64, timeout: Duration) -> Self {
        Self {
            max_bytes,
            timeout,
            from_line: 1,
            objective: None,
        }
    }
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
    /// Compile a term. Reject one that is empty or oversized, or an expression
    /// that fails bounded compilation.
    pub fn parse(mode: Mode, term: &str) -> Result<Self, Error> {
        if term.is_empty() || term.len() > 256 {
            return Err(Error::InvalidTerm);
        }
        Ok(Self(match mode {
            Mode::Literal => Predicate::Literal(term.into()),
            Mode::Regex => RegexBuilder::new(term)
                .size_limit(1 << 20)
                .dfa_size_limit(1 << 20)
                .build()
                .map(Predicate::Pattern)
                .map_err(|_| Error::InvalidRegex)?,
            Mode::Filter => bd_search::Query::parse(term)
                .map(Predicate::Filter)
                .map_err(Error::Filter)?,
            Mode::Fuzzy => Predicate::Fuzzy(term.to_ascii_lowercase()),
        }))
    }

    /// Return a ranking cost and the byte boundary at which to anchor the
    /// excerpt. Display clipping must not drop a late match on a long line.
    fn locate(&self, line: &str) -> Option<bd_search::Match> {
        let (cost, anchor) = match &self.0 {
            Predicate::Literal(s) => (0, line.find(s)?),
            Predicate::Pattern(r) => (0, r.find(line)?.start()),
            Predicate::Filter(filter) => return filter.find(line),
            Predicate::Fuzzy(term) => return fuzzy_match(term, line),
        };
        Some(bd_search::Match {
            cost,
            anchor,
            similarity: None,
        })
    }

    /// Read until the byte or time limit, with a maximum 64 KiB per physical
    /// line. Oversized or binary records never count as negative matches.
    ///
    /// # Errors
    /// Propagates reader errors. Time and byte limits return a partial page.
    /// A blocking reader must enforce its own I/O deadlines.
    pub fn scan(&self, mut reader: impl BufRead, options: &ScanOptions<'_>) -> io::Result<Page> {
        let limit = options.max_bytes;
        let mut focus = crate::ranking::Focus::new(options.objective);
        let mut page = Page {
            fuzzy: matches!(self.0, Predicate::Fuzzy(_) | Predicate::Filter(_)),
            from_line: options.from_line.max(1),
            ..Page::default()
        };
        let start = Instant::now();
        let mut bytes = Vec::new();
        let mut overflow = false;
        let mut number = 0;
        while page.scanned < limit && start.elapsed() < options.timeout {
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
        let q = Query::parse(Mode::Regex, "(?i)error").unwrap();
        let page = q
            .scan(
                BufReader::with_capacity(17, raw.as_bytes()),
                &ScanOptions::new(100000, Duration::from_secs(3)),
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
        let page = q
            .scan(
                raw.as_bytes(),
                &ScanOptions::new(100, Duration::from_secs(1)),
            )
            .unwrap();
        assert!(!page.reached_end);
    }

    #[test]
    fn long_unicode_lines_retain_late_matches() {
        let raw = format!("{}NX-274", "中".repeat(18000));
        for mode in [Mode::Literal, Mode::Regex, Mode::Fuzzy] {
            let page = Query::parse(mode, "NX-274")
                .unwrap()
                .scan(
                    raw.as_bytes(),
                    &ScanOptions::new(65536, Duration::from_secs(1)),
                )
                .unwrap();
            assert!(page.hits[0].excerpt.starts_with('…'));
            assert!(page.hits[0].excerpt.ends_with("NX-274"));
        }
    }

    #[test]
    fn exact_scan_samples_both_boundaries_and_can_refocus() {
        let raw = "event\n".repeat(100);
        let q = Query::parse(Mode::Literal, "event").unwrap();
        let page = q
            .scan(
                raw.as_bytes(),
                &ScanOptions {
                    from_line: 30,
                    ..ScanOptions::new(4096, Duration::from_secs(1))
                },
            )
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
        let page = Query::parse(Mode::Fuzzy, "ABC")
            .unwrap()
            .scan(
                raw.as_bytes(),
                &ScanOptions::new(1024, Duration::from_secs(1)),
            )
            .unwrap();
        assert_eq!(page.hits[0].line, 61);
    }
}
