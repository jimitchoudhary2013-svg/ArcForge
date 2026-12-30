//! The list of saved clips. The videos are ordinary files in a folder the
//! person chose; this list only remembers which game each came from.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Clip {
    pub id: String,
    pub path: String,
    pub name: String,
    pub game: String,
    /// Seconds since 1970.
    pub created: i64,
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
    pub size: u64,
    #[serde(default)]
    pub favourite: bool,
}

pub struct Library {
    file: PathBuf,
    clips: Vec<Clip>,
}

impl Library {
    pub fn open(file: PathBuf) -> Self {
        let clips = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|err| {
                // Keep the unreadable list rather than writing over it.
                eprintln!("the clip list could not be read: {err}");
                let _ = fs::rename(&file, file.with_extension("json.damaged"));
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        Self { file, clips }
    }

    /// The clips whose files are there now, newest first. One on a drive that
    /// is unplugged stays on the list for when it comes back.
    pub fn present(&self) -> Vec<Clip> {
        let mut clips: Vec<Clip> = self
            .clips
            .iter()
            .filter(|clip| Path::new(&clip.path).is_file())
            .cloned()
            .collect();
        clips.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.id.cmp(&a.id)));
        clips
    }

    pub fn used(&self) -> u64 {
        self.present().iter().map(|clip| clip.size).sum()
    }

    pub fn get(&self, id: &str) -> Option<&Clip> {
        self.clips.iter().find(|clip| clip.id == id)
    }

    pub fn add(&mut self, clip: Clip) -> std::io::Result<()> {
        self.clips.push(clip);
        self.save()
    }

    pub fn change(&mut self, id: &str, change: impl FnOnce(&mut Clip)) -> std::io::Result<()> {
        if let Some(clip) = self.clips.iter_mut().find(|clip| clip.id == id) {
            change(clip);
        }
        self.save()
    }

    pub fn forget(&mut self, id: &str) -> std::io::Result<()> {
        self.clips.retain(|clip| clip.id != id);
        self.save()
    }

    fn save(&self) -> std::io::Result<()> {
        let new = self.file.with_extension("json.new");
        fs::write(&new, serde_json::to_vec_pretty(&self.clips)?)?;
        fs::rename(new, &self.file)
    }
}

/// Something Windows will accept as a file name.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"\/:*?"<>|"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = words.chars().take(80).collect();
    let trimmed = short.trim_matches(|c| c == '.' || c == ' ');
    if trimmed.is_empty() {
        "Clip".to_string()
    } else {
        trimmed.to_string()
    }
}

/// `folder\name.mp4`, or with a number if that is taken.
pub fn free_path(folder: &Path, name: &str) -> PathBuf {
    let name = safe_name(name);
    let mut path = folder.join(format!("{name}.mp4"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{name} ({n}).mp4"));
        n += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_for_windows() {
        assert_eq!(
            safe_name("Half-Life 2: Episode One?"),
            "Half-Life 2 Episode One"
        );
        assert_eq!(safe_name(r"..\..\evil"), "evil");
        assert_eq!(safe_name("***"), "Clip");
    }

    #[test]
    fn the_list_survives_and_hides_missing_files() {
        let dir = std::env::temp_dir().join(format!("galideck-clips-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let video = free_path(&dir, "One");
        fs::write(&video, b"x").unwrap();
        assert_ne!(free_path(&dir, "One"), video);
        let clip = |id: &str, path: &Path| Clip {
            id: id.into(),
            path: path.to_string_lossy().into_owned(),
            name: id.into(),
            game: "G".into(),
            created: 1,
            seconds: 30.0,
            width: 1280,
            height: 720,
            size: 5,
            favourite: false,
        };
        let list = dir.join("clips.json");
        let mut library = Library::open(list.clone());
        library.add(clip("a", &video)).unwrap();
        library.add(clip("b", &dir.join("gone.mp4"))).unwrap();

        let library = Library::open(list);
        assert_eq!(library.present().len(), 1);
        assert_eq!(library.used(), 5);
        assert!(library.get("b").is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}
