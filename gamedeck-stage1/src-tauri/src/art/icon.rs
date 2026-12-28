//! The icon Windows shows for a program, as a picture.

use image::RgbaImage;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows_sys::Win32::UI::Shell::SHDefExtractIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

const SIZE: u32 = 256;

pub(super) fn of_program(exe: &Path) -> Option<RgbaImage> {
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut icon: HICON = std::ptr::null_mut();
    // SAFETY: the path is null-terminated and `icon` is writable.
    let result =
        unsafe { SHDefExtractIconW(path.as_ptr(), 0, 0, &mut icon, std::ptr::null_mut(), SIZE) };
    // S_FALSE means the file has no icon.
    if result != 0 || icon.is_null() {
        return None;
    }
    let picture = read(icon);
    // SAFETY: the icon is ours and not used after this.
    unsafe { DestroyIcon(icon) };
    picture
}

fn read(icon: HICON) -> Option<RgbaImage> {
    // SAFETY: an all-zero ICONINFO is a valid empty value.
    let mut info: ICONINFO = unsafe { std::mem::zeroed() };
    // SAFETY: the icon is valid and `info` is writable.
    if unsafe { GetIconInfo(icon, &mut info) } == 0 {
        return None;
    }
    let picture = (!info.hbmColor.is_null())
        .then(|| pixels(info.hbmColor))
        .flatten()
        .map(|mut colour| {
            // Old icons have no transparency of their own, but a separate mask.
            if colour.pixels().all(|pixel| pixel[3] == 0) {
                let mask = pixels(info.hbmMask);
                for (x, y, pixel) in colour.enumerate_pixels_mut() {
                    let hidden = mask
                        .as_ref()
                        .and_then(|mask| mask.get_pixel_checked(x, y))
                        .is_some_and(|mask| mask[0] > 127);
                    pixel[3] = if hidden { 0 } else { 255 };
                }
            }
            colour
        });
    // SAFETY: GetIconInfo hands both bitmaps over to us.
    unsafe {
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask);
        }
    }
    picture
}

fn pixels(bitmap: HBITMAP) -> Option<RgbaImage> {
    // SAFETY: an all-zero BITMAP is a valid empty value.
    let mut shape: BITMAP = unsafe { std::mem::zeroed() };
    // SAFETY: the buffer matches the size given.
    let known = unsafe {
        GetObjectW(
            bitmap,
            std::mem::size_of::<BITMAP>() as i32,
            (&mut shape as *mut BITMAP).cast(),
        )
    };
    let (width, height) = (
        u32::try_from(shape.bmWidth).ok()?,
        u32::try_from(shape.bmHeight).ok()?,
    );
    if known == 0 || width == 0 || height == 0 || width > 1024 || height > 1024 {
        return None;
    }

    // SAFETY: an all-zero BITMAPINFO is a valid empty value.
    let mut format: BITMAPINFO = unsafe { std::mem::zeroed() };
    format.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: shape.bmWidth,
        // Negative: the first row is the top one.
        biHeight: -shape.bmHeight,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..format.bmiHeader
    };
    let mut data = vec![0u8; (width * height * 4) as usize];
    // SAFETY: the buffer holds exactly width × height 32-bit pixels.
    let rows = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let rows = GetDIBits(
            screen,
            bitmap,
            0,
            height,
            data.as_mut_ptr().cast(),
            &mut format,
            DIB_RGB_COLORS,
        );
        ReleaseDC(std::ptr::null_mut(), screen);
        rows
    };
    if rows == 0 {
        return None;
    }
    // Windows stores blue first.
    for pixel in data.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    RgbaImage::from_raw(width, height, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_comes_with_windows_has_an_icon() {
        let icon = of_program(Path::new(r"C:\Windows\explorer.exe")).expect("explorer has an icon");
        assert_eq!(icon.dimensions(), (SIZE, SIZE));
        let visible = icon.pixels().filter(|pixel| pixel[3] > 0).count();
        assert!(visible > 1000, "only {visible} visible pixels");
    }

    #[test]
    fn a_file_without_one_is_fine() {
        assert!(of_program(Path::new(r"C:\Windows\win.ini")).is_none());
        assert!(of_program(Path::new(r"C:\no\such\file.exe")).is_none());
    }
}
