//! Isolated Windows GDI printer enumeration and RGBA -> `StretchDIBits` spool dispatch.
#![allow(unsafe_code)]

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::ptr::{null, null_mut};

use image::{RgbaImage, imageops};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDCW, DIB_RGB_COLORS, DeleteDC, GetDeviceCaps,
    HORZRES, RGBQUAD, SRCCOPY, StretchDIBits, VERTRES,
};
use windows_sys::Win32::Graphics::Printing::{
    EnumPrintersW, GetDefaultPrinterW, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL,
    PRINTER_INFO_2W,
};
use windows_sys::Win32::Storage::Xps::{DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};
use zunpdf_core::{PrinterInfo, RgbaFrame, ZunError, ZunResult};

fn to_wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn read_wide_ptr(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: Caller supplies a Win32 NUL-terminated UTF-16 pointer into an alive spooler buffer.
    unsafe {
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        OsString::from_wide(slice).to_string_lossy().into_owned()
    }
}

fn default_printer_name() -> Option<String> {
    let mut needed = 0u32;
    // SAFETY: Passing a null buffer queries the required UTF-16 buffer length per Win32 spec.
    unsafe {
        GetDefaultPrinterW(null_mut(), &raw mut needed);
    }
    if needed == 0 {
        return None;
    }
    let mut buf = vec![0u16; needed as usize];
    // SAFETY: `buf` is allocated with `needed` u16 elements and `needed` receives written length.
    let ok = unsafe { GetDefaultPrinterW(buf.as_mut_ptr(), &raw mut needed) };
    if ok == 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let name = OsString::from_wide(&buf[..end])
        .to_string_lossy()
        .into_owned();
    (!name.is_empty()).then_some(name)
}

fn describe_status(status: u32) -> &'static str {
    if status == 0 {
        "ready"
    } else if status & 0x0000_0001 != 0 {
        "paused"
    } else if status & 0x0000_0002 != 0 {
        "error"
    } else {
        "active"
    }
}

/// Enumerate installed local and network printers via Windows Spooler.
pub fn list_printers() -> ZunResult<Vec<PrinterInfo>> {
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let mut bytes_needed = 0u32;
    let mut count = 0u32;
    // SAFETY: Initial `EnumPrintersW` call with `cbBuf = 0` queries required byte size.
    unsafe {
        EnumPrintersW(
            flags,
            null_mut(),
            2,
            null_mut(),
            0,
            &raw mut bytes_needed,
            &raw mut count,
        );
    }
    if bytes_needed == 0 {
        return Ok(Vec::new());
    }
    let mut buffer = vec![0u8; bytes_needed as usize];
    // SAFETY: `buffer` has exact `bytes_needed` capacity returned by `EnumPrintersW`.
    let ok = unsafe {
        EnumPrintersW(
            flags,
            null_mut(),
            2,
            buffer.as_mut_ptr(),
            bytes_needed,
            &raw mut bytes_needed,
            &raw mut count,
        )
    };
    if ok == 0 {
        return Err(ZunError::InvalidArgument(
            "EnumPrintersW failed to query system printers".to_string(),
        ));
    }

    let default_name = default_printer_name();
    let ptr = buffer.as_ptr().cast::<PRINTER_INFO_2W>();
    // SAFETY: `EnumPrintersW` succeeded and wrote `count` aligned `PRINTER_INFO_2W` records into `buffer`.
    let entries = unsafe { std::slice::from_raw_parts(ptr, count as usize) };
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let name = read_wide_ptr(entry.pPrinterName);
        if name.is_empty() {
            continue;
        }
        let is_default = default_name
            .as_deref()
            .is_some_and(|def| def.eq_ignore_ascii_case(&name));
        out.push(PrinterInfo {
            name,
            is_default,
            status: describe_status(entry.Status).to_string(),
        });
    }
    out.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
    Ok(out)
}

fn rgba_to_top_down_bgra(frame: &RgbaFrame) -> Vec<u8> {
    let mut bgra = Vec::with_capacity(frame.pixels.len());
    for px in frame.pixels.chunks_exact(4) {
        bgra.push(px[2]);
        bgra.push(px[1]);
        bgra.push(px[0]);
        bgra.push(px[3]);
    }
    bgra
}

fn fit_dest_rect(src_w: i32, src_h: i32, dev_w: i32, dev_h: i32) -> (i32, i32, i32, i32) {
    let scale = f64::min(
        f64::from(dev_w.max(1)) / f64::from(src_w.max(1)),
        f64::from(dev_h.max(1)) / f64::from(src_h.max(1)),
    );
    let dst_w = ((f64::from(src_w) * scale).round() as i32).max(1);
    let dst_h = ((f64::from(src_h) * scale).round() as i32).max(1);
    let x = (dev_w - dst_w) / 2;
    let y = (dev_h - dst_h) / 2;
    (x, y, dst_w, dst_h)
}

struct PrinterDcGuard(*mut core::ffi::c_void, bool);

impl Drop for PrinterDcGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` was created by `CreateDCW` and is still owned by this guard.
        unsafe {
            if self.1 {
                EndDoc(self.0);
            }
            DeleteDC(self.0);
        }
    }
}

fn orient_frame_for_device(
    frame: &RgbaFrame,
    dev_w: i32,
    dev_h: i32,
) -> std::borrow::Cow<'_, RgbaFrame> {
    let sheet_landscape = frame.width > frame.height;
    let dev_landscape = dev_w > dev_h;
    if sheet_landscape == dev_landscape {
        return std::borrow::Cow::Borrowed(frame);
    }
    let Some(img) = RgbaImage::from_raw(frame.width, frame.height, frame.pixels.clone()) else {
        return std::borrow::Cow::Borrowed(frame);
    };
    let rotated = imageops::rotate90(&img);
    let w = rotated.width();
    let h = rotated.height();
    std::borrow::Cow::Owned(RgbaFrame {
        width: w,
        height: h,
        stride: w * 4,
        pixels: rotated.into_raw(),
    })
}

fn spool_single_page(
    hdc: *mut core::ffi::c_void,
    frame: &RgbaFrame,
    dev_w: i32,
    dev_h: i32,
) -> ZunResult<()> {
    // SAFETY: `hdc` has an active document started with `StartDocW`.
    if unsafe { StartPage(hdc) } <= 0 {
        return Err(ZunError::InvalidArgument(
            "Windows StartPage failed".to_string(),
        ));
    }
    let oriented = orient_frame_for_device(frame, dev_w, dev_h);
    let bgra = rgba_to_top_down_bgra(&oriented);
    let src_w = i32::try_from(oriented.width).unwrap_or(1);
    let src_h = i32::try_from(oriented.height).unwrap_or(1);
    let (dx, dy, dw, dh) = fit_dest_rect(src_w, src_h, dev_w, dev_h);
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap_or(40),
            biWidth: src_w,
            biHeight: -src_h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        },
        bmiColors: [RGBQUAD::default()],
    };
    // SAFETY: `bgra` has `src_w * src_h * 4` bytes matching `bmi`, and `hdc` has an open page.
    let drawn = unsafe {
        StretchDIBits(
            hdc,
            dx,
            dy,
            dw,
            dh,
            0,
            0,
            src_w,
            src_h,
            bgra.as_ptr().cast(),
            &raw const bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        )
    };
    // SAFETY: Matches `StartPage(hdc)` to close the spooled page cleanly.
    let ended = unsafe { EndPage(hdc) };
    if drawn <= 0 {
        return Err(ZunError::InvalidArgument(
            "Windows StretchDIBits failed to transfer print frame".to_string(),
        ));
    }
    if ended <= 0 {
        return Err(ZunError::InvalidArgument(
            "Windows EndPage failed".to_string(),
        ));
    }
    Ok(())
}

/// Spool RGBA sheets directly to a Windows GDI device context (`StretchDIBits`).
pub fn print_frames_gdi(
    printer_name: Option<&str>,
    doc_title: &str,
    frames: &[RgbaFrame],
    copies: u16,
) -> ZunResult<()> {
    if frames.is_empty() {
        return Err(ZunError::InvalidArgument(
            "No rendered sheets to print".to_string(),
        ));
    }
    let resolved = match printer_name.filter(|s| !s.trim().is_empty()) {
        Some(name) => name.to_string(),
        None => default_printer_name().ok_or_else(|| {
            ZunError::InvalidArgument("No default Windows printer configured".to_string())
        })?,
    };

    let driver = to_wide_null("WINSPOOL");
    let device = to_wide_null(&resolved);
    // SAFETY: `driver` and `device` are NUL-terminated UTF-16 slices outliving `CreateDCW`.
    let hdc = unsafe { CreateDCW(driver.as_ptr(), device.as_ptr(), null(), null()) };
    if hdc.is_null() {
        return Err(ZunError::InvalidArgument(format!(
            "Failed to open printer device context: {resolved}"
        )));
    }
    let mut guard = PrinterDcGuard(hdc, false);

    let doc_name = to_wide_null(doc_title);
    let doc_info = DOCINFOW {
        cbSize: i32::try_from(std::mem::size_of::<DOCINFOW>()).unwrap_or(0),
        lpszDocName: doc_name.as_ptr(),
        lpszOutput: null(),
        lpszDatatype: null(),
        fwType: 0,
    };

    // SAFETY: `hdc` is non-null and `doc_info` points to alive `doc_name` for the call.
    if unsafe { StartDocW(hdc, &raw const doc_info) } <= 0 {
        return Err(ZunError::InvalidArgument(
            "Windows StartDocW failed".to_string(),
        ));
    }
    guard.1 = true;

    // SAFETY: `hdc` is an open GDI printer DC.
    let dev_w = unsafe { GetDeviceCaps(hdc, i32::try_from(HORZRES).unwrap_or(8)) }.max(1);
    // SAFETY: `hdc` is an open GDI printer DC.
    let dev_h = unsafe { GetDeviceCaps(hdc, i32::try_from(VERTRES).unwrap_or(10)) }.max(1);
    let copy_count = copies.clamp(1, 999);

    for _ in 0..copy_count {
        for frame in frames {
            spool_single_page(hdc, frame, dev_w, dev_h)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_landscape_booklet_sheet_for_portrait_printer_dc() {
        let landscape = RgbaFrame {
            width: 200,
            height: 100,
            stride: 800,
            pixels: vec![255; 200 * 100 * 4],
        };
        let oriented = orient_frame_for_device(&landscape, 4960, 7016);
        assert_eq!(oriented.width, 100);
        assert_eq!(oriented.height, 200);
    }
}
