//! Shared code for `hala.exe` (console) and `HalaBrowser.exe` (double-click launcher).

pub mod args;
pub mod capture;
pub mod classic;
pub mod config;
pub mod engine;
pub mod hosts;
pub mod launch;
pub mod layout;
pub mod measure;
pub mod package;
pub mod page;
pub mod prove;
pub mod redact;
pub mod snapshot;
pub mod util;
pub mod win;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const FIREFOX_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:162.0) Gecko/20100101 Firefox/162.0";
