//! 用 Windows 內建的影像元件（WIC）讀圖片與寫 PNG。要在 STA 執行緒呼叫。

use std::io;

use taskbarpop_pop::raster::{Bitmap, premultiplied};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VT_UI2;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_core::{GUID, Interface, w};

use crate::com::to_io;

/// 比這個大的圖片先縮小再處理，照片才不會占用幾百 MB。
const MAX_SIDE: u32 = 1024;

fn factory() -> windows_core::Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// 讀出圖片：.ico 用最大的那一張，照片會轉正。不是圖片時是錯誤。
pub fn decode(content: &[u8]) -> io::Result<Bitmap> {
    unsafe { decode_with(content) }.map_err(to_io)
}

/// 每一張的內容，照檔案裡的順序；解除安裝時用來認出自己的圖示。
pub fn decode_all(content: &[u8]) -> io::Result<Vec<Bitmap>> {
    unsafe {
        let read = || -> windows_core::Result<Vec<Bitmap>> {
            let factory = factory()?;
            let decoder = open(&factory, content)?;
            (0..decoder.GetFrameCount()?).map(|i| pixels(&decoder.GetFrame(i)?.cast()?)).collect()
        };
        read().map_err(to_io)
    }
}

unsafe fn open(factory: &IWICImagingFactory, content: &[u8]) -> windows_core::Result<IWICBitmapDecoder> {
    unsafe {
        let stream = SHCreateMemStream(Some(content)).ok_or_else(|| windows_core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY))?;
        factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
    }
}

unsafe fn decode_with(content: &[u8]) -> windows_core::Result<Bitmap> {
    unsafe {
        let factory = factory()?;
        let decoder = open(&factory, content)?;
        let mut best: Option<(u32, u32, IWICBitmapFrameDecode)> = None;
        for i in 0..decoder.GetFrameCount()? {
            let frame = decoder.GetFrame(i)?;
            let (mut width, mut height) = (0, 0);
            frame.GetSize(&mut width, &mut height)?;
            // 一樣大時用顏色最多的，再一樣就用前面的。
            let depth = depth(&factory, &frame).unwrap_or(0);
            if best.as_ref().is_none_or(|(w, d, _)| (width, depth) > (*w, *d)) {
                best = Some((width, depth, frame));
            }
        }
        let Some((_, _, frame)) = best else { return Err(windows::Win32::Foundation::WINCODEC_ERR_FRAMEMISSING.into()) };
        let turn = turn(&frame);
        let mut source: IWICBitmapSource = frame.cast()?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height)?;
        let longest = width.max(height);
        if longest > MAX_SIDE {
            let fit = |length: u32| ((length as u64 * MAX_SIDE as u64 / longest as u64) as u32).max(1);
            // 先轉成預乘再縮，透明的邊緣才不會變色。
            let converted = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &source)?;
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&converted, fit(width), fit(height), WICBitmapInterpolationModeFant)?;
            source = scaler.cast()?;
        }
        Ok(turned(pixels(&source)?, turn))
    }
}

unsafe fn depth(factory: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> windows_core::Result<u32> {
    unsafe {
        let info = factory.CreateComponentInfo(&frame.GetPixelFormat()?)?;
        info.cast::<IWICPixelFormatInfo>()?.GetBitsPerPixel()
    }
}

unsafe fn pixels(source: &IWICBitmapSource) -> windows_core::Result<Bitmap> {
    unsafe {
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, source)?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&mut width, &mut height)?;
        let mut bitmap = Bitmap::new(width as usize, height as usize);
        source.CopyPixels(std::ptr::null(), width * 4, bytes_mut(&mut bitmap.pixels))?;
        Ok(bitmap)
    }
}

fn bytes_mut(pixels: &mut [u32]) -> &mut [u8] {
    unsafe { std::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast(), size_of_val(pixels)) }
}

/// JPG 的拍攝方向，手機的照片常常要靠它才會是正的；沒有時是 1。
unsafe fn turn(frame: &IWICBitmapFrameDecode) -> u16 {
    unsafe {
        let mut value = PROPVARIANT::default();
        let found = frame.GetMetadataQueryReader().and_then(|r| r.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut value));
        let value = &value.Anonymous.Anonymous;
        if found.is_ok() && value.vt == VT_UI2 { value.Anonymous.uiVal } else { 1 }
    }
}

/// EXIF 的八種方向：5 以上是轉了四分之一圈的。
fn turned(image: Bitmap, orientation: u16) -> Bitmap {
    if !(2..=8).contains(&orientation) {
        return image;
    }
    let (width, height) = (image.width, image.height);
    let mut out = if orientation >= 5 { Bitmap::new(height, width) } else { Bitmap::new(width, height) };
    for y in 0..out.height {
        for x in 0..out.width {
            let (from_x, from_y) = match orientation {
                2 => (width - 1 - x, y),
                3 => (width - 1 - x, height - 1 - y),
                4 => (x, height - 1 - y),
                5 => (y, x),
                6 => (y, height - 1 - x),
                7 => (width - 1 - y, height - 1 - x),
                _ => (width - 1 - y, x),
            };
            out.pixels[y * out.width + x] = image.at(from_x, from_y);
        }
    }
    out
}

pub fn encode_png(image: &Bitmap) -> io::Result<Vec<u8>> {
    unsafe { encode_with(image, &GUID_ContainerFormatPng) }.map_err(to_io)
}

unsafe fn encode_with(image: &Bitmap, format: &GUID) -> windows_core::Result<Vec<u8>> {
    unsafe {
        let factory = factory()?;
        let stream = SHCreateMemStream(None).ok_or_else(|| windows_core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY))?;
        let encoder = factory.CreateEncoder(format, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(|| windows_core::Error::from(windows::Win32::Foundation::WINCODEC_ERR_FRAMEMISSING))?;
        frame.Initialize(None)?;
        let (width, height) = (image.width as u32, image.height as u32);
        frame.SetSize(width, height)?;
        frame.SetPixelFormat(&mut GUID_WICPixelFormat32bppBGRA.clone())?;
        let bytes: Vec<u8> = image.pixels.iter().flat_map(|&p| straight(p).to_le_bytes()).collect();
        let source = factory.CreateBitmapFromMemory(width, height, &GUID_WICPixelFormat32bppBGRA, width * 4, &bytes)?;
        frame.WriteSource(&source, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;

        let mut size = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut content = vec![0u8; size as usize];
        let mut read = 0;
        stream.Read(content.as_mut_ptr().cast(), content.len() as u32, Some(&mut read)).ok()?;
        content.truncate(read as usize);
        Ok(content)
    }
}

/// 預乘還原成沒有預乘的顏色。
pub fn straight(pixel: u32) -> u32 {
    let alpha = pixel >> 24;
    if alpha == 0 || alpha == 255 {
        return pixel;
    }
    let channel = |shift: u32| (((pixel >> shift & 255) * 255 + alpha / 2) / alpha).min(255);
    alpha << 24 | channel(16) << 16 | channel(8) << 8 | channel(0)
}

/// Shell 給的點陣圖是沒有預乘的。
pub fn from_handle(bitmap: HBITMAP) -> io::Result<Bitmap> {
    let mut size = BITMAP::default();
    unsafe {
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut size).cast())) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut image = Bitmap::new(size.bmWidth as usize, size.bmHeight as usize);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.bmWidth,
                biHeight: -size.bmHeight,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, bitmap, 0, size.bmHeight as u32, Some(image.pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if lines == 0 {
            return Err(io::Error::other("GetDIBits"));
        }
        image.pixels.iter_mut().for_each(|p| *p = premultiplied(*p, 1.0));
        Ok(image)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::com::in_sta;

    pub fn solid(color: u32, side: usize) -> Bitmap {
        Bitmap { width: side, height: side, pixels: vec![premultiplied(color, 1.0); side * side] }
    }

    /// 四個角是 紅、綠／藍、黃。
    fn corners(width: usize, height: usize) -> Bitmap {
        let mut image = Bitmap::new(width, height);
        for y in 0..height {
            for x in 0..width {
                let colors = [0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFFFFFF00];
                image.pixels[y * width + x] = colors[(x >= width / 2) as usize + 2 * (y >= height / 2) as usize];
            }
        }
        image
    }

    /// 帶拍攝方向的 JPG，和手機的照片一樣。
    fn photo(image: &Bitmap, orientation: u8) -> Vec<u8> {
        let content = unsafe { encode_with(image, &GUID_ContainerFormatJpeg) }.unwrap();
        let mut exif = b"\xFF\xE1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        exif.extend([orientation, 0, 0, 0, 0, 0, 0, 0]);
        [&content[..2], &exif, &content[2..]].concat()
    }

    #[test]
    fn direction_is_read_from_the_photo() {
        in_sta(|| {
            for (orientation, red) in [(1, (5, 5)), (3, (90, 45)), (6, (45, 5)), (8, (5, 90))] {
                let image = decode(&photo(&corners(100, 50), orientation)).unwrap();
                assert_eq!(image.width, if orientation >= 5 { 50 } else { 100 }, "{orientation}");
                let color = image.at(red.0, red.1).to_le_bytes();
                assert!(color[2] > 240 && color[1] < 15 && color[0] < 15, "{orientation} {color:?}");
            }
        });
    }

    #[test]
    fn png_survives_the_trip() {
        in_sta(|| {
            let image = corners(40, 20);
            assert!(decode(&encode_png(&image).unwrap()).unwrap() == image);
            let half = solid(0x80643C14, 8);
            let again = decode(&encode_png(&half).unwrap()).unwrap();
            assert!(again.at(0, 0).to_le_bytes().iter().zip(half.at(0, 0).to_le_bytes()).all(|(&a, b)| a.abs_diff(b) <= 1));
            assert!(decode(b"text").is_err() && decode(b"").is_err());
        });
    }

    #[test]
    fn large_pictures_are_reduced() {
        in_sta(|| {
            let small = decode(&encode_png(&corners(3000, 1500)).unwrap()).unwrap();
            assert_eq!((small.width, small.height), (1024, 512));
            assert_eq!((small.at(10, 10), small.at(1000, 500)), (0xFFFF0000, 0xFFFFFF00));
        });
    }

    // 期望值是轉正後的左上、右上、左下、右下。
    #[test]
    fn photos_are_turned_upright() {
        for (orientation, expected) in
            [(1, "RGBK"), (2, "GRKB"), (3, "KBGR"), (4, "BKRG"), (5, "RBGK"), (6, "BRKG"), (7, "KGBR"), (8, "GKRB")]
        {
            let image = turned(corners(40, 20), orientation);
            assert_eq!(image.width, if orientation >= 5 { 20 } else { 40 });
            let (w, h) = (image.width - 1, image.height - 1);
            let name = |p: u32| match p {
                0xFFFF0000 => 'R',
                0xFF00FF00 => 'G',
                0xFF0000FF => 'B',
                _ => 'K',
            };
            let found: String = [(0, 0), (w, 0), (0, h), (w, h)].iter().map(|&(x, y)| name(image.at(x, y))).collect();
            assert_eq!(found, expected, "{orientation}");
        }
    }
}
