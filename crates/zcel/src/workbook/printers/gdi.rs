//! What printing asks of Windows by calls that have no safe wrapper: a
//! printer's device context, its size and settings, a bitmap put on the
//! page, and in the module `job` the few calls that start and end a print
//! job. All else of printing is safe code: which printers there are comes
//! from `winsafe`, the settings are changed as numbers (`Mode`), and pages
//! are painted by `zcel_io`.
//!
//! What each call relies on:
//!
//! - A [`Dc`] is made here alone and deleted once, when it is dropped. It
//!   holds a raw pointer, so it stays on the thread that made it.
//! - Text goes to Windows as UTF-16 with a zero at its end, from a buffer
//!   that lives past the call.
//! - A [`Mode`] is words, so it is aligned, and [`is_whole`] has seen that
//!   it is as long as it says before Windows reads it.
//! - A bitmap's rows are counted against its size before Windows reads
//!   them.
// The Win32 calls have no safe wrapper in the standard library, in
// `winsafe` or in the `windows` crate.
#![allow(unsafe_code)]

use std::ptr::{null, null_mut};

use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, COLORONCOLOR, CreateDCW, DEVMODEW, DIB_RGB_COLORS,
    DeleteDC, GDI_ERROR, GetDeviceCaps, HDC, HORZRES, LOGPIXELSX, LOGPIXELSY, PHYSICALHEIGHT,
    PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, RGBQUAD, ResetDCW, SRCCOPY, SetStretchBltMode,
    StretchDIBits, VERTRES,
};
use windows_sys::Win32::Graphics::Printing::{
    ClosePrinter, DocumentPropertiesW, OpenPrinterW, PRINTER_HANDLE,
};
use windows_sys::Win32::Storage::Xps::{
    DC_COLLATE, DC_COPIES, DC_DUPLEX, DC_PAPERS, DeviceCapabilitiesW,
};
use winsafe::{GetLastError, SetLastError, co};
use zcel_io::raster::{Device, Tile};

use super::{Abilities, Failure, Mode};

/// `DocumentPropertiesW` reads settings, and writes them. Never
/// `DM_IN_PROMPT`, which opens the driver's dialog.
const DM_OUT_BUFFER: u32 = 2;
const DM_IN_BUFFER: u32 = 8;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().filter(|c| *c != 0).chain([0]).collect()
}

/// The failure of the call just made on this thread.
pub(super) fn last() -> Failure {
    Failure::of(GetLastError().raw())
}

/// Makes a call of GDI's, which may fail and set no number: without this
/// the one of some call before it would be taken for the reason.
fn fresh<T>(call: impl FnOnce() -> T) -> T {
    SetLastError(co::ERROR::SUCCESS);
    call()
}

/// Whether settings are as long as they say: Windows reads the common part
/// and the driver's by the two sizes in it.
fn is_whole(mode: &Mode) -> bool {
    let size = usize::from(mode.get(68)) + usize::from(mode.get(70));
    usize::from(mode.get(68)) >= Mode::COLLATE + 2 && size <= mode.0.len() * 4
}

fn pointer(mode: &Mode) -> *const DEVMODEW {
    mode.0.as_ptr().cast()
}

/// An open printer, closed when dropped.
struct Open(PRINTER_HANDLE);

impl Open {
    fn of(name: &[u16]) -> Result<Self, Failure> {
        let mut handle = PRINTER_HANDLE::default();
        // SAFETY: `name` ends with a zero and outlives the call, `handle`
        // is written to, and no defaults are given.
        match unsafe { OpenPrinterW(name.as_ptr(), &mut handle, null()) } {
            0 => Err(last()),
            _ => Ok(Self(handle)),
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened in `of`, and closed only here.
        unsafe { ClosePrinter(self.0) };
    }
}

/// The settings a printer has for this person; with `wanted`, those merged
/// with them as the driver can. Nothing is changed for the printer.
pub(super) fn settings(printer: &str, wanted: Option<&Mode>) -> Result<Mode, Failure> {
    let name = wide(printer);
    let open = Open::of(&name)?;
    // SAFETY: without a mode this only answers how many bytes settings
    // take; both buffers may be null then.
    let bytes =
        unsafe { DocumentPropertiesW(null_mut(), open.0, name.as_ptr(), null_mut(), null(), 0) };
    let bytes = match usize::try_from(bytes) {
        Ok(bytes) if bytes > 0 => bytes,
        _ => return Err(last()),
    };
    // Room to spare, for a driver that writes more than it says.
    let mut mode = Mode(vec![0; bytes.max(Mode::SIZE).div_ceil(4) + 256]);
    let wanted = wanted.filter(|w| is_whole(w));
    let (from, how) = match wanted {
        Some(wanted) => (pointer(wanted), DM_IN_BUFFER | DM_OUT_BUFFER),
        None => (null(), DM_OUT_BUFFER),
    };
    // SAFETY: the buffer written to has more than the bytes just asked for
    // and is aligned to four; the one read is whole (`is_whole`) or null.
    let done = unsafe {
        let to = mode.0.as_mut_ptr().cast();
        DocumentPropertiesW(null_mut(), open.0, name.as_ptr(), to, from, how)
    };
    // One for done; never the answer to a dialog, as none is asked for.
    if done < 0 {
        return Err(last());
    }
    match is_whole(&mode) {
        true => Ok(mode),
        false => Err(Failure::Other(
            "its driver gave settings that make no sense.".to_owned(),
        )),
    }
}

/// What the driver of a printer says it can do.
pub(super) fn abilities(printer: &str) -> Result<Abilities, Failure> {
    let mode = settings(printer, None)?;
    let name = wide(printer);
    let ask = |what: u16, to: *mut u16| {
        // SAFETY: `name` ends with a zero; `to` is null, or for the list
        // of papers has room for as many as the driver just counted.
        unsafe { DeviceCapabilitiesW(name.as_ptr(), null(), what, to, null()) }
    };
    let count = usize::try_from(ask(DC_PAPERS, null_mut())).unwrap_or(0);
    // Room to spare, for a driver that counts wrong.
    let mut papers = vec![0_u16; count + 64];
    let filled = match count {
        0 => 0,
        _ => usize::try_from(ask(DC_PAPERS, papers.as_mut_ptr())).unwrap_or(0),
    };
    papers.truncate(filled.min(count));
    Ok(Abilities {
        copies: u32::try_from(ask(DC_COPIES, null_mut()))
            .unwrap_or(1)
            .max(1),
        collates: ask(DC_COLLATE, null_mut()) == 1,
        two_sided: ask(DC_DUPLEX, null_mut()) == 1,
        papers: papers.into_iter().map(u32::from).collect(),
        sides: mode.sides(),
    })
}

/// A device context: what is drawn on.
pub(super) struct Dc(HDC);

impl Dc {
    /// The context of a printer with these settings. Making it prints
    /// nothing.
    pub(super) fn of(printer: &str, mode: &Mode) -> Result<Self, Failure> {
        let name = wide(printer);
        let mode = if is_whole(mode) {
            pointer(mode)
        } else {
            null()
        };
        // SAFETY: the name ends with a zero, the settings are whole or
        // null, and both outlive the call.
        let dc = unsafe { CreateDCW(null(), name.as_ptr(), null(), mode) };
        if dc.is_null() {
            return Err(last());
        }
        Ok(Self(dc))
    }

    /// Gives the pages from here on other settings, between two pages.
    pub(super) fn reset(&mut self, mode: &Mode) -> Result<(), Failure> {
        if !is_whole(mode) {
            return Ok(());
        }
        // SAFETY: the context is ours and the settings are whole. Windows
        // gives the same context back, or null and leaves it as it was.
        match fresh(|| unsafe { ResetDCW(self.0, pointer(mode)) }).is_null() {
            true => Err(last()),
            false => Ok(()),
        }
    }

    pub(super) fn device(&self) -> Device {
        // SAFETY: the context is ours; the call reads a number of it.
        let of = |what: u32| unsafe { GetDeviceCaps(self.0, what as i32) }.unsigned_abs();
        Device {
            dots: (of(LOGPIXELSX), of(LOGPIXELSY)),
            area: (of(HORZRES), of(VERTRES)),
            from: (of(PHYSICALOFFSETX), of(PHYSICALOFFSETY)),
            paper: (of(PHYSICALWIDTH), of(PHYSICALHEIGHT)),
        }
    }

    /// Puts a bitmap on the page. One that is not what it says is a
    /// failure: a page with a hole in it looks like a whole one.
    pub(super) fn draw(&mut self, tile: &Tile) -> Result<(), Failure> {
        let wrong = || Failure::Other("a part of a page was not painted right.".to_owned());
        /// A bitmap's header with room for all the colours it can have.
        #[repr(C)]
        struct Info {
            header: BITMAPINFOHEADER,
            colors: [RGBQUAD; 256],
        }
        let stride = (tile.width as usize * usize::from(tile.bits)).div_ceil(32) * 4;
        let sides = [
            tile.at.0,
            tile.at.1,
            tile.covers.0,
            tile.covers.1,
            tile.width,
            tile.height,
        ]
        .map(i32::try_from);
        let [Ok(x), Ok(y), Ok(across), Ok(down), Ok(width), Ok(height)] = sides else {
            return Err(wrong());
        };
        if tile.rows.len() != stride * tile.height as usize
            || !matches!(tile.bits, 1 | 4 | 8 | 24)
            || tile.palette.len() > 256
        {
            return Err(wrong());
        }
        let mut info = Info {
            header: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // From the foot up, as every driver knows bitmaps.
                biHeight: height,
                biPlanes: 1,
                biBitCount: tile.bits,
                biCompression: BI_RGB,
                biSizeImage: tile.rows.len() as u32,
                biClrUsed: tile.palette.len() as u32,
                ..Default::default()
            },
            colors: [RGBQUAD::default(); 256],
        };
        for (to, color) in info.colors.iter_mut().zip(&tile.palette) {
            let [_, red, green, blue] = color.to_be_bytes();
            *to = RGBQUAD {
                rgbBlue: blue,
                rgbGreen: green,
                rgbRed: red,
                rgbReserved: 0,
            };
        }
        // SAFETY: the context is ours. The header is followed by all the
        // colours it says it has, and the rows are as many bytes as its
        // width, height and bits come to, checked above; both outlive the
        // call.
        let done = fresh(|| unsafe {
            SetStretchBltMode(self.0, COLORONCOLOR);
            StretchDIBits(
                self.0,
                x,
                y,
                across,
                down,
                0,
                0,
                width,
                height,
                tile.rows.as_ptr().cast(),
                (&raw const info).cast::<BITMAPINFO>(),
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        });
        if done == 0 || done == GDI_ERROR {
            return Err(last());
        }
        Ok(())
    }
}

impl Drop for Dc {
    fn drop(&mut self) {
        // SAFETY: made by this module, and deleted only here.
        unsafe { DeleteDC(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DEVMODEW_0_0, DeleteObject, SelectObject,
    };

    use super::*;

    #[test]
    fn the_settings_are_where_windows_has_them() {
        let more = offset_of!(DEVMODEW, Anonymous1);
        assert_eq!(size_of::<DEVMODEW>(), Mode::SIZE);
        assert_eq!(offset_of!(DEVMODEW, dmSize), 68);
        assert_eq!(offset_of!(DEVMODEW, dmDriverExtra), 70);
        assert_eq!(offset_of!(DEVMODEW, dmFields), Mode::FIELDS);
        let of = |at: usize| more + at;
        assert_eq!(
            of(offset_of!(DEVMODEW_0_0, dmOrientation)),
            Mode::ORIENTATION
        );
        assert_eq!(of(offset_of!(DEVMODEW_0_0, dmPaperSize)), Mode::PAPER);
        assert_eq!(of(offset_of!(DEVMODEW_0_0, dmCopies)), Mode::COPIES);
        assert_eq!(offset_of!(DEVMODEW, dmDuplex), Mode::DUPLEX);
        assert_eq!(offset_of!(DEVMODEW, dmCollate), Mode::COLLATE);
        assert_eq!(align_of::<DEVMODEW>(), 4);
    }

    #[test]
    fn settings_shorter_than_they_say_are_not_read() {
        let mut mode = Mode(vec![0; Mode::SIZE / 4]);
        assert!(!is_whole(&mode), "no size at all");
        mode.0[17] = Mode::SIZE as u32;
        assert!(is_whole(&mode));
        mode.0[17] |= 4 << 16;
        assert!(!is_whole(&mode), "four bytes of the driver's are missing");
        mode.0.push(0);
        assert!(is_whole(&mode));
    }

    /// A call that fails without a reason does not give that of another.
    #[test]
    fn an_old_error_is_not_the_reason() {
        SetLastError(co::ERROR::CANCELLED);
        assert_eq!(last(), Failure::Cancelled);
        assert_ne!(fresh(last), Failure::Cancelled);
    }

    /// Windows puts each kind of bitmap where and as it should be: on a
    /// picture in memory, which no printer has to do with.
    #[test]
    fn bitmaps_come_out_as_they_were_painted() {
        const SIDE: usize = 40;
        let mut bits = null_mut();
        let header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIDE as i32,
                biHeight: -(SIDE as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a context and a picture of the test's own; `bits` points
        // to its SIDE by SIDE words until it is deleted at the end.
        let (mut dc, picture, before) = unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let picture = CreateDIBSection(dc, &header, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            assert!(!picture.is_null());
            let before = SelectObject(dc, picture);
            (Dc(dc), picture, before)
        };
        let read = |x: usize, y: usize| {
            // SAFETY: as above, and the place is within the picture.
            assert!(x < SIDE && y < SIDE);
            unsafe { *bits.cast::<u32>().add(y * SIDE + x) & 0xff_ffff }
        };
        // Three dots by two, the first black, the last in the third colour
        // or the second.
        let tile = |bits: u16, palette: &[u32], rows: &[[u8; 3]; 2], twice: u32| {
            let stride = (3 * usize::from(bits)).div_ceil(32) * 4;
            let mut packed = vec![0_u8; stride * 2];
            for (row, places) in rows.iter().rev().enumerate() {
                for (x, place) in places.iter().enumerate() {
                    let row = &mut packed[row * stride..][..stride];
                    if bits == 24 {
                        let [_, r, g, b] = palette[usize::from(*place)].to_be_bytes();
                        row[x * 3..x * 3 + 3].copy_from_slice(&[b, g, r]);
                    } else {
                        let bits = usize::from(bits);
                        row[x * bits / 8] |= place << (8 - bits - x * bits % 8);
                    }
                }
            }
            Tile {
                at: (5, 7),
                covers: (3 * twice, 2 * twice),
                width: 3,
                height: 2,
                bits,
                palette: if bits == 24 { vec![] } else { palette.to_vec() },
                rows: packed,
            }
        };
        let colors = [0xff_ffff, 0x10_2030, 0xc0_4000];
        for (bits, last) in [(1, 1), (4, 2), (8, 2), (24, 2)] {
            for twice in [1, 2] {
                let rows = [[1, 0, 1], [0, 1, last]];
                let tile = tile(bits, &colors[..=usize::from(last)], &rows, twice);
                dc.draw(&tile).unwrap();
                for (y, row) in rows.iter().enumerate() {
                    for (x, place) in row.iter().enumerate() {
                        let color = colors[usize::from(*place)];
                        assert_eq!(tile.color(x as u32, y as u32), color);
                        let twice = twice as usize;
                        let seen = read(5 + x * twice, 7 + y * twice);
                        assert_eq!(seen, color, "{bits} bits, {x}, {y}");
                        let end = twice - 1;
                        let seen = read(5 + x * twice + end, 7 + y * twice + end);
                        assert_eq!(seen, color, "{bits} bits, {x}, {y}, its end");
                    }
                }
            }
        }
        // One whose rows are not all there is not drawn, and that is said.
        let mut short = tile(8, &colors, &[[2; 3]; 2], 1);
        short.rows.pop();
        assert!(dc.draw(&short).is_err());
        assert_eq!(read(5, 7), colors[1]);
        // SAFETY: the picture is let go by the context before it is deleted.
        unsafe {
            SelectObject(dc.0, before);
            DeleteObject(picture);
        }
    }
}

/// The calls that give a printer a job, kept out of every build that tests
/// or pictures zcel.
#[cfg(not(any(test, feature = "shots")))]
mod job {
    use windows_sys::Win32::Storage::Xps::{
        AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage,
    };

    use super::{Dc, Failure, fresh, last, null, wide};

    impl Dc {
        fn checked(done: i32) -> Result<(), Failure> {
            // Zero or less for a failure.
            if done > 0 { Ok(()) } else { Err(last()) }
        }

        pub(in super::super) fn start(&mut self, title: &str) -> Result<(), Failure> {
            let title = wide(title);
            let about = DOCINFOW {
                cbSize: size_of::<DOCINFOW>() as i32,
                lpszDocName: title.as_ptr(),
                lpszOutput: null(),
                lpszDatatype: null(),
                fwType: 0,
            };
            // SAFETY: the context is ours; the title ends with a zero and
            // outlives the call.
            Self::checked(fresh(|| unsafe { StartDocW(self.0, &about) }))
        }

        pub(in super::super) fn start_page(&mut self) -> Result<(), Failure> {
            // SAFETY: the context is ours, as in the three below.
            Self::checked(fresh(|| unsafe { StartPage(self.0) }))
        }

        pub(in super::super) fn end_page(&mut self) -> Result<(), Failure> {
            // SAFETY: see `start_page`.
            Self::checked(fresh(|| unsafe { EndPage(self.0) }))
        }

        pub(in super::super) fn end(&mut self) -> Result<(), Failure> {
            // SAFETY: see `start_page`.
            Self::checked(fresh(|| unsafe { EndDoc(self.0) }))
        }

        pub(in super::super) fn take_back(&mut self) {
            // SAFETY: see `start_page`.
            unsafe { AbortDoc(self.0) };
        }
    }
}
