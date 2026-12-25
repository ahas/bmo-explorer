//! The tool host's call protocol as this repository's tools speak it (the tool host's docs/api.md, 「The call
//! protocol」). It is written to that document, as each unit with tools of its own keeps its side of the
//! protocol, and depends on no code of the tool host's.
//! The answer, the call-back socket and the input shapes are bmo-app-call's.
//!
//! A tool is its name, its namespace, its input and output and its call. It is placed as a folder whose
//! manifest, `tool.toml`, the host reads for everything else and whose executable it asks over the protocol
//! standing here (`protocol`).

pub mod protocol;
mod served;
mod session;

pub use bmo_app_call::{Answer, CallError, Content, NonEmpty};
pub use served::{Served, Tool};
pub use session::{DATA_ROOT_VARIABLE, Grant, Session};
