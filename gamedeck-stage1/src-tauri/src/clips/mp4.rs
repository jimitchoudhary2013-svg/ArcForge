//! Writes H.264 and AAC that are already compressed into an MP4 file. Nothing
//! is re-encoded, so saving a clip costs the game next to nothing.

use super::buffer::{Frame, Sound, SECOND};
use std::io::{self, Write};

pub struct Video {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Parameter sets from the encoder, if it gives them apart from the pictures.
    pub header: Vec<u8>,
}

pub struct Audio {
    pub rate: u32,
    pub channels: u16,
}

/// Samples in one AAC frame.
pub const AAC_SAMPLES: u32 = 1024;
const VIDEO_SCALE: u32 = 90_000;
const MOVIE_SCALE: u32 = 1_000;

/// The pieces between Annex B start codes.
fn units(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let ends: Vec<usize> = starts
        .iter()
        .skip(1)
        .map(|next| next - 3)
        .chain([data.len()])
        .collect();
    starts.into_iter().zip(ends).filter_map(move |(from, to)| {
        // The zero of a four-byte start code belongs to the code, not the unit.
        let mut to = to;
        while to > from && data[to - 1] == 0 {
            to -= 1;
        }
        (to > from).then(|| &data[from..to])
    })
}

const SPS: u8 = 7;
const PPS: u8 = 8;
/// Marks between pictures that MP4 does not want.
const DELIMITER: u8 = 9;

/// The same picture with each piece preceded by its length, as MP4 stores it.
fn sample(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 8);
    for unit in units(data) {
        if matches!(unit[0] & 0x1f, SPS | PPS | DELIMITER) {
            continue;
        }
        out.extend((unit.len() as u32).to_be_bytes());
        out.extend_from_slice(unit);
    }
    out
}

fn parameter_sets<'a>(header: &'a [u8], frames: &'a [Frame]) -> Option<(&'a [u8], &'a [u8])> {
    let (mut sps, mut pps) = (None, None);
    let sources = [header]
        .into_iter()
        .chain(frames.iter().map(|f| &f.data[..]));
    for source in sources {
        for unit in units(source) {
            match unit[0] & 0x1f {
                SPS => sps = sps.or(Some(unit)),
                PPS => pps = pps.or(Some(unit)),
                _ => {}
            }
        }
        if let (Some(sps), Some(pps)) = (sps, pps) {
            return (sps.len() >= 4).then_some((sps, pps));
        }
    }
    None
}

fn boxed(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let size = 8 + parts.iter().map(|part| part.len()).sum::<usize>();
    let mut out = Vec::with_capacity(size);
    out.extend((size as u32).to_be_bytes());
    out.extend_from_slice(name);
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}

/// A box that starts with a version and flags.
fn full(name: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let head = (u32::from(version) << 24 | flags).to_be_bytes();
    boxed(name, &[&head, body])
}

fn words(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_be_bytes())
        .collect()
}

const MATRIX: [u32; 9] = [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000];

struct Track {
    id: u32,
    handler: &'static [u8; 4],
    scale: u32,
    /// How long each sample lasts, in `scale` units.
    durations: Vec<u32>,
    /// When each is shown relative to when it is read, if that is ever not now.
    shifts: Vec<i32>,
    sizes: Vec<u32>,
    /// Numbers of the key samples, from one. Empty means every one is.
    keys: Vec<u32>,
    description: Vec<u8>,
    /// Silence before the track starts, in movie units.
    delay: u32,
    size: (u32, u32),
    offset: u32,
}

impl Track {
    fn length(&self) -> u64 {
        self.durations.iter().map(|&d| u64::from(d)).sum()
    }

    fn movie_length(&self) -> u32 {
        (self.length() * u64::from(MOVIE_SCALE) / u64::from(self.scale)) as u32
    }

    fn build(&self) -> Vec<u8> {
        let video = self.handler == b"vide";
        let count = self.sizes.len() as u32;

        let mut tkhd = words(&[0, 0, self.id, 0, self.delay + self.movie_length(), 0, 0]);
        tkhd.extend([0, 0, 0, 0]);
        tkhd.extend(if video { [0u8, 0] } else { [1, 0] });
        tkhd.extend([0, 0]);
        tkhd.extend(words(&MATRIX));
        tkhd.extend(words(&[self.size.0 << 16, self.size.1 << 16]));

        let mut edits = Vec::new();
        if self.delay > 0 {
            let mut body = words(&[2, self.delay, u32::MAX]);
            body.extend([0, 1, 0, 0]);
            body.extend(words(&[self.movie_length(), 0]));
            body.extend([0, 1, 0, 0]);
            edits = boxed(b"edts", &[&full(b"elst", 0, 0, &body)]);
        }

        let mut mdhd = words(&[0, 0, self.scale, self.length() as u32]);
        mdhd.extend([0x55, 0xc4, 0, 0]);
        let mut hdlr = words(&[0]);
        hdlr.extend_from_slice(self.handler);
        hdlr.extend([0; 13]);

        let media_header = if video {
            full(b"vmhd", 0, 1, &[0; 8])
        } else {
            full(b"smhd", 0, 0, &[0; 4])
        };
        let url = full(b"url ", 0, 1, &[]);
        let dinf = boxed(
            b"dinf",
            &[&full(b"dref", 0, 0, &[&words(&[1])[..], &url].concat())],
        );

        let mut tables = vec![full(
            b"stsd",
            0,
            0,
            &[&words(&[1])[..], &self.description].concat(),
        )];

        let mut runs: Vec<(u32, u32)> = Vec::new();
        for &duration in &self.durations {
            match runs.last_mut() {
                Some((n, d)) if *d == duration => *n += 1,
                _ => runs.push((1, duration)),
            }
        }
        let mut stts = words(&[runs.len() as u32]);
        stts.extend(runs.iter().flat_map(|&(n, d)| words(&[n, d])));
        tables.push(full(b"stts", 0, 0, &stts));

        if self.shifts.iter().any(|&shift| shift != 0) {
            let mut ctts = words(&[count]);
            ctts.extend(self.shifts.iter().flat_map(|&s| words(&[1, s as u32])));
            tables.push(full(b"ctts", 1, 0, &ctts));
        }
        if !self.keys.is_empty() {
            let mut stss = words(&[self.keys.len() as u32]);
            stss.extend(words(&self.keys));
            tables.push(full(b"stss", 0, 0, &stss));
        }
        // One chunk holds the whole track.
        tables.push(full(b"stsc", 0, 0, &words(&[1, 1, count, 1])));
        let mut stsz = words(&[0, count]);
        stsz.extend(words(&self.sizes));
        tables.push(full(b"stsz", 0, 0, &stsz));
        tables.push(full(b"stco", 0, 0, &words(&[1, self.offset])));

        let stbl = boxed(b"stbl", &[&tables.concat()]);
        let minf = boxed(b"minf", &[&media_header, &dinf, &stbl]);
        let mdia = boxed(
            b"mdia",
            &[
                &full(b"mdhd", 0, 0, &mdhd),
                &full(b"hdlr", 0, 0, &hdlr),
                &minf,
            ],
        );
        boxed(b"trak", &[&full(b"tkhd", 0, 3, &tkhd), &edits, &mdia])
    }
}

fn video_track(video: &Video, frames: &[Frame]) -> io::Result<(Track, Vec<Vec<u8>>)> {
    let (sps, pps) = parameter_sets(&video.header, frames)
        .ok_or_else(|| io::Error::other("the encoder did not describe its video"))?;

    let mut avcc = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    avcc.extend((sps.len() as u16).to_be_bytes());
    avcc.extend_from_slice(sps);
    avcc.push(1);
    avcc.extend((pps.len() as u16).to_be_bytes());
    avcc.extend_from_slice(pps);

    let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1];
    entry.extend([0; 16]);
    entry.extend((video.width as u16).to_be_bytes());
    entry.extend((video.height as u16).to_be_bytes());
    entry.extend(words(&[0x48_0000, 0x48_0000, 0]));
    entry.extend([0, 1]);
    entry.extend([0; 32]);
    entry.extend([0, 0x18, 0xff, 0xff]);
    entry.extend(boxed(b"avcC", &[&avcc]));

    // Pictures are read in the order they arrived and shown in time order.
    let start = frames.iter().map(|f| f.time).min().unwrap_or(0);
    let ticks = |time: i64| ((time - start) * i64::from(VIDEO_SCALE) + SECOND / 2) / SECOND;
    let shown: Vec<i64> = frames.iter().map(|f| ticks(f.time)).collect();
    let mut read = shown.clone();
    read.sort_unstable();
    let usual = VIDEO_SCALE / video.fps.max(1);
    let durations = (0..read.len())
        .map(|i| match read.get(i + 1) {
            Some(next) => (next - read[i]).max(1) as u32,
            None => usual,
        })
        .collect();
    let shifts = shown
        .iter()
        .zip(&read)
        .map(|(s, r)| (s - r) as i32)
        .collect();

    let samples: Vec<Vec<u8>> = frames.iter().map(|f| sample(&f.data)).collect();
    let track = Track {
        id: 1,
        handler: b"vide",
        scale: VIDEO_SCALE,
        durations,
        shifts,
        sizes: samples.iter().map(|s| s.len() as u32).collect(),
        keys: frames
            .iter()
            .enumerate()
            .filter(|(_, f)| f.key)
            .map(|(i, _)| i as u32 + 1)
            .collect(),
        description: boxed(b"avc1", &[&entry]),
        delay: 0,
        size: (video.width, video.height),
        offset: 0,
    };
    Ok((track, samples))
}

/// MPEG-4 descriptors are a tag, a length and that many bytes.
fn descriptor(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![tag, body.len() as u8];
    out.extend_from_slice(body);
    out
}

fn audio_track(audio: &Audio, sounds: &[Sound], video_start: i64) -> Track {
    const RATES: [u32; 12] = [
        96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000,
    ];
    let rate_index = RATES.iter().position(|&r| r == audio.rate).unwrap_or(3) as u16;
    // AAC low complexity, the sample rate and the number of channels.
    let config = (2u16 << 11 | rate_index << 7 | audio.channels << 3).to_be_bytes();

    let mut decoder = vec![0x40, 0x15, 0, 0, 0];
    decoder.extend(words(&[192_000, 160_000]));
    decoder.extend(descriptor(5, &config));
    let mut es = vec![0, 2, 0];
    es.extend(descriptor(4, &decoder));
    es.extend(descriptor(6, &[2]));

    let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1];
    entry.extend([0; 8]);
    entry.extend(audio.channels.to_be_bytes());
    entry.extend([0, 16, 0, 0, 0, 0]);
    entry.extend((audio.rate << 16).to_be_bytes());
    entry.extend(full(b"esds", 0, 0, &descriptor(3, &es)));

    let gap = sounds.first().map_or(0, |s| (s.time - video_start).max(0));
    Track {
        id: 2,
        handler: b"soun",
        scale: audio.rate,
        durations: vec![AAC_SAMPLES; sounds.len()],
        shifts: Vec::new(),
        sizes: sounds.iter().map(|s| s.data.len() as u32).collect(),
        keys: Vec::new(),
        description: boxed(b"mp4a", &[&entry]),
        delay: (gap * i64::from(MOVIE_SCALE) / SECOND) as u32,
        size: (0, 0),
        offset: 0,
    }
}

fn movie(tracks: &[Track]) -> Vec<u8> {
    let length = tracks
        .iter()
        .map(|t| t.delay + t.movie_length())
        .max()
        .unwrap_or(0);
    let mut mvhd = words(&[0, 0, MOVIE_SCALE, length, 0x1_0000]);
    mvhd.extend([1, 0, 0, 0]);
    mvhd.extend(words(&[0, 0]));
    mvhd.extend(words(&MATRIX));
    mvhd.extend(words(&[0, 0, 0, 0, 0, 0, tracks.len() as u32 + 1]));
    let traks: Vec<u8> = tracks.iter().flat_map(Track::build).collect();
    boxed(b"moov", &[&full(b"mvhd", 0, 0, &mvhd), &traks])
}

/// How long the written clip lasts, in seconds.
pub fn length_of(frames: &[Frame], fps: u32) -> f64 {
    match (frames.first(), frames.last()) {
        (Some(first), Some(last)) => {
            (last.time - first.time) as f64 / SECOND as f64 + 1.0 / f64::from(fps.max(1))
        }
        _ => 0.0,
    }
}

pub fn write(
    out: &mut impl Write,
    video: &Video,
    frames: &[Frame],
    audio: Option<&Audio>,
    sounds: &[Sound],
) -> io::Result<()> {
    if frames.is_empty() {
        return Err(io::Error::other("there is nothing to save yet"));
    }
    let (picture, samples) = video_track(video, frames)?;
    let mut tracks = vec![picture];
    if let Some(audio) = audio.filter(|_| !sounds.is_empty()) {
        tracks.push(audio_track(audio, sounds, frames[0].time));
    }

    let ftyp = boxed(b"ftyp", &[b"isom", &words(&[512]), b"isomiso2avc1mp41"]);
    // The index goes first so a player can start at once. Its size does not
    // depend on the offsets in it, so build it once to measure it.
    let start = ftyp.len() + movie(&tracks).len() + 8;
    let video_bytes: usize = samples.iter().map(Vec::len).sum();
    let sound_bytes: usize = tracks
        .get(1)
        .map_or(0, |_| sounds.iter().map(|s| s.data.len()).sum());
    let total = start + video_bytes + sound_bytes;
    if total > u32::MAX as usize {
        return Err(io::Error::other("the clip is too large for one file"));
    }
    tracks[0].offset = start as u32;
    if let Some(track) = tracks.get_mut(1) {
        track.offset = (start + video_bytes) as u32;
    }

    out.write_all(&ftyp)?;
    out.write_all(&movie(&tracks))?;
    out.write_all(&((video_bytes + sound_bytes + 8) as u32).to_be_bytes())?;
    out.write_all(b"mdat")?;
    for sample in &samples {
        out.write_all(sample)?;
    }
    if tracks.len() > 1 {
        for sound in sounds {
            out.write_all(&sound.data)?;
        }
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_at_both_kinds_of_start_code() {
        let data = [
            0, 0, 0, 1, 0x67, 9, 0, 0, 1, 0x68, 8, 0, 0, 0, 1, 0x65, 7, 6,
        ];
        let found: Vec<&[u8]> = units(&data).collect();
        assert_eq!(found, [&[0x67, 9][..], &[0x68, 8], &[0x65, 7, 6]]);
        assert_eq!(sample(&data), [0, 0, 0, 3, 0x65, 7, 6]);
    }

    fn run(program: &str, args: &[&str]) -> Option<Vec<u8>> {
        let out = std::process::Command::new(program)
            .args(args)
            .output()
            .ok()?;
        out.status.success().then_some(out.stdout)
    }

    /// Takes video and sound made by FFmpeg, writes them with this code and
    /// has FFmpeg read the result. Skipped where FFmpeg is not installed.
    #[test]
    fn a_player_can_read_what_is_written() {
        if run("ffmpeg", &["-version"]).is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("galideck-mp4-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
        run(
            "ffmpeg",
            &[
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=640x360:rate=30:duration=3",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-bf",
                "0",
                "-g",
                "30",
                "-bsf:v",
                "h264_metadata=aud=insert",
                "-f",
                "h264",
                &path("v.h264"),
            ],
        )
        .unwrap();
        run(
            "ffmpeg",
            &[
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=3",
                "-ac",
                "2",
                "-c:a",
                "aac",
                "-f",
                "adts",
                &path("a.aac"),
            ],
        )
        .unwrap();

        // Cut the video at the delimiters and the sound at its frame headers.
        let stream = std::fs::read(path("v.h264")).unwrap();
        let mut cuts: Vec<usize> = (0..stream.len() - 5)
            .filter(|&i| stream[i..i + 4] == [0, 0, 0, 1] && stream[i + 4] & 0x1f == DELIMITER)
            .collect();
        cuts.push(stream.len());
        let frames: Vec<Frame> = cuts
            .windows(2)
            .enumerate()
            .map(|(n, cut)| {
                let data = &stream[cut[0]..cut[1]];
                Frame {
                    time: n as i64 * SECOND / 30,
                    key: units(data).any(|unit| unit[0] & 0x1f == 5),
                    data: data.into(),
                }
            })
            .collect();
        let adts = std::fs::read(path("a.aac")).unwrap();
        let mut sounds = Vec::new();
        let mut at = 0;
        while at + 7 <= adts.len() {
            let length = (usize::from(adts[at + 3] & 3) << 11)
                | (usize::from(adts[at + 4]) << 3)
                | usize::from(adts[at + 5] >> 5);
            let header = if adts[at + 1] & 1 == 1 { 7 } else { 9 };
            sounds.push(Sound {
                // The sound starts a little after the picture.
                time: SECOND / 10 + sounds.len() as i64 * 1024 * SECOND / 48_000,
                data: adts[at + header..at + length].into(),
            });
            at += length;
        }

        let mut file = Vec::new();
        let video = Video {
            width: 640,
            height: 360,
            fps: 30,
            header: Vec::new(),
        };
        let audio = Audio {
            rate: 48_000,
            channels: 2,
        };
        write(&mut file, &video, &frames, Some(&audio), &sounds).unwrap();
        std::fs::write(path("clip.mp4"), &file).unwrap();

        let decoded = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i", &path("clip.mp4"), "-f", "null", "-"])
            .output()
            .unwrap();
        assert!(
            decoded.status.success() && decoded.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&decoded.stderr)
        );
        let probe = run(
            "ffprobe",
            &[
                "-v",
                "error",
                "-count_frames",
                "-show_entries",
                "stream=codec_name,width,height,nb_read_frames",
                "-show_entries",
                "format=duration",
                "-of",
                "compact",
                &path("clip.mp4"),
            ],
        )
        .unwrap();
        let probe = String::from_utf8(probe).unwrap();
        assert!(
            probe.contains("codec_name=h264|width=640|height=360|nb_read_frames=90"),
            "{probe}"
        );
        assert!(probe.contains("codec_name=aac"), "{probe}");
        assert!(
            probe.contains("duration=3.1") || probe.contains("duration=3.0"),
            "{probe}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
