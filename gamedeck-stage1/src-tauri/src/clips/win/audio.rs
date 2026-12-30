//! Game sound: WASAPI loopback hears what the speakers are playing.

use super::super::buffer::{Sound, SECOND};
use super::encoder::{Encoder, Input, Packet};
use super::{now, Platform, SharedReport};
use crate::clips::{lock, SharedRing};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::core::HRESULT;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

const RATE: i64 = 48_000;
/// Stereo, 16 bits.
const BYTES_PER_SAMPLE: usize = 4;
const AAC_BYTES: usize = 1024 * BYTES_PER_SAMPLE;
const PCM: u16 = 1;
/// "Element not found": there is no sound output at all.
const NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);

struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
}

impl Loopback {
    fn open() -> windows::core::Result<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: PCM,
            nChannels: 2,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: RATE as u32 * BYTES_PER_SAMPLE as u32,
            nBlockAlign: BYTES_PER_SAMPLE as u16,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // SAFETY: plain COM calls; the format outlives Initialize.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let speakers = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = speakers.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                2 * SECOND,
                0,
                &format,
                None,
            )?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Self { client, capture })
        }
    }

    /// Adds what has been played since last time to `sound`, filling any gap
    /// with silence so sound stays level with the picture.
    fn read(&self, sound: &mut Timeline) -> windows::core::Result<()> {
        // SAFETY: each buffer is read within its length and then released.
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let mut data = std::ptr::null_mut();
                let (mut samples, mut flags, mut position) = (0u32, 0u32, 0u64);
                self.capture.GetBuffer(
                    &mut data,
                    &mut samples,
                    &mut flags,
                    None,
                    Some(&mut position),
                )?;
                sound.fill_to(position as i64 - SECOND / 20);
                let bytes = samples as usize * BYTES_PER_SAMPLE;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    sound.pending.resize(sound.pending.len() + bytes, 0);
                } else {
                    sound
                        .pending
                        .extend_from_slice(std::slice::from_raw_parts(data, bytes));
                }
                sound.samples += i64::from(samples);
                self.capture.ReleaseBuffer(samples)?;
            }
        }
        Ok(())
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        // SAFETY: a started client.
        let _ = unsafe { self.client.Stop() };
    }
}

struct Timeline {
    start: i64,
    /// Taken in so far, silence included.
    samples: i64,
    /// Not yet enough for the next AAC frame.
    pending: Vec<u8>,
}

impl Timeline {
    fn end(&self) -> i64 {
        self.start + self.samples * SECOND / RATE
    }

    /// Windows sends nothing at all while nothing is playing.
    fn fill_to(&mut self, time: i64) {
        let missing = (time - self.end()) * RATE / SECOND;
        if missing > 0 {
            let missing = missing.min(10 * RATE);
            self.pending
                .resize(self.pending.len() + missing as usize * BYTES_PER_SAMPLE, 0);
            self.samples += missing;
        }
    }
}

pub fn record(ring: &SharedRing, report: &SharedReport, stop: &AtomicBool) -> Result<(), String> {
    let failed = |err: windows::core::Error| format!("Clips have no sound: {}", err.message());
    let _platform = Platform::start().map_err(failed)?;
    let mut encoder = Encoder::sound().map_err(failed)?;
    let mut speakers = Some(Loopback::open().map_err(|err| {
        if err.code() == NOT_FOUND {
            "Clips have no sound: Windows has no speakers or headphones to listen to.".to_string()
        } else {
            failed(err)
        }
    })?);
    lock(report).audio = Some((RATE as u32, 2));

    let mut sound = Timeline {
        start: now(),
        samples: 0,
        pending: Vec::new(),
    };
    let mut encoded = 0i64;
    let mut packets: Vec<Packet> = Vec::new();
    let mut retry = now();

    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(10));
        match &speakers {
            // Headphones unplugged or the output changed: move to the new one.
            Some(open) if open.read(&mut sound).is_err() => speakers = None,
            Some(_) => {}
            None if now() - retry > SECOND => {
                retry = now();
                speakers = Loopback::open().ok();
            }
            None => {}
        }
        sound.fill_to(now() - SECOND / 5);

        while sound.pending.len() >= AAC_BYTES {
            let time = sound.start + encoded * SECOND / RATE;
            encoder
                .encode(
                    Input::Bytes(&sound.pending[..AAC_BYTES]),
                    time,
                    1024 * SECOND / RATE,
                    &mut packets,
                )
                .map_err(failed)?;
            sound.pending.drain(..AAC_BYTES);
            encoded += 1024;
        }
        if !packets.is_empty() {
            let mut ring = lock(ring);
            for packet in packets.drain(..) {
                ring.push_sound(Sound {
                    time: packet.time,
                    data: packet.data.into(),
                });
            }
        }
    }
    Ok(())
}
