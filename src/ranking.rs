//! Retrieval decides which original lines merit a closer look. Only after
//! selection may a worker name references. No text is generated at this layer.
use crate::evidence::{Hit, Location, Page, excerpt};

#[derive(Default)]
pub(crate) struct Focus {
    terms: Vec<String>,
    research: bool,
    last: Option<Hit>,
}

impl Focus {
    pub fn new(objective: Option<&str>) -> Self {
        let mut terms = Vec::new();
        for word in objective
            .unwrap_or_default()
            .split(|c: char| !c.is_alphanumeric())
        {
            let word = word.to_ascii_lowercase();
            if word.len() < 3
                || matches!(
                    word.as_str(),
                    "the"
                        | "and"
                        | "with"
                        | "what"
                        | "when"
                        | "how"
                        | "any"
                        | "that"
                        | "this"
                        | "why"
                        | "which"
                        | "where"
                        | "are"
                        | "please"
                        | "from"
                        | "only"
                )
                || terms.contains(&word)
            {
                continue;
            }
            terms.push(word);
            if terms.len() == 12 {
                break;
            }
        }
        Self {
            terms,
            last: None,
            research: objective.is_some(),
        }
    }

    pub fn consider(
        &mut self,
        page: &mut Page,
        number: u64,
        text: &str,
        matched: bd_search::Match,
        offset: u64,
    ) {
        let location = Location {
            offset,
            anchor: matched.anchor,
        };
        if !self.research {
            return page.retain(number, text, matched, location);
        }
        // The first and latest lines are independent boundary samples. Rank
        // interior candidates by distinct objective terms, then fuzzy cost.
        let lower = text.to_ascii_lowercase();
        let mut found = 0;
        let mut at = None;
        let mut approximate = None;
        let mut close = 0;
        for term in &self.terms {
            if let Some(pos) = lower.find(term) {
                found += 1;
                at.get_or_insert(pos);
            } else if term.len() >= 4
                && let Some(bd_search::Match {
                    cost, anchor: pos, ..
                }) = bd_search::fuzzy_match(term, text)
                // The ranking cost counts scalars. The anchor counts bytes.
                // A wide prefix must not disguise a scattered subsequence.
                && cost.saturating_sub(text[..pos].chars().count()) <= 6
            {
                close += 1;
                approximate.get_or_insert(pos);
            }
        }
        let anchor = at.or(approximate).unwrap_or(location.anchor);
        let hit = Hit {
            line: number,
            location: Some(Location { anchor, ..location }),
            excerpt: excerpt(text, anchor),
            represented: 1,
            similarity: matched.similarity,
            whole: text.chars().nth(240).is_none(),
            // An exact objective term always outweighs approximate cues.
            score: ((self.terms.len() - found) * 13 + self.terms.len() - close) * 1_000_000
                + matched.cost.min(999_999),
        };
        if page.hits.is_empty() {
            page.hits.push(hit);
        } else if let Some(prior) = self.last.replace(hit) {
            // Keep the latest independent even for identical endpoints.
            // Never equate clipped lines based only on their visible excerpt.
            if prior.whole
                && let Some(existing) = page
                    .hits
                    .iter_mut()
                    .find(|h| h.whole && h.excerpt == prior.excerpt)
            {
                existing.represented += 1;
                return;
            }
            let index = 1 + page.hits[1..].partition_point(|h| h.score <= prior.score);
            if index < 15 {
                page.hits.insert(index, prior);
                page.hits.truncate(15);
            }
        }
    }

    pub fn finish(self, page: &mut Page) {
        if let Some(last) = self.last {
            page.hits.push(last);
        }
    }
}

impl Page {
    fn retain(&mut self, number: u64, text: &str, matched: bd_search::Match, location: Location) {
        let cost = matched.cost;
        let index = if self.fuzzy {
            self.hits.partition_point(|h| h.score <= cost)
        } else {
            if self.hits.len() == 16 {
                self.hits.remove(8);
            }
            self.hits.len()
        };
        if index < 16 {
            self.hits.insert(
                index,
                Hit {
                    line: number,
                    location: Some(location),
                    excerpt: excerpt(text, location.anchor),
                    score: cost,
                    represented: 1,
                    similarity: matched.similarity,
                    whole: text.chars().nth(240).is_none(),
                },
            );
            self.hits.truncate(16);
        }
    }
}

#[test]
fn a_midstream_incident_survives_sampling_without_a_worker() {
    use crate::selection;
    let log = format!(
        "{}service ERROR ID 74\n{}",
        "service up\n".repeat(12000),
        "service up\n".repeat(8000)
    );
    let page = crate::evidence::Query::parse(crate::evidence::Mode::Literal, "service")
        .unwrap()
        .scan(
            log.as_bytes(),
            &crate::evidence::ScanOptions {
                objective: Some("What error ID appears?"),
                ..crate::evidence::ScanOptions::new(1 << 20, std::time::Duration::from_secs(3))
            },
        )
        .unwrap();
    assert!(page.reached_end);
    assert_eq!(page.matches, 20001);
    assert_eq!(page.hits.len(), 3);
    assert_eq!(page.hits[0].represented, 19999);
    let data = selection::project(&page, None);
    assert_eq!(data["lines"][0]["line"], 1);
    assert_eq!(data["lines"][1]["line"], 12001);
    assert_eq!(data["lines"][2]["line"], 20001);
}

#[test]
fn grouping_preserves_boundaries_corrections_and_distinct_clipped_rows() {
    let log = format!(
        "svc up\n{}svc fix after restart\nsvc {}a\nsvc {}b\nsvc up\n",
        "svc down\n".repeat(1000),
        ".".repeat(400),
        ".".repeat(400)
    );
    let page = crate::evidence::Query::parse(crate::evidence::Mode::Filter, "^svc !debug")
        .unwrap()
        .scan(
            log.as_bytes(),
            &crate::evidence::ScanOptions {
                objective: Some("Which restart?"),
                ..crate::evidence::ScanOptions::new(65536, std::time::Duration::from_secs(1))
            },
        )
        .unwrap();
    assert_eq!(page.matches, 1005);
    assert_eq!(page.hits.len(), 6);
    assert_eq!(page.hits[0].line, 1);
    assert_eq!(page.hits[1].line, 1002);
    assert_eq!(page.hits[5].line, 1005);
    assert_eq!(page.hits.iter().map(|h| h.represented).sum::<u64>(), 1005);
}

#[test]
fn objective_prefers_exact_anchors_and_counts_gaps_in_scalars() {
    let log = format!(
        "svc first\nsvc earlier\nsvc {}r---e---s---e---t\nsvc re-set {}fatal\nsvc last\n",
        "界".repeat(30),
        ".".repeat(400)
    );
    let page = crate::evidence::Query::parse(crate::evidence::Mode::Literal, "svc")
        .unwrap()
        .scan(
            log.as_bytes(),
            &crate::evidence::ScanOptions {
                objective: Some("reset fatal"),
                ..crate::evidence::ScanOptions::new(65536, std::time::Duration::from_secs(1))
            },
        )
        .unwrap();
    assert_eq!(page.hits[1].line, 4);
    assert!(page.hits[1].excerpt.ends_with("fatal"));
    assert_eq!(page.hits[2].line, 2);
}
