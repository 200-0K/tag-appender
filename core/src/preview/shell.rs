//! Thumbnails and picture codecs from Windows itself, including those of installed programs.

use anyhow::{ensure, Context, Result};
use image::{DynamicImage, RgbaImage};
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::{GENERIC_READ, SIZE};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, WICConvertBitmapSource,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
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

pub fn decode(path: &Path) -> Result<DynamicImage> {
    // SAFETY: plain calls into Windows, with a buffer of the size it asks for.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let file = factory.CreateDecoderFromFilename(
            &HSTRING::from(path.as_os_str()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let picture = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &file.GetFrame(0)?)?;
        let (mut w, mut h) = (0, 0);
        picture.GetSize(&mut w, &mut h)?;
        ensure!((w as u64 * h as u64) < 600_000_000, "This picture is too large to show.");
        let mut data = vec![0u8; w as usize * h as usize * 4];
        picture.CopyPixels(std::ptr::null(), w * 4, &mut data)?;
        Ok(DynamicImage::from(RgbaImage::from_raw(w, h, data).context("Windows returned no picture.")?))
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
    let opaque = about.bmBitsPixel < 32 || data.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for p in data.as_chunks_mut::<4>().0 {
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
