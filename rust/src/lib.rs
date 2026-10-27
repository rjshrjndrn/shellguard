//! shellguard: is this shell command dangerous?
//!
//! Rules (tree-sitter-bash) decide what they can; model G scores the rest.

pub mod chain;
pub mod check;
pub mod daemon;
pub mod model;
mod shlex;
