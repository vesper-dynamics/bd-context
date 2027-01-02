//! Select evidence from caller-supplied values and streams. Build bounded
//! request packets without transport, ambient host access or task mutation.
//!
//! | Module | Purpose |
//! | --- | --- |
//! | [`request`] | Encode one bounded local, chat or external request |
//! | [`evidence`] | Scan a supplied reader for matching lines |
//! | [`selection`] | Let a worker name lines without supplying facts |
//! | [`scope`] | Refuse stale or unrelated cached observations |
//! | [`working`] | Fit ranked groups into a byte budget |
//! | `skills` | Linux task guides, with the `guides` feature |
//!
//! The root holds the cleaning functions and [`Focus`], which those modules share.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod clean;
mod compact;
mod error;
mod ranking;
mod select;

pub mod evidence;
pub mod request;
pub mod scope;
pub mod selection;
#[cfg(feature = "guides")]
pub mod skills;
pub mod working;

pub use clean::{CleanStats, clean_text, clean_value};
pub use compact::compact_observation;
pub use error::Error;
pub use select::Focus;
