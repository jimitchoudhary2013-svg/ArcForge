//! Recording needs Windows. Elsewhere the page says so.

use super::{Encoding, Ended, Settings, SharedRing};
use std::collections::HashSet;
use std::path::Path;

pub const SUPPORTED: bool = false;

#[derive(Clone, Copy)]
pub struct Window;

pub fn find_window(_: &HashSet<u32>) -> Option<Window> {
    None
}

pub struct Front {
    pub window: Window,
    pub pid: u32,
    pub program: std::path::PathBuf,
}

pub fn front_window() -> Option<Front> {
    None
}

pub fn exists(_: Window) -> bool {
    false
}

pub fn fills_screen(_: Window) -> bool {
    false
}

pub fn better_window(_: Window, _: &HashSet<u32>) -> bool {
    false
}

pub fn describe_pc() -> String {
    String::new()
}

pub struct Recorder;

impl Recorder {
    pub fn start(_: Window, _: &Settings, _: SharedRing) -> Result<Self, String> {
        Err("Clips need Windows.".to_string())
    }

    pub fn encoding(&self) -> Option<Encoding> {
        None
    }

    pub fn ended(&self) -> Option<Ended> {
        None
    }
}

pub struct Hotkey;

impl Hotkey {
    pub fn register(_: &str) -> Option<Self> {
        None
    }

    pub fn shared(&self) -> bool {
        false
    }

    pub fn pressed(&mut self) -> bool {
        false
    }
}

pub fn confirm(_saved: bool) {}

pub fn local_stamp() -> String {
    format!("{}", crate::util::now_unix())
}

pub fn free_space(_: &Path) -> Option<u64> {
    None
}

pub fn recycle(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}
