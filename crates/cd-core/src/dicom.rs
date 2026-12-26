//! DICOM pictures as 24.3's imaging reads them (BitmapDicom / DicomHelper): the photometric interpretation
//! (MONOCHROME1, MONOCHROME2 or RGB), 8 or 16 bits allocated with 8, 12 or 16 stored, the rows and columns, then
//! the pixels as 16-bit grey values (RGB averaged to grey). Read here with a small reader of our own for the
//! uncompressed transfer syntaxes (implicit and explicit little endian, explicit big endian) and baseline JPEG;
//! 24.3's codecs also decompress JPEG lossless, JPEG 2000 and RLE, which are refused here (None).

/// BitmapDicom: the raw 16-bit data before windowing.
#[derive(Clone, Debug, Default)]
pub struct BitmapDicom {
    pub data: Vec<u16>,
    pub width: i32,
    pub height: i32,
    pub bits_allocated: u16,
    pub bits_stored: u16,
    pub windowing_min: i32,
    pub windowing_max: i32,
    pub photometric: Photometric,
}

/// EnumDicomPhotometricInterp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Photometric {
    #[default]
    None,
    Monochrome1,
    Monochrome2,
    Rgb,
}

#[derive(Clone, Copy, PartialEq)]
enum Syntax {
    ImplicitLe,
    ExplicitLe,
    ExplicitBe,
    JpegBaseline,
    Other,
}

struct Reader<'a> {
    b: &'a [u8],
}

impl Reader<'_> {
    fn u16(&self, at: usize, be: bool) -> Option<u16> {
        let s = self.b.get(at..at + 2)?;
        Some(if be { u16::from_be_bytes([s[0], s[1]]) } else { u16::from_le_bytes([s[0], s[1]]) })
    }
    fn u32(&self, at: usize, be: bool) -> Option<u32> {
        let s = self.b.get(at..at + 4)?;
        Some(if be { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) })
    }
}

/// One element's header: tag, VR (empty when implicit), value length (None for undefined), where the value starts.
struct Head {
    group: u16,
    elem: u16,
    len: Option<u32>,
    start: usize,
}

const LONG_VRS: [&[u8; 2]; 13] = [b"OB", b"OW", b"OF", b"SQ", b"UT", b"UN", b"OD", b"OL", b"UC", b"UR", b"OV", b"SV", b"UV"];

fn head(r: &Reader, at: usize, explicit: bool, be: bool) -> Option<Head> {
    let group = r.u16(at, be)?;
    let elem = r.u16(at + 2, be)?;
    // Item and delimiter tags are always without a VR.
    if group == 0xFFFE || !explicit {
        let len = r.u32(at + 4, be)?;
        return Some(Head { group, elem, len: (len != u32::MAX).then_some(len), start: at + 8 });
    }
    let vr = [*r.b.get(at + 4)?, *r.b.get(at + 5)?];
    if LONG_VRS.contains(&&vr) {
        let len = r.u32(at + 8, be)?;
        Some(Head { group, elem, len: (len != u32::MAX).then_some(len), start: at + 12 })
    } else {
        Some(Head { group, elem, len: Some(r.u16(at + 6, be)? as u32), start: at + 8 })
    }
}

/// Skips an undefined-length value (a sequence or encapsulated pixel data) up to its delimiter; gives the position
/// after it.
fn skip_undefined(r: &Reader, mut at: usize, explicit: bool, be: bool, depth: u32) -> Option<usize> {
    if depth > 32 {
        return None;
    }
    loop {
        let h = head(r, at, explicit, be)?;
        if h.group == 0xFFFE && h.elem == 0xE0DD {
            return Some(h.start);
        }
        at = match h.len {
            Some(n) => h.start.checked_add(n as usize)?,
            None => skip_undefined(r, h.start, explicit, be, depth + 1)?,
        };
        if at > r.b.len() {
            return None;
        }
    }
}

/// The values 24.3 reads from the data set, and the pixel bytes (or the first JPEG fragment).
#[derive(Default)]
struct Found {
    photometric: String,
    samples: u16,
    rows: u16,
    cols: u16,
    bits_allocated: u16,
    bits_stored: u16,
    high_bit: Option<u16>,
    signed: u16,
    planar: u16,
    pixels: Option<Vec<u8>>,
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim_matches(|c: char| c == ' ' || c == '\0').to_string()
}

fn parse(bytes: &[u8]) -> Option<(Found, Syntax)> {
    let r = Reader { b: bytes };
    let mut at = if bytes.len() >= 132 && &bytes[128..132] == b"DICM" { 132 } else { 0 };
    // The file meta group: explicit VR little endian.
    let mut syntax = Syntax::ImplicitLe;
    let mut saw_meta = false;
    while let Some(h) = head(&r, at, true, false) {
        if h.group != 0x0002 {
            break;
        }
        saw_meta = true;
        let n = h.len? as usize;
        if h.elem == 0x0010 {
            let uid = text(bytes.get(h.start..h.start + n)?);
            syntax = match uid.as_str() {
                "1.2.840.10008.1.2" => Syntax::ImplicitLe,
                "1.2.840.10008.1.2.1" => Syntax::ExplicitLe,
                "1.2.840.10008.1.2.2" => Syntax::ExplicitBe,
                "1.2.840.10008.1.2.4.50" => Syntax::JpegBaseline,
                _ => Syntax::Other,
            };
        }
        at = h.start + n;
    }
    if !saw_meta && at == 0 {
        // No preamble or meta group: guess explicit when the bytes after the first tag look like a VR.
        let vr = bytes.get(4..6)?;
        syntax = if vr.iter().all(|c| c.is_ascii_uppercase()) { Syntax::ExplicitLe } else { Syntax::ImplicitLe };
    }
    let (explicit, be) = match syntax {
        Syntax::ImplicitLe => (false, false),
        Syntax::ExplicitBe => (true, true),
        _ => (true, false),
    };
    let mut f = Found { samples: 1, ..Default::default() };
    let us = |h: &Head| r.u16(h.start, be);
    while at < bytes.len() {
        let Some(h) = head(&r, at, explicit, be) else { break };
        match (h.group, h.elem) {
            (0x0028, 0x0002) => f.samples = us(&h)?,
            (0x0028, 0x0004) => f.photometric = text(bytes.get(h.start..h.start + h.len? as usize)?),
            (0x0028, 0x0006) => f.planar = us(&h)?,
            (0x0028, 0x0010) => f.rows = us(&h)?,
            (0x0028, 0x0011) => f.cols = us(&h)?,
            (0x0028, 0x0100) => f.bits_allocated = us(&h)?,
            (0x0028, 0x0101) => f.bits_stored = us(&h)?,
            (0x0028, 0x0102) => f.high_bit = us(&h),
            (0x0028, 0x0103) => f.signed = us(&h)?,
            (0x7FE0, 0x0010) => {
                match h.len {
                    Some(n) => f.pixels = Some(bytes.get(h.start..h.start + n as usize)?.to_vec()),
                    None => {
                        // Encapsulated: the offset table item, then the fragments; a single frame's fragments joined.
                        let mut p = h.start;
                        let mut frags: Vec<u8> = vec![];
                        let mut first = true;
                        loop {
                            let it = head(&r, p, false, false)?;
                            if it.group == 0xFFFE && it.elem == 0xE0DD {
                                break;
                            }
                            let n = it.len? as usize;
                            if !first {
                                frags.extend_from_slice(bytes.get(it.start..it.start + n)?);
                            }
                            first = false;
                            p = it.start + n;
                        }
                        f.pixels = Some(frags);
                    }
                }
                break;
            }
            _ => {}
        }
        at = match h.len {
            Some(n) => h.start + n as usize,
            None => skip_undefined(&r, h.start, explicit, be, 0)?,
        };
    }
    Some((f, syntax))
}

/// DicomHelper.GetFromStream: None when the picture is in a form 24.3 does not read (or this reader can't).
pub fn read(bytes: &[u8]) -> Option<BitmapDicom> {
    let (f, syntax) = parse(bytes)?;
    let photometric = match f.photometric.as_str() {
        "MONOCHROME1" => Photometric::Monochrome1,
        "MONOCHROME2" => Photometric::Monochrome2,
        "RGB" => Photometric::Rgb,
        _ => return None,
    };
    if f.bits_allocated != 16 && f.bits_allocated != 8 {
        return None;
    }
    if ![12, 8, 16].contains(&f.bits_stored) {
        return None;
    }
    if f.rows == 0 || f.cols == 0 {
        return None;
    }
    let (w, h) = (f.cols as usize, f.rows as usize);
    let n = w * h;
    let pixels = f.pixels?;
    let be = syntax == Syntax::ExplicitBe;
    let mut data = vec![0u16; n];
    let rgb = f.samples == 3;
    match syntax {
        Syntax::Other => return None,
        Syntax::JpegBaseline => {
            let img = image::load_from_memory_with_format(&pixels, image::ImageFormat::Jpeg).ok()?;
            if img.width() as usize != w || img.height() as usize != h {
                return None;
            }
            if rgb {
                let c = img.to_rgb8();
                for (i, p) in c.pixels().enumerate() {
                    data[i] = ((p[0] as i32 + p[1] as i32 + p[2] as i32) / 3) as u16;
                }
            } else {
                let g = img.to_luma8();
                for (i, p) in g.pixels().enumerate() {
                    data[i] = p[0] as u16;
                }
            }
        }
        _ => {
            if rgb {
                // ColorPixelData24 (planar data made interleaved first).
                if f.bits_allocated != 8 || pixels.len() < n * 3 {
                    return None;
                }
                for (i, v) in data.iter_mut().enumerate() {
                    let (r, g, b) = if f.planar == 1 { (pixels[i], pixels[n + i], pixels[2 * n + i]) } else { (pixels[i * 3], pixels[i * 3 + 1], pixels[i * 3 + 2]) };
                    *v = ((r as i32 + g as i32 + b as i32) / 3) as u16;
                }
            } else if f.samples != 1 {
                return None;
            } else if f.bits_allocated == 8 {
                // GrayscalePixelDataU8.
                if pixels.len() < n {
                    return None;
                }
                for (i, v) in data.iter_mut().enumerate() {
                    *v = pixels[i] as u16;
                }
            } else {
                // GrayscalePixelDataU16; a signed picture is GrayscalePixelDataS16, which 24.3 refuses.
                if f.signed != 0 || pixels.len() < n * 2 {
                    return None;
                }
                let high = f.high_bit.unwrap_or(f.bits_stored.saturating_sub(1)).min(15);
                let mask: u32 = (1u32 << (high as u32 + 1)) - 1;
                for (i, v) in data.iter_mut().enumerate() {
                    let raw = if be { u16::from_be_bytes([pixels[i * 2], pixels[i * 2 + 1]]) } else { u16::from_le_bytes([pixels[i * 2], pixels[i * 2 + 1]]) };
                    *v = if f.bits_stored < 16 { (raw as u32 & mask) as u16 } else { raw };
                }
            }
        }
    }
    let bits_allocated = if rgb { 8 } else { f.bits_allocated };
    Some(BitmapDicom { data, width: w as i32, height: h as i32, bits_allocated, bits_stored: f.bits_stored, windowing_min: 0, windowing_max: 0, photometric })
}

/// DicomHelper.ApplyWindowing: the 16-bit data to an opaque grey picture by the windowing range.
pub fn apply_windowing(b: &BitmapDicom, min: i32, max: i32) -> image::RgbaImage {
    let mut out = image::RgbaImage::new(b.width.max(1) as u32, b.height.max(1) as u32);
    for (i, p) in out.pixels_mut().enumerate() {
        let Some(&raw) = b.data.get(i) else { break };
        let mut f = raw as f32;
        if b.bits_allocated == 16 {
            f /= 16.0;
        }
        let v: u8 = if f < min as f32 {
            0
        } else if f > max as f32 {
            255
        } else if b.bits_allocated == 8 {
            f as u8
        } else {
            let q: f32 = 255.0 * (f - min as f32) / (max - min) as f32;
            (q as f64).round_ties_even() as i64 as u8
        };
        *p = image::Rgba([v, v, v, 255]);
    }
    out
}

/// DicomHelper.CalculateWindowingOnImport.
pub fn calculate_windowing_on_import(b: &mut BitmapDicom) {
    if b.bits_allocated == 8 {
        b.windowing_max = 255;
        return;
    }
    if b.bits_stored == 16 {
        b.windowing_max = 4095;
        return;
    }
    let mut hist = vec![0i32; 4096];
    for &v in &b.data {
        // histogram[raw] in 24.3; a value past 4095 would throw there.
        if let Some(h) = hist.get_mut(v as usize) {
            *h += 1;
        }
    }
    let index_of = |h: &[i32], v: i32| h.iter().position(|&x| x == v).unwrap_or(0);
    let max = *hist.iter().max().unwrap_or(&0);
    let black = index_of(&hist, max);
    if black < 100 {
        hist[black] = 0;
    }
    let max = *hist.iter().max().unwrap_or(&0);
    let peak = index_of(&hist, max);
    let win_min = |h: &[i32]| (0..=peak).rev().find(|&i| h[i] < 150).map_or(0, |i| (i / 16) as i32);
    let win_max = |h: &[i32]| (peak..h.len()).find(|&i| h[i] < 150).map_or(4095, |i| (i / 16) as i32);
    if b.photometric == Photometric::Monochrome1 {
        b.windowing_min = win_max(&hist);
        if b.windowing_min == 4095 {
            b.windowing_min = 0;
        }
        b.windowing_max = win_min(&hist);
        if b.windowing_max == 0 {
            b.windowing_max = 4095;
        }
    } else {
        b.windowing_min = win_min(&hist);
        b.windowing_max = win_max(&hist);
    }
}

/// Whether a document's file is a DICOM picture (24.3 checks the name's ending).
pub fn is_dicom_name(name: &str) -> bool {
    name.to_lowercase().ends_with(".dcm")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny explicit-little-endian file: 4x2, 16 bits allocated, 12 stored.
    pub(crate) fn sample(values: &[u16], w: u16, h: u16) -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b.extend_from_slice(b"DICM");
        let el = |b: &mut Vec<u8>, g: u16, e: u16, vr: &[u8; 2], val: &[u8]| {
            b.extend_from_slice(&g.to_le_bytes());
            b.extend_from_slice(&e.to_le_bytes());
            b.extend_from_slice(vr);
            if LONG_VRS.contains(&vr) {
                b.extend_from_slice(&[0, 0]);
                b.extend_from_slice(&(val.len() as u32).to_le_bytes());
            } else {
                b.extend_from_slice(&(val.len() as u16).to_le_bytes());
            }
            b.extend_from_slice(val);
        };
        el(&mut b, 2, 0x10, b"UI", b"1.2.840.10008.1.2.1\0");
        el(&mut b, 0x28, 2, b"US", &1u16.to_le_bytes());
        el(&mut b, 0x28, 4, b"CS", b"MONOCHROME2 ");
        el(&mut b, 0x28, 0x10, b"US", &h.to_le_bytes());
        el(&mut b, 0x28, 0x11, b"US", &w.to_le_bytes());
        el(&mut b, 0x28, 0x100, b"US", &16u16.to_le_bytes());
        el(&mut b, 0x28, 0x101, b"US", &12u16.to_le_bytes());
        el(&mut b, 0x28, 0x102, b"US", &11u16.to_le_bytes());
        el(&mut b, 0x28, 0x103, b"US", &0u16.to_le_bytes());
        let px: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        el(&mut b, 0x7FE0, 0x10, b"OW", &px);
        b
    }

    #[test]
    fn reads_and_windows() {
        let b = read(&sample(&[0, 160, 1600, 4095, 800, 3200, 16, 4000], 4, 2)).unwrap();
        assert_eq!((b.width, b.height, b.bits_allocated, b.bits_stored), (4, 2, 16, 12));
        assert_eq!(b.photometric, Photometric::Monochrome2);
        let img = apply_windowing(&b, 10, 200);
        assert_eq!(img.get_pixel(0, 0)[0], 0);
        assert_eq!(img.get_pixel(3, 0)[0], 255);
        // 1600/16 = 100: 255*(90)/190 = 120.79 -> 121.
        assert_eq!(img.get_pixel(2, 0)[0], 121);
    }
}
