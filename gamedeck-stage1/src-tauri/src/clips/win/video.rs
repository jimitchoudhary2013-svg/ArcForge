//! Windows Graphics Capture takes the game's window, Direct3D 11 turns each
//! picture into the form video needs, and the encoder compresses it.

use super::super::buffer::{Frame, SECOND};
use super::super::settings::{bitrate, output_size};
use super::encoder::{Encoder, Input, Packet};
use super::{fills_screen, is_in_front, now, Platform, SharedReport, Window};
use crate::clips::{lock, note, Encoding, Ended, Settings, SharedRing};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::core::Interface;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::{HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIDevice, IDXGIFactory1};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Media::MediaFoundation::{IMFDXGIDeviceManager, MFCreateDXGIDeviceManager};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow};

/// How a recording that did not fail came to an end.
pub enum Outcome {
    Done,
    /// Windows never handed over a single picture.
    NoPicture,
}

/// The names of the graphics cards, for the report.
pub fn graphics_cards() -> Vec<String> {
    // SAFETY: plain calls; the description is a value of its own.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return Vec::new();
        };
        (0..8)
            .map_while(|n| factory.EnumAdapters1(n).ok())
            .filter_map(|card| card.GetDesc1().ok())
            .map(|card| {
                let name = String::from_utf16_lossy(&card.Description);
                name.trim_end_matches('\0').to_string()
            })
            .collect()
    }
}

struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    /// Missing on drivers with no video support; then nothing can use it.
    manager: Option<IMFDXGIDeviceManager>,
}

fn device(kind: D3D_DRIVER_TYPE, flags: D3D11_CREATE_DEVICE_FLAG) -> windows::core::Result<Gpu> {
    let (mut device, mut context) = (None, None);
    // SAFETY: the outputs are ours.
    unsafe {
        D3D11CreateDevice(
            None,
            kind,
            HMODULE::default(),
            flags,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    let (Some(device), Some(context)) = (device, context) else {
        return Err(windows::core::Error::from(
            windows::Win32::Foundation::E_FAIL,
        ));
    };
    Ok(Gpu {
        device,
        context,
        manager: None,
    })
}

fn gpu() -> windows::core::Result<Gpu> {
    let video = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
    let mut gpu = match device(D3D_DRIVER_TYPE_HARDWARE, video) {
        Ok(gpu) => gpu,
        Err(_) => device(D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_BGRA_SUPPORT)
            .or_else(|_| device(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT))?,
    };
    // SAFETY: the encoder uses this device from its own threads.
    unsafe {
        if let Ok(protect) = gpu.context.cast::<ID3D11Multithread>() {
            let _ = protect.SetMultithreadProtected(true);
        }
        if gpu.device.cast::<ID3D11VideoDevice>().is_ok() {
            let mut token = 0;
            let mut manager = None;
            if MFCreateDXGIDeviceManager(&mut token, &mut manager).is_ok() {
                if let Some(manager) = manager {
                    if manager.ResetDevice(&gpu.device, token).is_ok() {
                        gpu.manager = Some(manager);
                    }
                }
            }
        }
    }
    Ok(gpu)
}

fn texture(
    device: &ID3D11Device,
    size: (u32, u32),
    format: DXGI_FORMAT,
    usage: D3D11_USAGE,
    bind: u32,
    access: u32,
) -> windows::core::Result<ID3D11Texture2D> {
    let description = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: usage,
        BindFlags: bind,
        CPUAccessFlags: access,
        MiscFlags: 0,
    };
    let mut made = None;
    // SAFETY: a complete description and an output of ours.
    unsafe { device.CreateTexture2D(&description, None, Some(&mut made))? };
    made.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
}

/// Where the game's picture goes inside the video, keeping its shape.
fn fit(source: (u32, u32), into: (u32, u32)) -> RECT {
    let scale = (f64::from(into.0) / f64::from(source.0.max(1)))
        .min(f64::from(into.1) / f64::from(source.1.max(1)));
    let w = ((f64::from(source.0) * scale).round() as i32).min(into.0 as i32);
    let h = ((f64::from(source.1) * scale).round() as i32).min(into.1 as i32);
    let (x, y) = ((into.0 as i32 - w) / 2, (into.1 as i32 - h) / 2);
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

/// The graphics card's own scaler and colour converter.
struct Processor {
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
}

impl Processor {
    fn new(gpu: &Gpu, from: (u32, u32), to: (u32, u32), fps: u32) -> windows::core::Result<Self> {
        let video: ID3D11VideoDevice = gpu.device.cast()?;
        let context: ID3D11VideoContext = gpu.context.cast()?;
        let rate = DXGI_RATIONAL {
            Numerator: fps,
            Denominator: 1,
        };
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.0,
            InputHeight: from.1,
            OutputFrameRate: rate,
            OutputWidth: to.0,
            OutputHeight: to.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        // SAFETY: plain calls with complete descriptions.
        unsafe {
            let enumerator = video.CreateVideoProcessorEnumerator(&content)?;
            let processor = video.CreateVideoProcessor(&enumerator, 0)?;
            // Full-range colour in, ordinary HD video colour (BT.709) out.
            let rgb = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 2 << 4 };
            let yuv = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                _bitfield: 1 << 2 | 1 << 4,
            };
            context.VideoProcessorSetStreamColorSpace(&processor, 0, &rgb);
            context.VideoProcessorSetOutputColorSpace(&processor, &yuv);
            context.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&fit(from, to)));
            Ok(Self {
                video,
                context,
                enumerator,
                processor,
            })
        }
    }

    fn convert(&self, from: &ID3D11Texture2D, to: &ID3D11Texture2D) -> windows::core::Result<()> {
        let input = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let output = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        // SAFETY: views of textures that outlive the call; the stream's view
        // is released again afterwards.
        unsafe {
            let (mut read, mut write) = (None, None);
            self.video.CreateVideoProcessorInputView(
                from,
                &self.enumerator,
                &input,
                Some(&mut read),
            )?;
            self.video.CreateVideoProcessorOutputView(
                to,
                &self.enumerator,
                &output,
                Some(&mut write),
            )?;
            let Some(write) = write else {
                return Ok(());
            };
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(read),
                ..Default::default()
            };
            let result = self.context.VideoProcessorBlt(
                &self.processor,
                &write,
                0,
                std::slice::from_ref(&stream),
            );
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            result
        }
    }
}

/// Copies a texture out to memory, row by row into `rows` of `width` bytes.
fn read_back(
    context: &ID3D11DeviceContext,
    staging: &ID3D11Texture2D,
    from: &ID3D11Texture2D,
    width: usize,
    rows: usize,
    into: &mut Vec<u8>,
) -> windows::core::Result<()> {
    into.clear();
    // SAFETY: the mapping is `rows` rows of at least `width` bytes each, which
    // is how the staging texture was made.
    unsafe {
        context.CopyResource(staging, from);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        for row in 0..rows {
            let start = (mapped.pData as *const u8).add(row * mapped.RowPitch as usize);
            into.extend_from_slice(std::slice::from_raw_parts(start, width));
        }
        context.Unmap(staging, 0);
    }
    Ok(())
}

/// Scaling and colour conversion on the processor, for drivers that cannot.
fn convert_on_cpu(bgra: &[u8], from: (u32, u32), to: (u32, u32), nv12: &mut Vec<u8>) {
    let (w, h) = (to.0 as usize, to.1 as usize);
    nv12.clear();
    nv12.resize(w * h, 16);
    nv12.resize(w * h * 3 / 2, 128);
    let area = fit(from, to);
    let (aw, ah) = (
        (area.right - area.left).max(1) as usize,
        (area.bottom - area.top).max(1) as usize,
    );
    for y in 0..ah {
        let row = y * from.1 as usize / ah * from.0 as usize * 4;
        for x in 0..aw {
            let at = row + x * from.0 as usize / aw * 4;
            let (b, g, r) = (
                i32::from(bgra[at]),
                i32::from(bgra[at + 1]),
                i32::from(bgra[at + 2]),
            );
            let (ox, oy) = (x + area.left as usize, y + area.top as usize);
            nv12[oy * w + ox] = (((47 * r + 157 * g + 16 * b + 128) >> 8) + 16) as u8;
            if ox % 2 == 0 && oy % 2 == 0 {
                let uv = w * h + oy / 2 * w + ox;
                nv12[uv] = (((-26 * r - 87 * g + 112 * b + 128) >> 8) + 128) as u8;
                nv12[uv + 1] = (((112 * r - 102 * g - 10 * b + 128) >> 8) + 128) as u8;
            }
        }
    }
}

struct Capture {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    device: IDirect3DDevice,
    size: (u32, u32),
}

impl Capture {
    fn start(gpu: &Gpu, window: HWND, whole_screen: bool) -> windows::core::Result<Self> {
        // SAFETY: the handle was just found; a closed one only makes this fail.
        unsafe {
            let interop: IGraphicsCaptureItemInterop =
                windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = if whole_screen {
                interop.CreateForMonitor(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST))?
            } else {
                interop.CreateForWindow(window)?
            };
            let device: IDirect3DDevice =
                CreateDirect3D11DeviceFromDXGIDevice(&gpu.device.cast::<IDXGIDevice>()?)?.cast()?;
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                size,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            // Windows 10 keeps a border round captured windows; newer ones let
            // it be turned off.
            let _ = session.SetIsBorderRequired(false);
            session.StartCapture()?;
            Ok(Self {
                pool,
                session,
                device,
                size: (size.Width.max(2) as u32, size.Height.max(2) as u32),
            })
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// The newest picture of the game and the textures it passes through.
struct Picture {
    size: (u32, u32),
    latest: ID3D11Texture2D,
    processor: Option<Processor>,
}

impl Picture {
    fn new(gpu: &Gpu, size: (u32, u32), to: (u32, u32), fps: u32) -> windows::core::Result<Self> {
        let latest = texture(
            &gpu.device,
            size,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D3D11_USAGE_DEFAULT,
            (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            0,
        )?;
        let processor = if gpu.manager.is_some() {
            Processor::new(gpu, size, to, fps)
                .inspect_err(|err| note(format!("no video processor: {err}")))
                .ok()
        } else {
            None
        };
        Ok(Self {
            size,
            latest,
            processor,
        })
    }
}

/// How long a graphics card's encoder gets to produce its first picture.
const FIRST_PICTURE_WITHIN: i64 = 3 * SECOND;
/// How long a new window size has to last before the video changes to match.
const RESIZE_AFTER: i64 = 2 * SECOND;
/// Windows sends a picture as soon as it starts, so none for this long means
/// none will come.
const PICTURE_WITHIN: i64 = 4 * SECOND;

/// `whole_screen`: for full-screen games whose window gives no picture. The
/// screen is then only looked at while the game is in front and covers it, so
/// nothing else is ever in a clip.
pub fn record(
    game: Window,
    whole_screen: bool,
    settings: &Settings,
    ring: &SharedRing,
    report: &SharedReport,
    stop: &AtomicBool,
) -> Result<Outcome, String> {
    let window = game.handle();
    let windows_failed =
        |what: &'static str| move |err: windows::core::Error| format!("{what}: {}", err.message());
    let _platform =
        Platform::start().map_err(windows_failed("Windows' video parts are missing"))?;
    if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
        return Err("This version of Windows can't capture game windows.".into());
    }
    let gpu = gpu().map_err(windows_failed("The graphics card could not be opened"))?;
    let mut capture = Capture::start(&gpu, window, whole_screen)
        .map_err(windows_failed("The game's window can't be captured"))?;

    let size = output_size(capture.size, settings.height);
    let fps = settings.fps;
    let rate = bitrate(size.0, size.1, fps);
    let open = |software| Encoder::video(size.0, size.1, fps, rate, gpu.manager.as_ref(), software);
    let mut encoder = open(false)?;

    let failed = windows_failed("Recording failed");
    let mut picture: Option<Picture> = None;
    let mut nv12 = Vec::new();
    let mut bgra = Vec::new();
    let mut staging: Option<((u32, u32), ID3D11Texture2D)> = None;
    let mut packets: Vec<Packet> = Vec::new();
    let mut described = false;
    let mut first_input: Option<i64> = None;
    let mut resized: Option<i64> = None;
    let base = now();
    let mut next = 0i64;
    let mut waited_from = base;
    // Set once this driver turns out not to manage it.
    let mut by_hand = false;

    while !stop.load(Ordering::SeqCst) {
        // SAFETY: only asks whether the handle still names a window.
        if !unsafe { IsWindow(Some(window)) }.as_bool() {
            lock(report).ended = Some(Ended::LookAgain);
            return Ok(Outcome::Done);
        }
        if picture.is_none() {
            // A minimised game has nothing to show, and that is no failure.
            // SAFETY: only asks about the handle.
            let resting =
                unsafe { IsIconic(window) }.as_bool() || (whole_screen && !is_in_front(game));
            if resting {
                waited_from = now();
            } else if now() - waited_from > PICTURE_WITHIN {
                if whole_screen || fills_screen(game) {
                    return Ok(Outcome::NoPicture);
                }
                return Err("Windows gives no picture of this game's window.".into());
            }
        }

        // Keep only the newest picture the game has shown.
        let mut newest = None;
        while let Ok(frame) = capture.pool.TryGetNextFrame() {
            newest = Some(frame);
        }
        if whole_screen && !(is_in_front(game) && fills_screen(game)) {
            // Something else is on the screen now.
            if let Some(frame) = newest.take() {
                let _ = frame.Close();
            }
        }
        if let Some(frame) = newest {
            let content = frame.ContentSize().map_err(failed)?;
            let content = (content.Width.max(2) as u32, content.Height.max(2) as u32);
            if content != capture.size {
                capture.size = content;
                capture
                    .pool
                    .Recreate(
                        &capture.device,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        2,
                        windows::Graphics::SizeInt32 {
                            Width: content.0 as i32,
                            Height: content.1 as i32,
                        },
                    )
                    .map_err(failed)?;
            } else {
                if picture.as_ref().is_none_or(|p| p.size != content) {
                    let mut made = Picture::new(&gpu, content, size, fps).map_err(failed)?;
                    if by_hand {
                        made.processor = None;
                    }
                    picture = Some(made);
                }
                if let Some(picture) = &picture {
                    // SAFETY: both are BGRA textures; the box keeps the copy
                    // inside the smaller of the two.
                    unsafe {
                        let surface = frame.Surface().map_err(failed)?;
                        let access: IDirect3DDxgiInterfaceAccess =
                            surface.cast().map_err(failed)?;
                        let from: ID3D11Texture2D = access.GetInterface().map_err(failed)?;
                        let mut real = D3D11_TEXTURE2D_DESC::default();
                        from.GetDesc(&mut real);
                        let part = D3D11_BOX {
                            left: 0,
                            top: 0,
                            front: 0,
                            right: real.Width.min(content.0),
                            bottom: real.Height.min(content.1),
                            back: 1,
                        };
                        gpu.context.CopySubresourceRegion(
                            &picture.latest,
                            0,
                            0,
                            0,
                            0,
                            &from,
                            0,
                            Some(&part),
                        );
                    }
                }
            }
            let _ = frame.Close();
        }

        let time = now();
        if output_size(capture.size, settings.height) != size {
            if time - *resized.get_or_insert(time) > RESIZE_AFTER {
                lock(report).ended = Some(Ended::LookAgain);
                return Ok(Outcome::Done);
            }
        } else {
            resized = None;
        }

        // A steady frame rate: a still screen repeats the last picture.
        let due = (time - base) * i64::from(fps) / SECOND;
        let Some(shown) = picture.as_mut().filter(|_| due >= next) else {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        };
        next = due + 1;
        let stamp = base + due * SECOND / i64::from(fps);
        let duration = SECOND / i64::from(fps);

        // The graphics card converts the picture if it can.
        let converted = match &shown.processor {
            Some(processor) => {
                let result = texture(
                    &gpu.device,
                    size,
                    DXGI_FORMAT_NV12,
                    D3D11_USAGE_DEFAULT,
                    D3D11_BIND_RENDER_TARGET.0 as u32,
                    0,
                )
                .and_then(|made| processor.convert(&shown.latest, &made).map(|()| made));
                match result {
                    Ok(made) => Some(made),
                    Err(err) => {
                        note(format!("converting on the graphics card failed: {err}"));
                        by_hand = true;
                        shown.processor = None;
                        // It was made for the other kind of picture.
                        staging = None;
                        None
                    }
                }
            }
            None => None,
        };
        let picture = &*shown;

        let sent;
        match converted {
            Some(converted) => {
                if encoder.direct {
                    sent =
                        encoder.encode(Input::Texture(&converted), stamp, duration, &mut packets);
                } else {
                    if staging.as_ref().is_none_or(|(s, _)| *s != size) {
                        let made = texture(
                            &gpu.device,
                            size,
                            DXGI_FORMAT_NV12,
                            D3D11_USAGE_STAGING,
                            0,
                            D3D11_CPU_ACCESS_READ.0 as u32,
                        )
                        .map_err(failed)?;
                        staging = Some((size, made));
                    }
                    if let Some((_, staging)) = &staging {
                        let rows = size.1 as usize * 3 / 2;
                        read_back(
                            &gpu.context,
                            staging,
                            &converted,
                            size.0 as usize,
                            rows,
                            &mut nv12,
                        )
                        .map_err(failed)?;
                    }
                    sent = encoder.encode(Input::Bytes(&nv12), stamp, duration, &mut packets);
                }
            }
            None => {
                if staging.as_ref().is_none_or(|(s, _)| *s != picture.size) {
                    let made = texture(
                        &gpu.device,
                        picture.size,
                        DXGI_FORMAT_B8G8R8A8_UNORM,
                        D3D11_USAGE_STAGING,
                        0,
                        D3D11_CPU_ACCESS_READ.0 as u32,
                    )
                    .map_err(failed)?;
                    staging = Some((picture.size, made));
                }
                if let Some((_, staging)) = &staging {
                    read_back(
                        &gpu.context,
                        staging,
                        &picture.latest,
                        picture.size.0 as usize * 4,
                        picture.size.1 as usize,
                        &mut bgra,
                    )
                    .map_err(failed)?;
                }
                convert_on_cpu(&bgra, picture.size, size, &mut nv12);
                sent = encoder.encode(Input::Bytes(&nv12), stamp, duration, &mut packets);
            }
        }
        match sent {
            Ok(()) => {}
            // A graphics card encoder that fails to get going is not the end.
            Err(err) if encoder.hardware && !described => {
                note(format!(
                    "{} failed: {err}; using the processor",
                    encoder.name
                ));
                encoder = open(true)?;
                first_input = None;
                continue;
            }
            Err(err) => return Err(failed(err)),
        }
        first_input.get_or_insert(time);

        if !packets.is_empty() && !described {
            described = true;
            note(format!(
                "recording {}x{} with {} (direct: {})",
                size.0, size.1, encoder.name, encoder.direct
            ));
            lock(report).video = Some(Encoding {
                width: size.0,
                height: size.1,
                fps,
                header: encoder.header(),
                encoder: encoder.name.clone(),
                hardware: encoder.hardware,
                audio: None,
                sound_problem: None,
            });
        }
        if !described
            && encoder.hardware
            && first_input.is_some_and(|since| time - since > FIRST_PICTURE_WITHIN)
        {
            note(format!(
                "{} produced nothing; using the processor",
                encoder.name
            ));
            encoder = open(true)?;
            first_input = None;
        }
        if !packets.is_empty() {
            let mut ring = lock(ring);
            for packet in packets.drain(..) {
                let key = packet.key;
                ring.push_frame(Frame {
                    time: packet.time,
                    data: packet.data.into(),
                    key,
                });
            }
        }
    }
    Ok(Outcome::Done)
}
