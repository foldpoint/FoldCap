#[cfg(any(target_os = "macos", target_os = "windows"))]
pub mod app;
pub mod core;
pub mod mcp;
pub mod platform;
pub mod ui;
