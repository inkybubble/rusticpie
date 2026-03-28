//! Sends prompts to a local LLM server, such as LM Studio, and manages its
//! models. No dependencies.
//!
//! The modules in reading order. Each one uses only the ones above it.
//!
//! - [`error`]: the error type
//! - [`json`]: a JSON value with a printer and a parser
//! - `http.rs`: sends one HTTP request. Private: only the client uses it
//! - [`client`]: sends a prompt and returns the reply, and lists and loads models
//!
//! `examples/chat.rs` shows them working together.

pub mod client;
pub mod error;
mod http;
pub mod json;

pub use client::{Client, Reply, Stats};
pub use error::Error;
pub use json::Json;
