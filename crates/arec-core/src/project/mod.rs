//! The project: the non-destructive edit state (SPECIFICATION.md 6, 12.7). Groups, tracks,
//! clips, markers and range envelopes, with commands that can be undone, saved in
//! `STATE_DIR/project.json`. The audio of the takes is never changed.

pub mod history;
pub mod model;
pub mod ops;
pub mod peaks;
pub mod source;
pub mod store;

#[cfg(test)]
mod tests;

pub use history::Delta;
pub use model::*;
pub use ops::{Edge, Level, Op, ProjectError, RangeOp};
pub use source::{clip_sources, ChannelSource, DirLibrary, Library};
pub use store::{InputInfo, Outcome, Store, PROJECT_FILE};
