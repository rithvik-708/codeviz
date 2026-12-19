//! codeviz over MCP, plus the pipeline wiring the CLI shares.

pub mod app;
pub mod export;
pub mod server;

pub use server::{CodevizServer, serve_stdio};
