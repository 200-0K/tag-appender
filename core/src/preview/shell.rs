//! Thumbnails from Windows itself, including those of installed programs.

use anyhow::{ensure, Context, Result};
use image::{DynamicImage, RgbaImage};
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};

pub fn thumbnail(path: &Path, size: u32) -> Result<DynamicImage> {
    let path = std::path::absolute(path)?;
    // SAFETY: plain calls into Windows. The bitmap is owned here and always released.
    unsafe {
        // Repeating this on the same thread is allowed and does nothing.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
        let side = size as i32;
        let bitmap = item.GetImage(SIZE { cx: side, cy: side }, SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT)?;
        let image = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        image
    }
}

unsafe fn pixels(bitmap: HBITMAP) -> Result<DynamicImage> {
    let mut about = BITMAP::default();
    let size = size_of::<BITMAP>() as i32;
    ensure!(GetObjectW(bitmap.into(), size, Some(&mut about as *mut _ as *mut _)) == size, "Windows returned no picture.");
    let (w, h) = (about.bmWidth, about.bmHeight.abs());
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // Negative means the top row comes first.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut data = vec![0u8; w as usize * h as usize * 4];
    let screen = GetDC(None);
    let rows = GetDIBits(screen, bitmap, 0, h as u32, Some(data.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
    ReleaseDC(None, screen);
    ensure!(rows == h, "Windows returned no picture.");
    // Pictures without transparency leave the fourth byte empty.
    let opaque = about.bmBitsPixel < 32 || data.chunks_exact(4).all(|p| p[3] == 0);
    for p in data.chunks_exact_mut(4) {
        p.swap(0, 2);
        if opaque {
            p[3] = 255;
        } else if p[3] != 0 {
            // Windows multiplies the colours by the transparency. Undo that.
            let a = p[3] as u32;
            p[..3].iter_mut().for_each(|c| *c = (*c as u32 * 255 / a).min(255) as u8);
        }
    }
    Ok(DynamicImage::from(RgbaImage::from_raw(w as u32, h as u32, data).context("Windows returned no picture.")?))
}
