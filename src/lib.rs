mod actions;
mod config;
#[cfg(target_os = "linux")]
pub mod desktop;
pub mod mobile_storage;
mod outline;
mod templates;
#[cfg(target_os = "linux")]
mod updates;
mod vault;
mod workspace;

pub use workspace::Workspace;

#[cfg(not(target_os = "android"))]
pub const APP_ID: &str = "org.twdoor.twome";
