//! Decode and aspect-fit resize cover art bytes into a 32-bit BGRA HBITMAP using
//! the OS-native Windows Imaging Component (WIC) — zero external codec crates required.

use windows::core::Result;
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// Decode an encoded image buffer (JPEG/PNG/WebP/GIF/BMP) and scale it to fit inside
/// `max_edge x max_edge` while preserving aspect ratio. Returns a 32bpp top-down BGRA `HBITMAP`.
pub fn decode_to_hbitmap(image_bytes: &[u8], max_edge: u32) -> Result<HBITMAP> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;

        let wic_stream = factory.CreateStream()?;
        wic_stream.InitializeFromMemory(image_bytes)?;

        let decoder = factory.CreateDecoderFromStream(
            &wic_stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;

        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h)?;
        if src_w == 0 || src_h == 0 {
            return Err(windows::core::Error::from(
                windows::Win32::Foundation::E_FAIL,
            ));
        }

        let target_max = max_edge.clamp(16, 1024);
        let (dst_w, dst_h) = if src_w >= src_h {
            let w = target_max.min(src_w);
            let h = ((src_h as u64 * w as u64) / src_w as u64).max(1) as u32;
            (w, h)
        } else {
            let h = target_max.min(src_h);
            let w = ((src_w as u64 * h as u64) / src_h as u64).max(1) as u32;
            (w, h)
        };

        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)?;

        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dst_w as i32,
                biHeight: -(dst_h as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(HDC::default(), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)?;
        if hbm.is_invalid() || bits_ptr.is_null() {
            return Err(windows::core::Error::from(
                windows::Win32::Foundation::E_OUTOFMEMORY,
            ));
        }

        let stride = dst_w * 4;
        let total = (stride * dst_h) as usize;
        let dst_slice = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, total);
        converter.CopyPixels(std::ptr::null(), stride, dst_slice)?;

        Ok(hbm)
    }
}
