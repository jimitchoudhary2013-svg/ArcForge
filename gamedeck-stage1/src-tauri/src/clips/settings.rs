use serde::{Deserialize, Serialize};

pub const LENGTHS: [u32; 4] = [15, 30, 60, 120];
/// The first is the usual one: no F key, which many laptops hide behind Fn,
/// and not Alt+F10, which NVIDIA's own recorder uses.
pub const HOTKEYS: [&str; 6] = ["Alt+C", "Alt+F10", "Alt+F9", "Alt+F8", "Ctrl+Shift+S", "F8"];
const REVISION: u32 = 2;
const GB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Nothing is recorded until the person turns this on.
    pub on: bool,
    pub seconds: u32,
    /// The height of the video, or 0 to keep the screen's.
    pub height: u32,
    pub fps: u32,
    pub sound: bool,
    pub hotkey: String,
    /// How much room clips may take, in gigabytes.
    pub limit_gb: u32,
    /// Empty for the usual place, inside Videos.
    pub folder: String,
    /// Which version of Clips saved this. Missing from the first one.
    #[serde(default)]
    pub revision: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            on: false,
            seconds: 30,
            height: 1080,
            fps: 60,
            sound: true,
            hotkey: HOTKEYS[0].to_string(),
            limit_gb: 10,
            folder: String::new(),
            revision: REVISION,
        }
    }
}

impl Settings {
    /// The first version's usual key was the one NVIDIA takes. Whoever still
    /// has it gets the new one, once; choosing it again is respected.
    pub fn brought_up_to_date(mut self) -> Self {
        if self.revision < REVISION {
            if self.hotkey == "Alt+F10" {
                self.hotkey = HOTKEYS[0].to_string();
            }
            self.revision = REVISION;
        }
        self
    }

    pub fn check(&self) -> Result<(), &'static str> {
        if !LENGTHS.contains(&self.seconds) {
            return Err("Choose 15, 30, 60 or 120 seconds.");
        }
        if ![0, 720, 1080, 1440].contains(&self.height) || ![30, 60].contains(&self.fps) {
            return Err("Radium can't record at that quality.");
        }
        if !HOTKEYS.contains(&self.hotkey.as_str()) {
            return Err("Radium can't use that key.");
        }
        if !(1..=2000).contains(&self.limit_gb) {
            return Err("Choose between 1 and 2000 GB for clips.");
        }
        Ok(())
    }

    pub fn limit(&self) -> u64 {
        u64::from(self.limit_gb) * GB
    }
}

/// The picture's size for a screen of this size: never larger than the screen,
/// no taller than asked, and even numbers as video needs.
pub fn output_size(source: (u32, u32), height: u32) -> (u32, u32) {
    let (w, h) = (source.0.max(2), source.1.max(2));
    let tallest = if height == 0 { 2160 } else { height };
    let widest = tallest * 16 / 9;
    // Fit inside 16:9 of the chosen height, keeping the shape of the game.
    let scale = (f64::from(widest) / f64::from(w))
        .min(f64::from(tallest) / f64::from(h))
        .min(1.0);
    let even = |n: u32| (((f64::from(n) * scale).round() as u32) / 2 * 2).max(128);
    (even(w), even(h))
}

/// Bits per second that keep a game looking clean at this size.
pub fn bitrate(width: u32, height: u32, fps: u32) -> u32 {
    let per_second = u64::from(width) * u64::from(height) * u64::from(fps);
    (per_second * 13 / 100).clamp(3_000_000, 50_000_000) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_until_asked() {
        assert!(!Settings::default().on);
        assert_eq!(Settings::default().check(), Ok(()));
    }

    #[test]
    fn the_old_usual_key_is_replaced_once() {
        let old: Settings = serde_json::from_str(r#"{"on":true,"hotkey":"Alt+F10"}"#).unwrap();
        let now = old.brought_up_to_date();
        assert_eq!((now.hotkey.as_str(), now.on), ("Alt+C", true));
        let chosen = Settings {
            hotkey: "Alt+F10".into(),
            ..now
        };
        assert_eq!(chosen.brought_up_to_date().hotkey, "Alt+F10");
        let other: Settings = serde_json::from_str(r#"{"hotkey":"F8"}"#).unwrap();
        assert_eq!(other.brought_up_to_date().hotkey, "F8");
    }

    #[test]
    fn size_follows_the_screen_without_growing_it() {
        assert_eq!(output_size((2560, 1440), 1080), (1920, 1080));
        assert_eq!(output_size((3440, 1440), 1080), (1920, 804));
        assert_eq!(output_size((1280, 720), 1080), (1280, 720));
        assert_eq!(output_size((1919, 1079), 0), (1918, 1078));
    }
}
