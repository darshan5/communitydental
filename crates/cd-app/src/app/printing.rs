//! Printing laid-out pages (cd_core::sheets_print) on Windows, as 24.3's ODprintout/PrinterL do it: the printer set
//! for the situation or the Windows default, the print dialog when the printer is set to ask, the page turned for
//! landscape, label sheets on paper of their own size, and every page drawn with GDI from the page's top left
//! corner (PrintoutOrigin.AtMargin with no margins). Tests set a hook that records the jobs instead.
use cd_core::sheets_print::{Doc, Op, PrintTarget};
use std::sync::Mutex;

/// A print job as the test hook records it.
#[derive(Clone, Debug, PartialEq)]
pub struct Recorded {
    pub title: String,
    pub pages: usize,
    pub copies: u32,
    pub printer: Option<String>,
    pub landscape: bool,
}

/// While Some, jobs are recorded here and nothing is sent to a printer (and files aren't opened).
pub static HOOK: Mutex<Option<Vec<Recorded>>> = Mutex::new(None);

/// Tests that set the hook take turns on this, so one test clearing the hook can't let another's job reach a real
/// printer.
/// Test lock order everywhere: setup_prefs::prefs_test::TURN, then setup_sheets::sheets_test::TURN, then this one.
pub static TEST_TURN: Mutex<()> = Mutex::new(());

/// Files the test hook would have opened.
pub static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn hooked() -> bool {
    HOOK.lock().map(|h| h.is_some()).unwrap_or(false)
}

/// The paper for a job: None for the printer's own, or a size in 1/100 inch (label sheets).
#[derive(Clone, Copy, Debug, Default)]
pub struct Paper {
    pub size: Option<(i32, i32)>,
    pub landscape: bool,
}

/// What became of a print job.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Printed,
    /// The print dialog was cancelled.
    Cancelled,
}

/// ODprintout.HasValidSettings: the print spooler running and a printer installed; the error message otherwise.
pub fn check() -> Result<(), String> {
    if hooked() {
        return Ok(());
    }
    if !spooler_running() {
        return Err("Error: No active print spooler service found.".into());
    }
    if installed().is_empty() {
        return Err("Error: No printers installed.".into());
    }
    Ok(())
}

/// Opens a file with its program (Process.Start), or records it under the test hook.
pub fn open_file(path: &str) -> Result<(), String> {
    if hooked() {
        OPENED.lock().unwrap().push(path.to_string());
        return Ok(());
    }
    open_with_shell(path)
}

/// Prints the pages `copies` times. `target` from Session::print_target; `log` runs once the printer is chosen
/// (24.3 writes its Printing log entry there).
pub fn print(doc: &Doc, title: &str, copies: u32, target: &PrintTarget, paper: Paper, log: &mut dyn FnMut() -> Result<(), String>) -> Result<Outcome, String> {
    if let Some(h) = HOOK.lock().unwrap().as_mut() {
        h.push(Recorded { title: title.to_string(), pages: doc.pages.len(), copies, printer: target.printer.clone(), landscape: paper.landscape });
        log()?;
        return Ok(Outcome::Printed);
    }
    print_windows(doc, title, copies, target, paper, log)
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The printers installed on this computer (PrinterSettings.InstalledPrinters).
#[cfg(windows)]
pub fn installed() -> Vec<String> {
    use windows_sys::Win32::Graphics::Printing::*;
    let mut needed = 0u32;
    let mut count = 0u32;
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    unsafe {
        EnumPrintersW(flags, std::ptr::null(), 4, std::ptr::null_mut(), 0, &mut needed, &mut count);
        if needed == 0 {
            return vec![];
        }
        let mut buf = vec![0u8; needed as usize];
        if EnumPrintersW(flags, std::ptr::null(), 4, buf.as_mut_ptr(), needed, &mut needed, &mut count) == 0 {
            return vec![];
        }
        let infos = std::slice::from_raw_parts(buf.as_ptr() as *const PRINTER_INFO_4W, count as usize);
        infos.iter().map(|i| from_wide(i.pPrinterName)).collect()
    }
}

#[cfg(not(windows))]
pub fn installed() -> Vec<String> {
    vec![]
}

#[cfg(windows)]
unsafe fn from_wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
}

#[cfg(windows)]
fn spooler_running() -> bool {
    use windows_sys::Win32::System::Services::*;
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return true; // Can't tell: let printing report its own error.
        }
        let name = wide("Spooler");
        let svc = OpenServiceW(scm, name.as_ptr(), SERVICE_QUERY_STATUS);
        let mut running = false;
        if !svc.is_null() {
            let mut st: SERVICE_STATUS = std::mem::zeroed();
            if QueryServiceStatus(svc, &mut st) != 0 {
                running = st.dwCurrentState == SERVICE_RUNNING;
            }
            CloseServiceHandle(svc);
        }
        CloseServiceHandle(scm);
        running
    }
}

#[cfg(not(windows))]
fn spooler_running() -> bool {
    false
}

#[cfg(windows)]
fn open_with_shell(path: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let (op, file) = (wide("open"), wide(path));
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
    if (r as isize) <= 32 {
        return Err("Unable to open the file.".into());
    }
    Ok(())
}

#[cfg(not(windows))]
fn open_with_shell(_path: &str) -> Result<(), String> {
    Err("Unable to open the file.".into())
}

#[cfg(windows)]
fn default_printer() -> Option<String> {
    use windows_sys::Win32::Graphics::Printing::GetDefaultPrinterW;
    let mut n = 0u32;
    unsafe {
        GetDefaultPrinterW(std::ptr::null_mut(), &mut n);
        if n == 0 {
            return None;
        }
        let mut buf = vec![0u16; n as usize];
        if GetDefaultPrinterW(buf.as_mut_ptr(), &mut n) == 0 {
            return None;
        }
        Some(from_wide(buf.as_ptr()))
    }
}

/// The printer's settings with the orientation and paper size set.
#[cfg(windows)]
fn devmode(printer: &str, paper: Paper) -> Option<Vec<u8>> {
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Graphics::Printing::*;
    let name = wide(printer);
    unsafe {
        let mut h: PRINTER_HANDLE = std::mem::zeroed();
        if OpenPrinterW(name.as_ptr(), &mut h, std::ptr::null()) == 0 {
            return None;
        }
        let size = DocumentPropertiesW(std::ptr::null_mut(), h, name.as_ptr(), std::ptr::null_mut(), std::ptr::null(), 0);
        if size <= 0 {
            ClosePrinter(h);
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let dm = buf.as_mut_ptr() as *mut DEVMODEW;
        if DocumentPropertiesW(std::ptr::null_mut(), h, name.as_ptr(), dm, std::ptr::null(), DM_OUT_BUFFER) < 0 {
            ClosePrinter(h);
            return None;
        }
        set_paper(dm, paper);
        DocumentPropertiesW(std::ptr::null_mut(), h, name.as_ptr(), dm, dm, DM_IN_BUFFER | DM_OUT_BUFFER);
        ClosePrinter(h);
        Some(buf)
    }
}

#[cfg(windows)]
unsafe fn set_paper(dm: *mut windows_sys::Win32::Graphics::Gdi::DEVMODEW, paper: Paper) {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        (*dm).Anonymous1.Anonymous1.dmOrientation = if paper.landscape { DMORIENT_LANDSCAPE as i16 } else { DMORIENT_PORTRAIT as i16 };
        (*dm).dmFields |= DM_ORIENTATION;
        if let Some((w, h)) = paper.size {
            // PaperSize("Default", width, height) in 1/100 inch; the settings take tenths of a millimetre.
            (*dm).Anonymous1.Anonymous1.dmPaperSize = 256; // DMPAPER_USER
            (*dm).Anonymous1.Anonymous1.dmPaperWidth = (w as f64 * 0.254).round() as i16;
            (*dm).Anonymous1.Anonymous1.dmPaperLength = (h as f64 * 0.254).round() as i16;
            (*dm).dmFields |= DM_PAPERSIZE | DM_PAPERWIDTH | DM_PAPERLENGTH;
        }
    }
}

#[cfg(windows)]
fn print_windows(doc: &Doc, title: &str, copies: u32, target: &PrintTarget, paper: Paper, log: &mut dyn FnMut() -> Result<(), String>) -> Result<Outcome, String> {
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Storage::Xps::*;
    use windows_sys::Win32::System::Memory::*;
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let hdc: HDC;
    let mut copies = copies;
    unsafe {
        if target.prompt {
            // The print dialog (PrinterL.SetPrinter's PrintDialog), starting on the chosen printer.
            let mut pd: PRINTDLGW = std::mem::zeroed();
            pd.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
            pd.Flags = PD_RETURNDC | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
            pd.nCopies = copies.max(1) as u16;
            if let Some(dm) = target.printer.as_deref().and_then(|p| devmode(p, paper)) {
                let g = GlobalAlloc(GMEM_MOVEABLE, dm.len());
                if !g.is_null() {
                    let p = GlobalLock(g) as *mut u8;
                    std::ptr::copy_nonoverlapping(dm.as_ptr(), p, dm.len());
                    GlobalUnlock(g);
                    pd.hDevMode = g;
                }
            }
            if PrintDlgW(&mut pd) == 0 || pd.hDC.is_null() {
                if !pd.hDevMode.is_null() {
                    GlobalFree(pd.hDevMode);
                }
                if !pd.hDevNames.is_null() {
                    GlobalFree(pd.hDevNames);
                }
                return Ok(Outcome::Cancelled);
            }
            hdc = pd.hDC;
            if !pd.hDevMode.is_null() {
                let dm = GlobalLock(pd.hDevMode) as *mut DEVMODEW;
                if !dm.is_null() {
                    set_paper(dm, paper);
                    ResetDCW(hdc, dm);
                    GlobalUnlock(pd.hDevMode);
                }
                GlobalFree(pd.hDevMode);
            }
            if !pd.hDevNames.is_null() {
                GlobalFree(pd.hDevNames);
            }
            copies = copies.max(1);
        } else {
            let Some(name) = target.printer.clone().or_else(default_printer) else { return Err("Error: Printer name not found.".into()) };
            let dm = devmode(&name, paper);
            let wname = wide(&name);
            let driver = wide("WINSPOOL");
            hdc = CreateDCW(driver.as_ptr(), wname.as_ptr(), std::ptr::null(), dm.as_ref().map_or(std::ptr::null(), |d| d.as_ptr() as *const DEVMODEW));
            if hdc.is_null() {
                return Err("Error: An error occurred while attempting to connect to the printer.".into());
            }
        }
        if let Err(e) = log() {
            DeleteDC(hdc);
            return Err(e);
        }
        let wtitle = wide(title);
        let out = target.file.as_deref().map(wide);
        let di = DOCINFOW {
            cbSize: std::mem::size_of::<DOCINFOW>() as i32,
            lpszDocName: wtitle.as_ptr(),
            lpszOutput: out.as_ref().map_or(std::ptr::null(), |o| o.as_ptr()),
            lpszDatatype: std::ptr::null(),
            fwType: 0,
        };
        if StartDocW(hdc, &di) <= 0 {
            DeleteDC(hdc);
            return Err("Error: An error occurred while attempting to connect to the printer.".into());
        }
        let dpi_x = GetDeviceCaps(hdc, LOGPIXELSX as i32) as f32;
        let dpi_y = GetDeviceCaps(hdc, LOGPIXELSY as i32) as f32;
        let off_x = GetDeviceCaps(hdc, PHYSICALOFFSETX as i32) as f32;
        let off_y = GetDeviceCaps(hdc, PHYSICALOFFSETY as i32) as f32;
        let dev = |x: f32, y: f32| ((x * dpi_x / 72.0 - off_x).round() as i32, (y * dpi_y / 72.0 - off_y).round() as i32);
        let color = |c: [u8; 3]| c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16;
        for _ in 0..copies.max(1) {
            for page in &doc.pages {
                StartPage(hdc);
                SetBkMode(hdc, TRANSPARENT as i32);
                for op in &page.ops {
                    match op {
                        Op::Text(t) => {
                            let saved = SaveDC(hdc);
                            if let Some([x, y, w, h]) = t.clip {
                                let (l, tp) = dev(x, y);
                                let (r, b) = dev(x + w, y + h);
                                IntersectClipRect(hdc, l, tp, r, b);
                            }
                            let face = wide(&t.font);
                            let font = CreateFontW(-((t.size * dpi_y / 72.0).round() as i32), 0, 0, 0, if t.bold { 700 } else { 400 }, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
                            let old = SelectObject(hdc, font as _);
                            SetTextColor(hdc, color(t.color));
                            SetTextAlign(hdc, TA_BASELINE | TA_LEFT);
                            let (x, y) = dev(t.x, t.y);
                            let text: Vec<u16> = t.text.encode_utf16().collect();
                            match &t.advances {
                                Some(adv) => {
                                    // GDI+'s spacing, each character placed from the run's start.
                                    let mut dx: Vec<i32> = vec![];
                                    let mut at = 0.0f32;
                                    let mut prev = 0i32;
                                    for (ch, a) in t.text.chars().zip(adv) {
                                        at += a * dpi_x / 72.0;
                                        let next = at.round() as i32;
                                        dx.push(next - prev);
                                        if ch.len_utf16() == 2 {
                                            dx.push(0);
                                        }
                                        prev = next;
                                    }
                                    ExtTextOutW(hdc, x, y, 0, std::ptr::null(), text.as_ptr(), text.len() as u32, dx.as_ptr());
                                }
                                None => {
                                    TextOutW(hdc, x, y, text.as_ptr(), text.len() as i32);
                                }
                            }
                            SelectObject(hdc, old);
                            DeleteObject(font as _);
                            RestoreDC(hdc, saved);
                        }
                        Op::Line { x1, y1, x2, y2, width, color: c } => {
                            let pen = pen(*width * dpi_x / 72.0, color(*c));
                            let old = SelectObject(hdc, pen as _);
                            let (a, b) = dev(*x1, *y1);
                            let (cx, cy) = dev(*x2, *y2);
                            MoveToEx(hdc, a, b, std::ptr::null_mut());
                            LineTo(hdc, cx, cy);
                            SelectObject(hdc, old);
                            DeleteObject(pen as _);
                        }
                        Op::Rect { x, y, w, h, width, color: c } => {
                            let pen = pen(*width * dpi_x / 72.0, color(*c));
                            let old = SelectObject(hdc, pen as _);
                            let oldb = SelectObject(hdc, GetStockObject(NULL_BRUSH));
                            let (l, tp) = dev(*x, *y);
                            let (r, b) = dev(x + w, y + h);
                            Rectangle(hdc, l, tp, r, b);
                            SelectObject(hdc, oldb);
                            SelectObject(hdc, old);
                            DeleteObject(pen as _);
                        }
                        Op::Fill { x, y, w, h, color: c, .. } => {
                            let br = CreateSolidBrush(color(*c));
                            let (l, tp) = dev(*x, *y);
                            let (r, b) = dev(x + w, y + h);
                            let rc = RECT { left: l, top: tp, right: r, bottom: b };
                            FillRect(hdc, &rc, br);
                            DeleteObject(br as _);
                        }
                        Op::Image { x, y, w, h, image } => {
                            // Composited over white, bottom-up rows not needed: a top-down 32-bit picture.
                            let (iw, ih) = (image.width() as i32, image.height() as i32);
                            let mut bgra = Vec::with_capacity((iw * ih * 4) as usize);
                            for p in image.pixels() {
                                let a = p[3] as u32;
                                let mix = |v: u8| ((v as u32 * a + 255 * (255 - a)) / 255) as u8;
                                bgra.extend_from_slice(&[mix(p[2]), mix(p[1]), mix(p[0]), 0]);
                            }
                            let mut bi: BITMAPINFO = std::mem::zeroed();
                            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                            bi.bmiHeader.biWidth = iw;
                            bi.bmiHeader.biHeight = -ih;
                            bi.bmiHeader.biPlanes = 1;
                            bi.bmiHeader.biBitCount = 32;
                            bi.bmiHeader.biCompression = BI_RGB;
                            let (l, tp) = dev(*x, *y);
                            let (r, b) = dev(x + w, y + h);
                            SetStretchBltMode(hdc, HALFTONE);
                            StretchDIBits(hdc, l, tp, r - l, b - tp, 0, 0, iw, ih, bgra.as_ptr() as _, &bi, DIB_RGB_COLORS, SRCCOPY);
                        }
                        Op::Strokes { strokes, width, color: c, clip } => {
                            let saved = SaveDC(hdc);
                            let (l, tp) = dev(clip[0], clip[1]);
                            let (r, b) = dev(clip[0] + clip[2], clip[1] + clip[3]);
                            IntersectClipRect(hdc, l, tp, r, b);
                            let pen = pen(*width * dpi_x / 72.0, color(*c));
                            let old = SelectObject(hdc, pen as _);
                            for s in strokes {
                                let pts: Vec<POINT> = s.iter().map(|&(x, y)| {
                                    let (a, b) = dev(x, y);
                                    POINT { x: a, y: b }
                                }).collect();
                                if pts.len() > 1 {
                                    Polyline(hdc, pts.as_ptr(), pts.len() as i32);
                                }
                            }
                            SelectObject(hdc, old);
                            DeleteObject(pen as _);
                            RestoreDC(hdc, saved);
                        }
                    }
                }
                EndPage(hdc);
            }
        }
        EndDoc(hdc);
        DeleteDC(hdc);
    }
    Ok(Outcome::Printed)
}

/// A solid pen `width` device pixels wide with flat ends (GDI+'s default).
#[cfg(windows)]
unsafe fn pen(width: f32, color: u32) -> windows_sys::Win32::Graphics::Gdi::HPEN {
    use windows_sys::Win32::Graphics::Gdi::*;
    let lb = LOGBRUSH { lbStyle: BS_SOLID, lbColor: color, lbHatch: 0 };
    unsafe { ExtCreatePen((PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_FLAT | PS_JOIN_MITER) as u32, width.round().max(1.0) as u32, &lb, 0, std::ptr::null()) }
}

#[cfg(not(windows))]
fn print_windows(_doc: &Doc, _title: &str, _copies: u32, _target: &PrintTarget, _paper: Paper, _log: &mut dyn FnMut() -> Result<(), String>) -> Result<Outcome, String> {
    Err("Printing is only built for Windows.".into())
}

/// PrinterL.TryPrintOrDebugRpPreview for a window's grid printout: the printer for the situation, the job titled and
/// logged with 24.3's text (no patient).
pub fn print_logged(s: &mut cd_core::Session, doc: &Doc, title: &str, landscape: bool, situation: i32) -> Result<(), String> {
    check()?;
    let target = s.print_target(situation, &installed()).map_err(|e| e.0)?;
    let t = title.to_string();
    let mut log = || s.print_log(0, &t).map_err(|e| e.0);
    print(doc, title, 1, &target, Paper { size: None, landscape }, &mut log)?;
    Ok(())
}
