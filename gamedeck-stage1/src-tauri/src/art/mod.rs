//! Cover art. Whatever a picture comes from, ARCFORGE keeps its own copy,
//! decoded and saved again at a sensible size, so the library stays fast and
//! does not break when a launcher tidies up its cache.

#[cfg(windows)]
mod icon;

use image::imageops::FilterType;
use image::{DynamicImage, ImageReader, Limits, Rgb, RgbImage};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

const MAX_DOWNLOAD: usize = 12 * 1024 * 1024;

/// Where launchers keep their own artwork. Nothing else is ever contacted.
const PICTURE_HOSTS: &[&str] = &["steamstatic.com", "epicgames.com", "unrealengine.com"];

static HOME: OnceLock<PathBuf> = OnceLock::new();

/// Call once at startup, before anything else here.
pub fn set_home(app_data: &Path) -> std::io::Result<()> {
    for folder in ["covers", "heroes", "icons", "sunshine"] {
        std::fs::create_dir_all(app_data.join(folder))?;
    }
    let _ = HOME.set(app_data.to_path_buf());
    Ok(())
}

fn home() -> Result<&'static Path, String> {
    HOME.get()
        .map(PathBuf::as_path)
        .ok_or_else(|| "ARCFORGE's own folder is not ready yet.".to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Cover,
    Hero,
}

impl Kind {
    fn folder(self) -> &'static str {
        match self {
            Kind::Cover => "covers",
            Kind::Hero => "heroes",
        }
    }

    /// Twice the size they are shown at, for high-resolution screens.
    fn largest(self) -> (u32, u32) {
        match self {
            Kind::Cover => (600, 900),
            Kind::Hero => (1920, 1080),
        }
    }
}

/// Saves a picture and returns the path of ARCFORGE's copy.
pub fn save(kind: Kind, bytes: &[u8]) -> Result<PathBuf, String> {
    let folder = home()?.join(kind.folder());
    save_in(&folder, kind, bytes)
}

fn save_in(folder: &Path, kind: Kind, bytes: &[u8]) -> Result<PathBuf, String> {
    let picture = decode(bytes)?;
    let (width, height) = kind.largest();
    let picture = if picture.width() > width || picture.height() > height {
        picture.resize(width, height, FilterType::Lanczos3)
    } else {
        picture
    };

    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88)
        .encode_image(&flatten(&picture))
        .map_err(|err| format!("That picture could not be saved: {err}"))?;
    // Named after its contents: a changed picture is a new file, so the window
    // never shows an old one from its cache. The name also carries the
    // picture's main colour, which the window uses while it loads and to tint
    // the controls next to it.
    let [red, green, blue] = main_colour(&picture);
    let path = folder.join(format!(
        "{}-{red:02x}{green:02x}{blue:02x}.jpg",
        fingerprint(&jpeg)
    ));
    if !path.is_file() {
        write_whole(&path, &jpeg)
            .map_err(|err| format!("That picture could not be saved: {err}"))?;
    }
    Ok(path)
}

fn decode(bytes: &[u8]) -> Result<DynamicImage, String> {
    let unreadable = "That file is not a picture ARCFORGE can read. Use a JPG, PNG or WebP.";
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| unreadable.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_000);
    limits.max_image_height = Some(16_000);
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|_| unreadable.to_string())
}

/// The middle of a picture as a small square JPEG, for a profile.
pub fn square(bytes: &[u8], size: u32) -> Result<Vec<u8>, String> {
    let picture = decode(bytes)?;
    let small = size.min(picture.width()).min(picture.height()).max(1);
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88)
        .encode_image(&flatten(&picture.resize_to_fill(
            small,
            small,
            FilterType::Lanczos3,
        )))
        .map_err(|err| format!("That picture could not be saved: {err}"))?;
    Ok(jpeg)
}

/// JPEG has no transparency, so see-through parts go on a dark background.
fn flatten(picture: &DynamicImage) -> RgbImage {
    if !picture.color().has_alpha() {
        return picture.to_rgb8();
    }
    let source = picture.to_rgba8();
    RgbImage::from_fn(source.width(), source.height(), |x, y| {
        let [r, g, b, a] = source.get_pixel(x, y).0;
        let mix = |front: u8, back: u8| {
            ((u32::from(front) * u32::from(a) + u32::from(back) * (255 - u32::from(a))) / 255) as u8
        };
        Rgb([mix(r, 24), mix(g, 28), mix(b, 38)])
    })
}

/// The colour a person would name first: the strongest one, not the average,
/// which is nearly always a muddy brown.
fn main_colour(picture: &DynamicImage) -> [u8; 3] {
    const HUES: usize = 24;
    let small = flatten(&picture.resize_exact(48, 48, FilterType::Triangle));
    let mut hues = [(0.0f64, [0.0f64; 3]); HUES];
    let mut plain = [0.0f64; 3];
    for pixel in small.pixels() {
        let [r, g, b] = pixel.0.map(f64::from);
        for (sum, channel) in plain.iter_mut().zip([r, g, b]) {
            *sum += channel;
        }
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let spread = high - low;
        if spread < 24.0 {
            continue;
        }
        let hue = if high == r {
            ((g - b) / spread).rem_euclid(6.0)
        } else if high == g {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        };
        // Strong and bright counts most; near-black does not count at all.
        let weight = (spread / high).powi(2) * (high / 255.0);
        let (total, sums) = &mut hues[(hue / 6.0 * HUES as f64) as usize % HUES];
        *total += weight;
        for (sum, channel) in sums.iter_mut().zip([r, g, b]) {
            *sum += channel * weight;
        }
    }
    let (total, sums) = hues
        .into_iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or_default();
    if total > 20.0 {
        sums.map(|sum| (sum / total).round() as u8)
    } else {
        plain.map(|sum| (sum / f64::from(small.width() * small.height())).round() as u8)
    }
}

fn fingerprint(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Never leaves half a file behind if the PC loses power.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // Two games can share a picture and be saved at the same time.
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let part = path.with_extension(format!("part{}", COUNT.fetch_add(1, Ordering::Relaxed)));
    let saved = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, path));
    if saved.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    saved
}

/// Reads a picture the user picked or dropped, or one from a launcher's cache.
pub fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    const LARGEST: u64 = 64 * 1024 * 1024;
    let size = std::fs::metadata(path)
        .map_err(|_| format!("{} could not be read.", path.display()))?
        .len();
    if size > LARGEST {
        return Err("That picture is larger than 64 MB. Pick a smaller one.".to_string());
    }
    std::fs::read(path).map_err(|err| format!("{} could not be read: {err}", path.display()))
}

pub fn web_client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("ARCFORGE/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()
}

fn is_known_host(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // A user name or port in the address is never needed for artwork.
    !host.contains(['@', ':'])
        && PICTURE_HOSTS.iter().any(|known| {
            host == *known
                || host
                    .strip_suffix(known)
                    .is_some_and(|start| start.ends_with('.'))
        })
}

/// Fetches artwork from the launcher's own picture server.
pub async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    if !is_known_host(url) {
        return Err(format!("{url} is not a launcher's picture server"));
    }
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|err| err.to_string())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|err| err.to_string())? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_DOWNLOAD {
            return Err(format!("{url} is too large"));
        }
    }
    Ok(bytes)
}

// ---------------------------------------------------------------- icons

fn icon_path(name: &str) -> Option<PathBuf> {
    Some(home().ok()?.join("icons").join(format!("{name}.png")))
}

pub fn game_icon(game_id: i64) -> Option<PathBuf> {
    icon_path(&format!("game-{game_id}")).filter(|path| path.is_file())
}

pub fn launcher_icon(store: &str) -> Option<PathBuf> {
    icon_path(&format!("launcher-{store}")).filter(|path| path.is_file())
}

/// Saves the icon Windows shows for a program. Quietly does nothing if there
/// is none.
pub fn save_game_icon(game_id: i64, exe: &Path) -> bool {
    save_icon(&format!("game-{game_id}"), exe)
}

pub fn save_launcher_icon(store: &str, exe: &Path) -> bool {
    save_icon(&format!("launcher-{store}"), exe)
}

#[cfg(windows)]
fn save_icon(name: &str, exe: &Path) -> bool {
    let Some(path) = icon_path(name) else {
        return false;
    };
    icon::of_program(exe).is_some_and(|icon| {
        let mut png = Cursor::new(Vec::new());
        icon.write_to(&mut png, image::ImageFormat::Png).is_ok()
            && write_whole(&path, png.get_ref()).is_ok()
    })
}

#[cfg(not(windows))]
fn save_icon(_name: &str, _exe: &Path) -> bool {
    false
}

// ------------------------------------------------------------- sunshine

/// Sunshine and Moonlight only show PNG files, at 600 by 800. Made once per
/// picture: the name says what it was made from.
pub fn sunshine_picture(game_id: i64, title: &str, cover: Option<&Path>) -> Option<PathBuf> {
    const WIDTH: u32 = 600;
    const HEIGHT: u32 = 800;
    let icon = game_icon(game_id);
    let source = match cover {
        Some(cover) => cover.to_string_lossy().into_owned(),
        None => format!("{title}\n{}", icon.is_some()),
    };
    let path = home()
        .ok()?
        .join("sunshine")
        .join(format!("{}.png", fingerprint(source.as_bytes())));
    if path.is_file() {
        return Some(path);
    }
    let cover = cover
        .and_then(|path| read_file(path).ok())
        .and_then(|raw| decode(&raw).ok());
    let picture = match cover {
        Some(cover) => flatten(&cover.resize_to_fill(WIDTH, HEIGHT, FilterType::Lanczos3)),
        None => plain_cover(title, icon.as_deref(), WIDTH, HEIGHT),
    };
    let mut png = Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).ok()?;
    write_whole(&path, png.get_ref()).ok()?;
    Some(path)
}

/// For games without a cover: the game's icon on its own colour.
fn plain_cover(title: &str, icon: Option<&Path>, width: u32, height: u32) -> RgbImage {
    let hue = f64::from(
        title
            .encode_utf16()
            .fold(0u32, |hash, unit| (hash * 31 + u32::from(unit)) % 360_000)
            % 360,
    );
    let (top, bottom) = (hsl(hue, 0.42, 0.34), hsl((hue + 40.0) % 360.0, 0.48, 0.13));
    let mut canvas = RgbImage::from_fn(width, height, |_, y| {
        let share = f64::from(y) / f64::from(height);
        Rgb(std::array::from_fn(|channel| {
            (top[channel] * (1.0 - share) + bottom[channel] * share) as u8
        }))
    });
    let icon = icon
        .and_then(|path| read_file(path).ok())
        .and_then(|raw| decode(&raw).ok())
        .map(|icon| icon.resize(256, 256, FilterType::Lanczos3).to_rgba8());
    if let Some(icon) = icon {
        let left = (width - icon.width()) / 2;
        let top = (height - icon.height()) / 2;
        for (x, y, pixel) in icon.enumerate_pixels() {
            let alpha = u32::from(pixel[3]);
            let under = canvas.get_pixel_mut(left + x, top + y);
            for channel in 0..3 {
                under[channel] = ((u32::from(pixel[channel]) * alpha
                    + u32::from(under[channel]) * (255 - alpha))
                    / 255) as u8;
            }
        }
    }
    canvas
}

fn hsl(hue: f64, saturation: f64, lightness: f64) -> [f64; 3] {
    let reach = saturation * lightness.min(1.0 - lightness);
    [0.0, 8.0, 4.0].map(|offset| {
        let step = (offset + hue / 30.0) % 12.0;
        (lightness - reach * (step - 3.0).min(9.0 - step).clamp(-1.0, 1.0)) * 255.0
    })
}

/// Deletes our own copies that nothing uses any more.
pub fn tidy(kind: Kind, used: &[String]) {
    const A_DAY: Duration = Duration::from_secs(24 * 3600);
    let Ok(folder) = home().map(|home| home.join(kind.folder())) else {
        return;
    };
    let used: std::collections::HashSet<String> = used
        .iter()
        .filter_map(|path| Path::new(path).file_name())
        .map(|name| name.to_string_lossy().to_lowercase())
        .collect();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let ours = name.strip_suffix(".jpg").is_some_and(|stem| {
            stem.len() == 31 && stem.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-')
        });
        // Recent ones may belong to something that is being saved right now.
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|when| when.elapsed().ok())
            .is_some_and(|age| age > A_DAY);
        if ours && old && !used.contains(&name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::fake::FakePc;

    fn png(width: u32, height: u32, pixel: [u8; 4]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(width, height, image::Rgba(pixel))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn covers_are_shrunk_and_named_after_their_contents() {
        let fake = FakePc::new();
        let first = save_in(
            &fake.root,
            Kind::Cover,
            &png(1200, 1800, [200, 30, 30, 255]),
        )
        .unwrap();
        let again = save_in(
            &fake.root,
            Kind::Cover,
            &png(1200, 1800, [200, 30, 30, 255]),
        )
        .unwrap();
        let other = save_in(
            &fake.root,
            Kind::Cover,
            &png(1200, 1800, [30, 200, 30, 255]),
        )
        .unwrap();
        assert_eq!(first, again);
        assert_ne!(first, other);
        assert_eq!(image::image_dimensions(&first).unwrap(), (600, 900));
        // Small ones are not blown up.
        let small = save_in(&fake.root, Kind::Cover, &png(40, 60, [1, 2, 3, 255])).unwrap();
        assert_eq!(image::image_dimensions(small).unwrap(), (40, 60));
    }

    #[test]
    fn a_cover_carries_its_strongest_colour() {
        // Mostly dark grey, with a red logo.
        let mut picture = RgbImage::from_pixel(60, 90, Rgb([40, 40, 44]));
        for (x, y) in (20..40).flat_map(|x| (30..60).map(move |y| (x, y))) {
            picture.put_pixel(x, y, Rgb([210, 30, 36]));
        }
        let [r, g, b] = main_colour(&DynamicImage::ImageRgb8(picture));
        assert!(r > 150 && g < 90 && b < 90, "{r} {g} {b}");
        // Nothing colourful in it at all.
        let grey = RgbImage::from_pixel(60, 90, Rgb([90, 90, 92]));
        assert_eq!(main_colour(&DynamicImage::ImageRgb8(grey)), [90, 90, 92]);

        let fake = FakePc::new();
        let path = save_in(&fake.root, Kind::Cover, &png(60, 90, [20, 90, 200, 255])).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.ends_with("-145ac8.jpg"), "{name}");
        assert_eq!(name.len(), 35);
    }

    #[test]
    fn transparent_parts_become_dark_not_random() {
        let fake = FakePc::new();
        let path = save_in(&fake.root, Kind::Cover, &png(16, 16, [255, 255, 255, 0])).unwrap();
        let pixel = image::open(path).unwrap().to_rgb8().get_pixel(8, 8).0;
        assert!(pixel.iter().all(|channel| *channel < 60), "{pixel:?}");
    }

    #[test]
    fn things_that_are_not_pictures_are_refused_politely() {
        let fake = FakePc::new();
        for bytes in [
            &b""[..],
            b"MZ this is a program",
            &png(16, 16, [0; 4])[..40],
        ] {
            let message = save_in(&fake.root, Kind::Cover, bytes).unwrap_err();
            assert!(message.contains("not a picture"), "{message}");
        }
    }

    #[test]
    fn only_launchers_picture_servers_are_contacted() {
        for url in [
            "https://shared.cloudflare.steamstatic.com/a.jpg",
            "https://cdn1.epicgames.com/x/y.jpg",
            "https://cdn2.unrealengine.com/a.jpg?b=c",
        ] {
            assert!(is_known_host(url), "{url}");
        }
        for url in [
            "http://cdn1.epicgames.com/a.jpg",
            "https://epicgames.com.evil.example/a.jpg",
            "https://notepicgames.com/a.jpg",
            "https://cdn1.epicgames.com@evil.example/a.jpg",
            "https://localhost/a.jpg",
            "file:///C:/Windows/win.ini",
        ] {
            assert!(!is_known_host(url), "{url}");
        }
    }

    #[test]
    fn colours_are_in_range() {
        for hue in 0..360 {
            for channel in hsl(f64::from(hue), 0.5, 0.4) {
                assert!((0.0..=255.0).contains(&channel));
            }
        }
        let [red, green, _] = hsl(0.0, 1.0, 0.5);
        assert!(red > 254.0 && green < 1.0);
    }
}
