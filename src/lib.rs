//! Select evidence from caller-supplied values and streams. Build bounded
//! request packets without transport, ambient host access or task mutation.
#![forbid(unsafe_code)]
#![deny(missing_docs)]
mod clean;
mod compact;
mod select;

pub use clean::{CleanStats, clean_text, clean_value, walk};
pub use compact::compact_observation;
pub use select::Focus;

pub mod context;
pub mod evidence;
pub mod scope;
pub use bd_praxis as praxis;
mod ranking;
pub mod selection;
pub mod working;

#[cfg(feature = "guides")]
pub mod skills;
