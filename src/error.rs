//! Why evidence, a query or a request was refused.
use std::fmt;

/// A refused operation. Nothing was transmitted or partially returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Supplied context could not be encoded.
    Encode,
    /// The provider envelope could not be encoded.
    EncodeRequest,
    /// The mandatory part of a request exceeds [the input budget](crate::request::Budget::input_limit). A smaller request can succeed.
    OverBudget,
    /// A tool message without text content.
    MissingToolResult,
    /// A compacted observation that is not a JSON object.
    InvalidObservation,
    /// An observation whose structure alone exceeds its byte ceiling.
    ObservationOverBudget,
    /// A working view whose metadata alone exceeds its byte ceiling.
    ViewOverBudget,
    /// A working group that cannot be encoded.
    InvalidGroup,
    /// A search mode outside the supported set.
    UnknownMode,
    /// A search term outside 1–256 bytes.
    InvalidTerm,
    /// A regex that does not compile within its size limit.
    InvalidRegex,
    /// A worker answer that is not the selection schema.
    InvalidSelection,
    /// A worker answer that is insufficient, repeats a reference or names too many.
    UnusableSelection,
    /// A worker answer that names a line outside the supplied page.
    UnknownReference,
    /// A filter expression that bd-search refused.
    Filter(bd_search::QueryError),
}

impl Error {
    /// A short message for the user.
    pub const fn message(self) -> &'static str {
        match self {
            Self::Encode => "cannot encode context",
            Self::EncodeRequest => "cannot encode provider request",
            Self::OverBudget => "mandatory context exceeds budget; narrow the operation",
            Self::MissingToolResult => "missing tool result",
            Self::InvalidObservation => "expected observation object",
            Self::ObservationOverBudget => "observation structure exceeds byte budget",
            Self::ViewOverBudget => "working view metadata exceeds byte budget",
            Self::InvalidGroup => "invalid working group",
            Self::UnknownMode => "expected literal, regex, fuzzy or filter",
            Self::InvalidTerm => "provide a 1–256 byte query",
            Self::InvalidRegex => "invalid or oversized regex",
            Self::InvalidSelection => "invalid JSON selection",
            Self::UnusableSelection => "insufficient, duplicate or excessive references",
            Self::UnknownReference => "unknown line reference",
            Self::Filter(error) => error.message(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}
