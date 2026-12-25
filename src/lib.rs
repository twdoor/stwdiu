mod actions;
mod config;
#[cfg(target_os = "linux")]
pub mod desktop;
mod export;
pub(crate) mod gdd;
pub(crate) mod kanban;
pub mod mobile_storage;
pub(crate) mod moodboard;
mod outline;
mod plugins;
mod spellcheck;
mod templates;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod updates;
mod vault;
mod workspace;

pub use workspace::Workspace;

#[cfg(not(target_os = "android"))]
pub const APP_ID: &str = "org.twdoor.twome";
