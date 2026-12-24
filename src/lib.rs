//! The parts of resubsync that its command line and its web page share.
pub mod align;
mod container;
pub mod cues;
pub mod pairs;
pub mod speech;
mod split;
#[cfg(target_arch = "wasm32")]
mod web;
