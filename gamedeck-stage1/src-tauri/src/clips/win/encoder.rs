//! Windows' own video and sound encoders (Media Foundation transforms). The
//! hardware ones are the NVIDIA, AMD and Intel drivers' encoders.

use crate::clips::buffer::SECOND;
use crate::clips::note;
use std::mem::ManuallyDrop;
use windows::core::{Interface, GUID};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;

/// Every H.264 encoder on this PC, for the report.
pub fn names() -> Vec<String> {
    [true, false]
        .into_iter()
        .flat_map(Encoder::candidates)
        .map(|activate| Encoder::name_of(&activate))
        .collect()
}

/// Whether a compressed picture stands on its own. Not every driver says so.
fn stands_alone(data: &[u8]) -> bool {
    data.windows(4)
        .filter(|four| four[..3] == [0, 0, 1])
        .map(|four| four[3] & 0x1f)
        .find(|kind| matches!(kind, 1 | 5))
        == Some(5)
}

/// One compressed picture or piece of sound.
pub struct Packet {
    pub time: i64,
    pub data: Vec<u8>,
    pub key: bool,
}

pub enum Input<'a> {
    Bytes(&'a [u8]),
    /// A picture still on the graphics card.
    Texture(&'a ID3D11Texture2D),
}

pub struct Encoder {
    transform: IMFTransform,
    /// Hardware encoders say when they want a picture and when one is ready.
    events: Option<IMFMediaEventGenerator>,
    wanted: u32,
    input: u32,
    output: u32,
    pub name: String,
    pub hardware: bool,
    /// Takes pictures straight from the graphics card.
    pub direct: bool,
    codec: Option<ICodecAPI>,
    /// When the last picture that stands on its own came out.
    last_key: i64,
}

fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

fn sample(input: Input, time: i64, duration: i64) -> windows::core::Result<IMFSample> {
    // SAFETY: the buffer is filled within the size it was made with.
    unsafe {
        let buffer = match input {
            Input::Bytes(bytes) => {
                let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
                let mut to = std::ptr::null_mut();
                buffer.Lock(&mut to, None, None)?;
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
                buffer.Unlock()?;
                buffer.SetCurrentLength(bytes.len() as u32)?;
                buffer
            }
            Input::Texture(texture) => {
                let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false)?;
                let length = buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?;
                buffer.SetCurrentLength(length)?;
                buffer
            }
        };
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
        Ok(sample)
    }
}

struct VideoShape {
    width: u32,
    height: u32,
    fps: u32,
    bitrate: u32,
}

impl Encoder {
    /// The H.264 encoders worth trying, the graphics card's first.
    pub fn video(
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
        manager: Option<&IMFDXGIDeviceManager>,
        software: bool,
    ) -> Result<Self, String> {
        let shape = VideoShape {
            width,
            height,
            fps,
            bitrate,
        };
        let mut problem = "Windows has no H.264 encoder on this PC.".to_string();
        let kinds: &[bool] = if software { &[false] } else { &[true, false] };
        for &hardware in kinds {
            for activate in Self::candidates(hardware) {
                // In a PC with two graphics cards, an encoder can belong to the
                // one that does not draw the game. It can still be handed
                // pictures through memory.
                let ways: &[bool] = if hardware && manager.is_some() {
                    &[true, false]
                } else {
                    &[true]
                };
                for &with_card in ways {
                    let manager = manager.filter(|_| with_card);
                    match Self::open_video(&activate, &shape, manager, hardware) {
                        Ok(encoder) => return Ok(encoder),
                        Err(err) => {
                            problem = format!("The video encoder would not start: {err}");
                            note(format!(
                                "{} (hardware: {hardware}, shared card: {with_card}): {err}",
                                Self::name_of(&activate)
                            ));
                            // SAFETY: lets the next try start from nothing.
                            let _ = unsafe { activate.ShutdownObject() };
                        }
                    }
                }
            }
        }
        Err(problem)
    }

    fn candidates(hardware: bool) -> Vec<IMFActivate> {
        let input = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_NV12,
        };
        let output = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_H264,
        };
        let flags = if hardware {
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER
        } else {
            MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER
        };
        let mut list = std::ptr::null_mut();
        let mut count = 0;
        // SAFETY: Windows allocates the list; each entry is taken out of it
        // once and the list itself freed.
        unsafe {
            if MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                flags,
                Some(&input),
                Some(&output),
                &mut list,
                &mut count,
            )
            .is_err()
                || list.is_null()
            {
                return Vec::new();
            }
            let found = (0..count as usize)
                .filter_map(|i| std::ptr::read(list.add(i)))
                .collect();
            CoTaskMemFree(Some(list.cast_const().cast()));
            found
        }
    }

    fn name_of(activate: &IMFActivate) -> String {
        let mut text = [0u16; 128];
        let mut length = 0;
        // SAFETY: the buffer's size is passed with it.
        let read = unsafe {
            activate.GetString(&MFT_FRIENDLY_NAME_Attribute, &mut text, Some(&mut length))
        };
        match read {
            Ok(()) => String::from_utf16_lossy(&text[..(length as usize).min(text.len())]),
            Err(_) => "H.264 encoder".to_string(),
        }
    }

    fn open_video(
        activate: &IMFActivate,
        shape: &VideoShape,
        manager: Option<&IMFDXGIDeviceManager>,
        hardware: bool,
    ) -> windows::core::Result<Self> {
        // SAFETY: plain COM calls on objects made here.
        unsafe {
            let transform: IMFTransform = activate.ActivateObject()?;
            let attributes = transform.GetAttributes().ok();
            let is_async = attributes
                .as_ref()
                .and_then(|a| a.GetUINT32(&MF_TRANSFORM_ASYNC).ok())
                == Some(1);
            if let (true, Some(attributes)) = (is_async, &attributes) {
                attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            }
            let mut direct = false;
            if let (Some(manager), Some(attributes)) = (manager, &attributes) {
                if attributes.GetUINT32(&MF_SA_D3D11_AWARE).ok() == Some(1) {
                    transform
                        .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
                    direct = true;
                }
            }

            // Settings only some encoders take; a refusal is not a failure.
            let codec = transform.cast::<ICodecAPI>().ok();
            if let Some(codec) = &codec {
                let set = |key: &GUID, value: VARIANT| {
                    let _ = codec.SetValue(key, &value);
                };
                set(
                    &CODECAPI_AVEncCommonRateControlMode,
                    VARIANT::from(eAVEncCommonRateControlMode_CBR.0 as u32),
                );
                set(
                    &CODECAPI_AVEncCommonMeanBitRate,
                    VARIANT::from(shape.bitrate),
                );
                // A key picture every second, so a clip starts close to where asked.
                set(&CODECAPI_AVEncMPVGOPSize, VARIANT::from(shape.fps));
                set(&CODECAPI_AVEncMPVDefaultBPictureCount, VARIANT::from(0u32));
                set(&CODECAPI_AVLowLatencyMode, VARIANT::from(true));
            }

            let (mut inputs, mut outputs) = ([0u32; 1], [0u32; 1]);
            if transform.GetStreamIDs(&mut inputs, &mut outputs).is_err() {
                (inputs, outputs) = ([0], [0]);
            }

            let describe = |subtype: &GUID| -> windows::core::Result<IMFMediaType> {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(shape.width, shape.height))?;
                kind.SetUINT64(&MF_MT_FRAME_RATE, pair(shape.fps, 1))?;
                kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                Ok(kind)
            };
            let out = describe(&MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, shape.bitrate)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
            transform.SetOutputType(outputs[0], &out, 0)?;
            transform.SetInputType(inputs[0], &describe(&MFVideoFormat_NV12)?, 0)?;

            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let events = if is_async {
                Some(transform.cast()?)
            } else {
                None
            };
            Ok(Self {
                transform,
                events,
                wanted: 0,
                input: inputs[0],
                output: outputs[0],
                name: Self::name_of(activate),
                hardware,
                direct,
                codec,
                last_key: 0,
            })
        }
    }

    /// Windows' AAC encoder, taking 16-bit stereo at 48 kHz.
    pub fn sound() -> windows::core::Result<Self> {
        // SAFETY: plain COM calls on objects made here.
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)?;
            let describe = |subtype: &GUID, bytes: u32| -> windows::core::Result<IMFMediaType> {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
                kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
                kind.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
                Ok(kind)
            };
            let out = describe(&MFAudioFormat_AAC, 20_000)?;
            out.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
            transform.SetOutputType(0, &out, 0)?;
            let input = describe(&MFAudioFormat_PCM, 192_000)?;
            input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            transform.SetInputType(0, &input, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self {
                transform,
                events: None,
                wanted: 0,
                input: 0,
                output: 0,
                name: "AAC".to_string(),
                hardware: false,
                direct: false,
                codec: None,
                last_key: 0,
            })
        }
    }

    /// Hands over one picture or piece of sound, unless the encoder is still
    /// busy, and collects whatever it has finished.
    pub fn encode(
        &mut self,
        input: Input,
        time: i64,
        duration: i64,
        out: &mut Vec<Packet>,
    ) -> windows::core::Result<()> {
        self.collect(out)?;
        if self.events.is_some() {
            if self.wanted == 0 {
                return Ok(());
            }
            self.wanted -= 1;
        }
        // Some drivers ignore how often a picture should stand on its own, and
        // without those a clip has nowhere to start.
        if self.last_key != 0 && time - self.last_key > 3 * SECOND / 2 {
            if let Some(codec) = &self.codec {
                // SAFETY: a plain value; a refusal changes nothing.
                let _ = unsafe {
                    codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32))
                };
            }
        }
        let sample = sample(input, time, duration)?;
        // SAFETY: the sample is complete.
        unsafe { self.transform.ProcessInput(self.input, &sample, 0)? };
        self.collect(out)
    }

    fn collect(&mut self, out: &mut Vec<Packet>) -> windows::core::Result<()> {
        let Some(events) = self.events.clone() else {
            while self.take(out)? {}
            return Ok(());
        };
        loop {
            // SAFETY: asks without waiting.
            let event = match unsafe { events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(event) => event,
                Err(err) if err.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                Err(err) => return Err(err),
            };
            // SAFETY: a valid event.
            let kind = unsafe { event.GetType()? };
            if kind == METransformNeedInput.0 as u32 {
                self.wanted += 1;
            } else if kind == METransformHaveOutput.0 as u32 {
                self.take(out)?;
            }
        }
    }

    /// One finished piece, if there is one.
    fn take(&mut self, out: &mut Vec<Packet>) -> windows::core::Result<bool> {
        // SAFETY: the output buffer owns what is put into it, and it is all
        // taken back out before returning.
        unsafe {
            let info = self.transform.GetOutputStreamInfo(self.output)?;
            let provides = info.dwFlags
                & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0)
                    as u32
                != 0;
            let ours = if provides {
                None
            } else {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(info.cbSize.max(1 << 16))?)?;
                Some(sample)
            };
            let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: self.output,
                pSample: ManuallyDrop::new(ours),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0;
            let result = self.transform.ProcessOutput(0, &mut buffers, &mut status);
            let [buffer] = buffers;
            let sample = ManuallyDrop::into_inner(buffer.pSample);
            drop(ManuallyDrop::into_inner(buffer.pEvents));
            match result {
                Ok(()) => {}
                Err(err) if err.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
                Err(err) if err.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let kind = self.transform.GetOutputAvailableType(self.output, 0)?;
                    self.transform.SetOutputType(self.output, &kind, 0)?;
                    return Ok(true);
                }
                Err(err) => return Err(err),
            }
            let Some(sample) = sample else {
                return Ok(false);
            };
            let whole = sample.ConvertToContiguousBuffer()?;
            let mut from = std::ptr::null_mut();
            let mut length = 0;
            whole.Lock(&mut from, None, Some(&mut length))?;
            let data = std::slice::from_raw_parts(from, length as usize).to_vec();
            whole.Unlock()?;
            if !data.is_empty() {
                let time = sample.GetSampleTime()?;
                let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) == 1
                    || (self.hardware && stands_alone(&data));
                if key {
                    self.last_key = time;
                }
                out.push(Packet { time, data, key });
            }
            Ok(true)
        }
    }

    /// The H.264 parameter sets, for encoders that keep them apart.
    pub fn header(&self) -> Vec<u8> {
        // SAFETY: the blob is read into a buffer of its own size.
        unsafe {
            let Ok(kind) = self.transform.GetOutputCurrentType(self.output) else {
                return Vec::new();
            };
            let Ok(size) = kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) else {
                return Vec::new();
            };
            let mut header = vec![0; size as usize];
            match kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None) {
                Ok(()) => header,
                Err(_) => Vec::new(),
            }
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: tells the encoder to let go of anything it still holds.
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::buffer::{Frame, Sound};
    use crate::clips::mp4;
    use crate::clips::win::Platform;

    /// Windows' own encoders, fed made-up pictures and a tone, written out the
    /// way a clip is. FFmpeg reads it back where it is installed.
    #[test]
    fn windows_encoders_make_a_clip_that_plays() {
        let _platform = Platform::start().unwrap();
        let mut video = Encoder::video(640, 360, 30, 2_000_000, None, true).unwrap();
        let mut sound = Encoder::sound().unwrap();
        let (mut pictures, mut tones) = (Vec::new(), Vec::new());
        let mut nv12 = vec![128u8; 640 * 360 * 3 / 2];
        for n in 0..90i64 {
            for (i, value) in nv12[..640 * 360].iter_mut().enumerate() {
                *value = ((i % 640) as i64 + n * 7) as u8;
            }
            video
                .encode(
                    Input::Bytes(&nv12),
                    n * SECOND / 30,
                    SECOND / 30,
                    &mut pictures,
                )
                .unwrap();
        }
        for n in 0..140i64 {
            let tone: Vec<u8> = (0..1024i64)
                .flat_map(|i| {
                    let value = (((n * 1024 + i) as f64 * 0.057).sin() * 8000.0) as i16;
                    [value, value].into_iter().flat_map(i16::to_le_bytes)
                })
                .collect();
            let time = n * 1024 * SECOND / 48_000;
            sound
                .encode(
                    Input::Bytes(&tone),
                    time,
                    1024 * SECOND / 48_000,
                    &mut tones,
                )
                .unwrap();
        }
        assert!(pictures.len() > 80, "{} pictures", pictures.len());
        assert!(tones.len() > 130, "{} pieces of sound", tones.len());
        assert!(pictures[0].key);

        let frames: Vec<Frame> = pictures
            .into_iter()
            .map(|p| Frame {
                time: p.time,
                key: p.key,
                data: p.data.into(),
            })
            .collect();
        let sounds: Vec<Sound> = tones
            .into_iter()
            .map(|p| Sound {
                time: p.time.max(0),
                data: p.data.into(),
            })
            .collect();
        let shape = mp4::Video {
            width: 640,
            height: 360,
            fps: 30,
            header: video.header(),
        };
        let audio = mp4::Audio {
            rate: 48_000,
            channels: 2,
        };
        let mut file = Vec::new();
        mp4::write(&mut file, &shape, &frames, Some(&audio), &sounds).unwrap();

        let path = std::env::temp_dir().join(format!("galideck-win-{}.mp4", std::process::id()));
        std::fs::write(&path, &file).unwrap();
        match std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&path)
            .args(["-f", "null", "-"])
            .output()
        {
            Ok(out) => assert!(
                out.status.success() && out.stderr.is_empty(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            ),
            Err(_) => println!("FFmpeg is not installed, so the file was not read back"),
        }
        let _ = std::fs::remove_file(path);
    }
}
