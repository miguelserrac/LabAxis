//! Servidor MCP de LabAxis y estado compartido con la ventana.

pub mod config;
pub mod control;
pub mod host;
pub mod hub;
pub mod paths;
pub mod server;
pub mod tools;

pub use config::McpConfig;
pub use control::Control;
pub use host::{Host, Shot};
pub use hub::{Hub, LogEntry, Request, ServerState};
pub use server::McpServer;
