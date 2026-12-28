use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Unix epoch seconds. Clocks before 1970 are not a case worth handling.
pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Sorting/search key: lowercase, leading article stripped, punctuation folded.
/// "The Witcher 3: Wild Hunt" -> "witcher 3 wild hunt"
pub fn sort_title(title: &str) -> String {
    let lower = title.trim().to_lowercase();
    let stripped = lower
        .strip_prefix("the ")
        .or_else(|| lower.strip_prefix("a "))
        .or_else(|| lower.strip_prefix("an "))
        .unwrap_or(&lower);

    let mut out = String::with_capacity(stripped.len());
    let mut last_was_space = false;
    for ch in stripped.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_was_space = false;
        } else if !last_was_space && !out.is_empty() {
            out.push(' ');
            last_was_space = true;
        }
    }
    out.trim_end().to_string()
}

/// Turn a Windows extended-length path (`\\?\C:\...`) back into a plain one so
/// the UI and Sunshine's config never show the prefix.
pub fn pretty_path(path: &Path) -> String {
    dunce::simplified(path).to_string_lossy().into_owned()
}

/// Splits a path on both separators, because Windows accepts either and a
/// pasted path may use forward slashes. Doing it by hand rather than through
/// `std::path` also means this logic behaves identically on every host, so the
/// tests below actually exercise Windows paths.
fn path_segments(raw: &str) -> Vec<&str> {
    raw.split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .collect()
}

fn file_stem_of(file: &str) -> &str {
    match file.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => file,
    }
}

/// Title guessed from an executable path, used when the user adds a game
/// manually and leaves the title blank, and by the scanner.
///
/// Shipping/engine builds are named after the engine, not the game
/// (`...\Satisfactory\Engine\Binaries\Win64\FactoryGame-Win64-Shipping.exe`),
/// so for those we climb out of the generic folders and use the first
/// meaningful directory name instead.
pub fn title_from_exe(exe: &str) -> String {
    let segments = path_segments(exe);
    let Some(file) = segments.last() else {
        return "Untitled".to_string();
    };
    let stem = file_stem_of(file);

    if is_generic_exe_name(stem) {
        // Climb at most a few levels; beyond that we are into drive roots.
        for segment in segments.iter().rev().skip(1).take(5) {
            if !is_generic_dir_name(segment) {
                return prettify(segment);
            }
        }
    }
    // "Tiny Trains\\TinyTrains.exe": the folder is the same name, written out.
    let squeezed = |name: &str| -> String {
        name.chars()
            .filter(|ch| ch.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    if let Some(folder) = segments.iter().rev().nth(1) {
        if folder.contains(' ') && squeezed(folder) == squeezed(stem) {
            return prettify(folder);
        }
    }
    prettify(stem)
}

fn is_generic_exe_name(stem: &str) -> bool {
    let lower = stem.to_lowercase();
    lower.contains("shipping")
        || lower.contains("-win64")
        || lower.contains("-win32")
        || matches!(
            lower.as_str(),
            "game" | "start" | "launch" | "play" | "client"
        )
}

fn is_generic_dir_name(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "bin" | "bin64" | "binaries" | "win64" | "win32" | "x64" | "x86" | "game"
            | "retail" | "engine" | "common" | "steamapps" | "games" | "release"
            | "builds" | "build" | "application" | "app"
    ) || name.len() <= 2
        // Short all-caps folders are almost always internal project codenames
        // (Deep Rock Galactic ships under `FSD`), not the title.
        || (name.chars().count() <= 4 && !name.chars().any(|c| c.is_lowercase()))
}

fn prettify(raw: &str) -> String {
    let spaced = raw.replace(['_', '.'], " ").replace('-', " ");
    let mut out = String::with_capacity(spaced.len());
    for (i, word) in spaced.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        raw.to_string()
    } else {
        out
    }
}

/// Splits a launch-argument string the way a shell would, honouring double
/// quotes so that `--mod "My Mod"` stays one argument.
pub fn split_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;

    for ch in raw.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

// Used by the folder scanner in stage 2.
#[allow(dead_code)]
/// Recursive directory size, capped so a mis-added folder (C:\) can't hang the
/// UI. Returns None when the walk was truncated or the path is unreadable.
pub fn dir_size(path: &Path, max_entries: usize) -> Option<i64> {
    let mut total: i64 = 0;
    let mut seen = 0usize;
    for entry in walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        seen += 1;
        if seen > max_entries {
            return None;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                total += meta.len() as i64;
            }
        }
    }
    Some(total)
}

/// Runs `work` for every item on all cores but one, and returns the results in
/// the order of the items.
pub fn in_parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let cores = std::thread::available_parallelism().map_or(2, |cores| cores.get());
    let workers = cores.saturating_sub(1).clamp(1, items.len().max(1));
    let next = AtomicUsize::new(0);
    let mut results: Vec<(usize, R)> = std::thread::scope(|scope| {
        let running: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(index) else {
                            return done;
                        };
                        done.push((index, work(item)));
                    }
                })
            })
            .collect();
        running
            .into_iter()
            .flat_map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_results_keep_their_order() {
        let items: Vec<u64> = (0..200).collect();
        let slow_start = |item: &u64| {
            std::thread::sleep(std::time::Duration::from_micros(200 - item));
            item * 2
        };
        let doubled = in_parallel(&items, slow_start);
        assert_eq!(
            doubled,
            items.iter().map(|item| item * 2).collect::<Vec<_>>()
        );
        assert!(in_parallel(&[], |item: &u64| *item).is_empty());
    }

    #[test]
    fn split_args_handles_quotes_and_spacing() {
        assert_eq!(split_args(""), Vec::<String>::new());
        assert_eq!(
            split_args("  -windowed   -novid "),
            vec!["-windowed", "-novid"]
        );
        assert_eq!(
            split_args(r#"--mod "My Mod" -dx11"#),
            vec!["--mod", "My Mod", "-dx11"]
        );
        // An empty quoted argument is still an argument.
        assert_eq!(split_args(r#"-name """#), vec!["-name", ""]);
    }

    #[test]
    fn sort_title_strips_articles_and_punctuation() {
        assert_eq!(
            sort_title("The Witcher 3: Wild Hunt"),
            "witcher 3 wild hunt"
        );
        assert_eq!(sort_title("A Plague Tale: Requiem"), "plague tale requiem");
        assert_eq!(sort_title("DOOM (2016)"), "doom 2016");
        assert_eq!(sort_title("  Hades  "), "hades");
    }

    #[test]
    fn title_from_exe_uses_the_file_stem_for_normal_binaries() {
        assert_eq!(
            title_from_exe(r"D:\Games\Hollow Knight\hollow_knight.exe"),
            "Hollow Knight"
        );
        assert_eq!(title_from_exe(r"D:\Games\Hades\Hades.exe"), "Hades");
        assert_eq!(
            title_from_exe(r"C:\By Hand\Tiny Trains\TinyTrains.exe"),
            "Tiny Trains"
        );
        assert_eq!(title_from_exe(r"C:\My Stuff\Tetra.exe"), "Tetra");
    }

    #[test]
    fn title_from_exe_climbs_out_of_engine_folders() {
        // The binary is named after the engine target, so the game folder wins.
        assert_eq!(
            title_from_exe(
                r"D:\Games\Satisfactory\Engine\Binaries\Win64\FactoryGame-Win64-Shipping.exe"
            ),
            "Satisfactory"
        );
        assert_eq!(
            title_from_exe(
                r"C:\Program Files (x86)\Steam\steamapps\common\Deep Rock Galactic\FSD\Binaries\Win64\FSD-Win64-Shipping.exe"
            ),
            "Deep Rock Galactic"
        );
    }

    #[test]
    fn pretty_path_drops_extended_prefix() {
        let p = std::path::Path::new(r"C:\Games\thing.exe");
        assert!(!pretty_path(p).starts_with(r"\\?\"));
    }
}
