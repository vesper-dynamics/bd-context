//! Select a single bounded measurement from an explicit local question.
//! A match identifies a projection. The host still owns access and collection.

/// One sort order for a visible process snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ranking {
    /// Use of one logical CPU over a short interval.
    Cpu,
    /// Resident set including shared pages.
    Resident,
}

/// Local observations with narrower disclosure than a full inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Diagnostic {
    /// Installed totals and installation reasons when recorded.
    Packages,
    /// Space on /, excluding device names and other mounts.
    RootSpace,
    /// Counts from the visible boot window without journal messages.
    BootCounts,
    /// Labelled current temperatures without fan readings.
    Temperatures,
    /// A single ranking with at most ten process names, PIDs and measurements.
    Processes {
        /// Requested sort order.
        by: Ranking,
        /// Requested row count in 1..=10. Hosts must enforce the bound too.
        limit: u8,
    },
}

impl Diagnostic {
    /// Inspector that must be registered independently by the host.
    pub fn source(self) -> &'static str {
        match self {
            Self::Packages => "packages",
            Self::RootSpace => "filesystem",
            Self::BootCounts => "boot",
            Self::Temperatures => "thermal",
            Self::Processes { .. } => "processes",
        }
    }

    /// Match a complete question. Avoid discarding paths, signs or filters
    /// during normalization. Explicit guide pins use their own route.
    pub fn from_question(question: &str) -> Option<Self> {
        let text = question.trim().trim_end_matches(['?', '.', '!']);
        if text.len() > 180 || text.chars().any(|c| !c.is_ascii_alphanumeric() && c != ' ') {
            return None;
        }
        let words = super::normalize(text);
        let words = words.strip_suffix(" keep it brief").unwrap_or(&words);
        let words = words.strip_prefix("please ").unwrap_or(words);
        Some(match words {
            "how many packages are installed on this machine"
            | "how many packages are installed on my system"
            | "how many packages do i have installed"
            | "show my installed package totals"
            | "show my package stats" => Self::Packages,
            "how much space is available on my root filesystem"
            | "how much free space is on my root filesystem"
            | "how much disk space is free on this system"
            | "show my root filesystem usage" => Self::RootSpace,
            "how many errors are in my system logs"
            | "how many warnings are in my system logs"
            | "how many errors and warnings are visible this boot"
            | "how many errors and warnings are in my boot logs"
            | "show my boot error and warning counts" => Self::BootCounts,
            "show my hardware temperatures"
            | "what are my hardware temperatures"
            | "what are my current temperatures"
            | "show temperatures on this machine" => Self::Temperatures,
            _ => process_question(words)?,
        })
    }
}

fn process_question(words: &str) -> Option<Diagnostic> {
    let (limit, metric) = if let Some(query) = words.strip_prefix("show my top ") {
        let (count, metric) = query.split_once(" processes by ")?;
        (count.parse::<u8>().ok()?, metric)
    } else if let Some(metric) = words.strip_prefix("which of my processes uses the most ") {
        (1, metric)
    } else {
        (
            5,
            words.strip_prefix("which of my processes are using the most ")?,
        )
    };
    let by = match metric {
        "cpu" => Ranking::Cpu,
        "memory" | "ram" | "rss" | "resident memory" => Ranking::Resident,
        _ => return None,
    };
    (1..=10)
        .contains(&limit)
        .then_some(Diagnostic::Processes { by, limit })
}

#[test]
fn only_one_explicit_local_measurement() {
    for (q, id) in [
        ("Show my top 3 processes by CPU", "processes"),
        ("How many packages do I have installed?", "packages"),
        ("Show my root filesystem usage", "filesystem"),
        ("Show my boot error and warning counts", "boot"),
        ("Please show my hardware temperatures.", "thermal"),
    ] {
        assert_eq!(Diagnostic::from_question(q).unwrap().source(), id);
    }
    assert_eq!(
        Diagnostic::from_question("Which of my processes uses the most RAM?"),
        Some(Diagnostic::Processes {
            by: Ranking::Resident,
            limit: 1
        })
    );
    for q in [
        "Show my top -3 processes by CPU",
        "Show my top 11 processes by CPU",
        "Show my top 0 processes by RAM",
        "Show my top 3 processes by CPU and RAM",
        "How many orphaned packages do I have installed?",
        "Show my root filesystem usage /home",
        "Show my boot error and warning counts yesterday",
        "Show her hardware temperatures",
        "Explain how to show my hardware temperatures",
    ] {
        assert_eq!(Diagnostic::from_question(q), None, "{q}");
    }
}
