#![cfg(target_os = "android")]

#[rustfmt::skip]
#[path = "../../target/android/gpui-mobile/src/lib.rs"]
mod upstream;

pub use upstream::*;
