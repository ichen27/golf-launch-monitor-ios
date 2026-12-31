//! Offline, reproducible course and report utilities.
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

pub mod cove;
#[path = "../../lead/src/impact/contact/random.rs"]
pub mod random;
pub mod unreal;
