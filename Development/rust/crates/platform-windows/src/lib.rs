//! Windows UI/file-system boundary. Editor rules remain outside this crate.
mod diagnostics;
mod display;
mod http;
mod ocr;
mod open_with;
mod ort;
mod shell_com;
pub use diagnostics::trace_verification_crashes;
pub use display::{DisplayColor, display_color};
pub use http::https_get;
pub use ocr::{OcrSession, OcrTextLine};
pub use open_with::{OPEN_WITH_VIDEO_TYPES, OpenWithRegistry, OpenWithState};
pub use ort::{OrtFloatTensor, OrtSession};
pub use shell_com::{choose_folder, create_shortcut, read_shortcut_target};
use std::{
    io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::Dialogs::*, WindowsAndMessaging::*},
};
fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
    value.encode_wide().chain(Some(0)).collect()
}
pub fn ordinal_ignore_case(left: &str, right: &str) -> bool {
    let left: Vec<u16> = left.encode_utf16().collect();
    let right: Vec<u16> = right.encode_utf16().collect();
    unsafe {
        windows_sys::Win32::Globalization::CompareStringOrdinal(
            left.as_ptr(),
            left.len() as i32,
            right.as_ptr(),
            right.len() as i32,
            1,
        ) == 2
    }
}
pub fn same_file(left: &Path, right: &Path) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    let a = std::fs::File::open(left)?;
    let b = std::fs::File::open(right)?;
    unsafe {
        let mut ai = std::mem::zeroed();
        let mut bi = std::mem::zeroed();
        if windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandle(
            a.as_raw_handle() as isize,
            &mut ai,
        ) == 0
            || windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandle(
                b.as_raw_handle() as isize,
                &mut bi,
            ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(ai.dwVolumeSerialNumber == bi.dwVolumeSerialNumber
            && ai.nFileIndexHigh == bi.nFileIndexHigh
            && ai.nFileIndexLow == bi.nFileIndexLow)
    }
}

type VideoLayout = (i32, i32, i32, i32, bool);
type VideoOcclusion = (i32, i32, Vec<(i32, i32, i32, i32)>);
pub struct VideoWindow {
    handle: HWND,
    layout: std::cell::Cell<Option<VideoLayout>>,
    occlusion: std::cell::RefCell<Option<VideoOcclusion>>,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
/// Window procedure for the video child. It behaves like a plain STATIC
/// control for input (mouse hits pass through to the parent UI) but paints
/// black instead of the light system face color. That color used to show
/// briefly whenever the renderer had no frame on screen, for example while
/// the player shut down as the editor closed.
unsafe extern "system" fn video_window_proc(
    handle: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCHITTEST {
        return HTTRANSPARENT as LRESULT;
    }
    // SAFETY: forwards the unchanged message for this live window.
    unsafe { DefWindowProcW(handle, message, wparam, lparam) }
}
fn video_window_class() -> io::Result<&'static [u16]> {
    static CLASS: std::sync::OnceLock<Result<Vec<u16>, i32>> = std::sync::OnceLock::new();
    CLASS
        .get_or_init(|| {
            let name = wide(std::ffi::OsStr::new("SimpleVideoEditorVideo"));
            // SAFETY: the class name and procedure live for the whole process;
            // the stock brush is owned by Windows and never deleted.
            let atom = unsafe {
                let class = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: 0,
                    lpfnWndProc: Some(video_window_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: GetModuleHandleW(std::ptr::null()),
                    hIcon: 0,
                    hCursor: 0,
                    hbrBackground: windows_sys::Win32::Graphics::Gdi::GetStockObject(
                        windows_sys::Win32::Graphics::Gdi::BLACK_BRUSH,
                    ),
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: name.as_ptr(),
                    hIconSm: 0,
                };
                RegisterClassExW(&class)
            };
            if atom == 0 {
                Err(io::Error::last_os_error().raw_os_error().unwrap_or(0))
            } else {
                Ok(name)
            }
        })
        .as_ref()
        .map(Vec::as_slice)
        .map_err(|&code| io::Error::from_raw_os_error(code))
}
/// Hide a top-level window before its renderers are torn down. A visible
/// window whose swap chains disappear first briefly shows its plain
/// background, which looks like a white flash as the editor closes.
pub fn hide_window(owner: isize) {
    // SAFETY: `owner` is the live top-level HWND created by the UI host.
    unsafe {
        ShowWindow(owner, SW_HIDE);
    }
}
impl VideoWindow {
    /// The owner must outlive this child. Destroy the player before this window.
    pub fn new(parent: isize) -> io::Result<Self> {
        let class = video_window_class()?;
        // SAFETY: parent is the live UI HWND supplied by the window integration;
        // the class is registered for this process; all strings are terminated.
        let handle = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_CHILD | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                parent,
                0,
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        if handle == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            handle,
            layout: std::cell::Cell::new(None),
            occlusion: std::cell::RefCell::new(None),
            _thread: std::marker::PhantomData,
        })
    }
    pub fn handle(&self) -> isize {
        self.handle
    }
    pub fn is_visible(&self) -> bool {
        // SAFETY: this owned child remains live on the UI thread.
        unsafe { IsWindowVisible(self.handle) != 0 }
    }
    /// Let the parent paint its floating controls over this native video child.
    /// Rectangles use physical child-local coordinates. Windows owns a region
    /// only after SetWindowRgn succeeds; all other region handles stay ours.
    pub fn occlude(&self, rectangles: &[(i32, i32, i32, i32)]) -> io::Result<bool> {
        use windows_sys::Win32::Graphics::Gdi::*;
        let (_, _, width, height, _) = self.layout.get().unwrap_or((0, 0, 1, 1, false));
        let mut holes: Vec<_> = rectangles
            .iter()
            .map(|&(l, t, r, b)| {
                (
                    l.clamp(0, width),
                    t.clamp(0, height),
                    r.clamp(0, width),
                    b.clamp(0, height),
                )
            })
            .filter(|&(l, t, r, b)| l < r && t < b)
            .collect();
        holes.sort_unstable();
        holes.dedup();
        let key = (width, height, holes);
        if self.occlusion.borrow().as_ref() == Some(&key) {
            return Ok(false);
        }
        // SAFETY: live owned HWND, valid rectangle dimensions and thread-local
        // GDI handles. Transferred handles are never subsequently deleted here.
        unsafe {
            let region = if key.2.is_empty() {
                0
            } else {
                CreateRectRgn(0, 0, width, height)
            };
            if !key.2.is_empty() && region == 0 {
                return Err(io::Error::last_os_error());
            }
            for &(l, t, r, b) in &key.2 {
                let hole = CreateRectRgn(l, t, r, b);
                if hole == 0 {
                    DeleteObject(region);
                    return Err(io::Error::last_os_error());
                }
                let result = CombineRgn(region, region, hole, RGN_DIFF);
                DeleteObject(hole);
                if result == ERROR {
                    DeleteObject(region);
                    return Err(io::Error::other(
                        "Cannot clip video around floating controls",
                    ));
                }
            }
            if SetWindowRgn(self.handle, region, 1) == 0 {
                if region != 0 {
                    DeleteObject(region);
                }
                return Err(io::Error::last_os_error());
            }
        }
        *self.occlusion.borrow_mut() = Some(key);
        Ok(true)
    }
    /// Inspect the actual child style/region, including when its parent is hidden.
    pub fn visible_at(&self, x: i32, y: i32) -> io::Result<bool> {
        use windows_sys::Win32::Graphics::Gdi::*;
        // SAFETY: this child is live; the temporary region is deleted locally.
        unsafe {
            if GetWindowLongW(self.handle, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
                return Ok(false);
            }
            let region = CreateRectRgn(0, 0, 0, 0);
            if region == 0 {
                return Err(io::Error::last_os_error());
            }
            let kind = GetWindowRgn(self.handle, region);
            let contains = kind == ERROR || PtInRegion(region, x, y) != 0;
            DeleteObject(region);
            Ok(contains)
        }
    }
    /// Read this owned child's physical bounds relative to its live parent.
    pub fn bounds(&self) -> io::Result<(i32, i32, i32, i32)> {
        // SAFETY: the child and its parent are live on this UI thread. Windows
        // writes only to the local RECT/POINT buffers during these calls.
        unsafe {
            let mut rect: RECT = std::mem::zeroed();
            if GetWindowRect(self.handle, &mut rect) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut origin = POINT {
                x: rect.left,
                y: rect.top,
            };
            if windows_sys::Win32::Graphics::Gdi::ScreenToClient(
                GetParent(self.handle),
                &mut origin,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok((
                origin.x,
                origin.y,
                rect.right - rect.left,
                rect.bottom - rect.top,
            ))
        }
    }
    pub fn layout(&self, x: i32, y: i32, width: i32, height: i32, visible: bool) {
        let next = (x, y, width.max(1), height.max(1), visible);
        if self.layout.replace(Some(next)) == Some(next) {
            return;
        }
        // SAFETY: called on the owning UI thread, with a live child HWND.
        unsafe {
            SetWindowPos(
                self.handle,
                0,
                x,
                y,
                width.max(1),
                height.max(1),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            ShowWindow(self.handle, if visible { SW_SHOWNA } else { SW_HIDE });
        }
    }
}
pub fn cursor_position(owner: isize) -> io::Result<(i32, i32)> {
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: Windows writes to this local point; owner is the live UI HWND.
    unsafe {
        if GetCursorPos(&mut point) == 0
            || windows_sys::Win32::Graphics::Gdi::ScreenToClient(owner, &mut point) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok((point.x, point.y))
}
/// Place a hidden top-level window at the bottom of the Z-order without
/// activating it, so an initial non-activating show stays behind active apps.
pub fn send_to_bottom_inactive(owner: isize) {
    // SAFETY: `owner` is the live top-level HWND created by the UI host.
    unsafe {
        SetWindowPos(
            owner,
            HWND_BOTTOM,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}
/// Show a top-level window minimized on the taskbar without activating it or
/// stealing focus from fullscreen or borderless applications.
pub fn show_minimized_inactive(owner: isize) {
    // SAFETY: `owner` is the live top-level HWND created by the UI host.
    unsafe {
        ShowWindow(owner, SW_SHOWMINNOACTIVE);
    }
}
/// Return whether the top-level window is currently visible and restored (not minimized).
pub fn is_restored_visible(owner: isize) -> bool {
    // SAFETY: `owner` is the live top-level HWND created by the UI host.
    unsafe { IsWindowVisible(owner) != 0 && IsIconic(owner) == 0 }
}
/// Return whether the top-level window is currently minimized on the taskbar.
pub fn is_minimized(owner: isize) -> bool {
    // SAFETY: `owner` is the live top-level HWND created by the UI host.
    unsafe { IsIconic(owner) != 0 }
}
/// Return whether the top-level window currently holds OS foreground focus.
pub fn is_foreground(owner: isize) -> bool {
    // SAFETY: `GetForegroundWindow` reads the active desktop HWND safely.
    unsafe { GetForegroundWindow() == owner }
}
/// Let the process this one hands a file to bring its window to the front.
/// Windows only lets a process that the user just started, or that is in the
/// foreground, pass this right on; elsewhere the call has no effect.
pub fn allow_foreground_handoff() {
    // SAFETY: plain call; ASFW_ANY grants the next foreground request.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
}
/// Restore a minimized top-level window and bring it to the front, as when the
/// user opens a file in it.
pub fn bring_to_front(owner: isize) {
    // SAFETY: `owner` is the live top-level HWND created by the UI host.
    unsafe {
        if IsIconic(owner) != 0 {
            ShowWindow(owner, SW_RESTORE);
        }
        SetForegroundWindow(owner);
    }
}

/// Restored top-level window rectangle (Win32 workspace coordinates) and
/// maximized state captured via `GetWindowPlacement`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowPlacement {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub maximized: bool,
}

impl WindowPlacement {
    pub fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    pub fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    pub fn is_valid(self) -> bool {
        self.width() >= 400 && self.height() >= 300
    }
}

/// Clamp a window rectangle so it fits within `work` while preserving its
/// dimensions whenever they fit.
fn clamp_rect_to_work(
    rect: (i32, i32, i32, i32),
    work: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    let (wl, wt, wr, wb) = work;
    let work_w = (wr - wl).max(400);
    let work_h = (wb - wt).max(300);
    let w = (rect.2 - rect.0).clamp(400, work_w);
    let h = (rect.3 - rect.1).clamp(300, work_h);
    let left = rect.0.clamp(wl, wr - w);
    let top = rect.1.clamp(wt, wb - h);
    (left, top, left + w, top + h)
}

fn primary_monitor_work_and_scale() -> Option<((i32, i32, i32, i32), f32)> {
    use windows_sys::Win32::Graphics::Gdi::*;
    // SAFETY: querying the primary monitor work area and desktop DPI uses local
    // POD structs and releases the screen DC immediately.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if monitor == 0 {
            return None;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let dc = GetDC(0);
        let dpi = if dc != 0 {
            let v = GetDeviceCaps(dc, LOGPIXELSX as i32);
            ReleaseDC(0, dc);
            v
        } else {
            96
        };
        let scale = (dpi.max(96) as f32) / 96.0;
        let r = info.rcWork;
        Some(((r.left, r.top, r.right, r.bottom), scale))
    }
}

/// Compute an initial logical `[x, y]` position for `ViewportBuilder::with_position`
/// before HWND creation so the first frame spawns centered (or near a saved
/// placement) without a visible jump from Windows' default top-left cascade.
pub fn initial_viewport_position(
    saved: Option<WindowPlacement>,
    default_logical_w: f32,
    default_logical_h: f32,
) -> Option<[f32; 2]> {
    let ((wl, wt, wr, wb), scale) = primary_monitor_work_and_scale()?;
    if let Some(p) = saved.filter(|p| p.is_valid()) {
        // Convert Win32 workspace coordinates back to virtual-screen pixels,
        // then approximate logical coordinates for initial winit creation.
        let sx = (p.left + wl) as f32 / scale;
        let sy = (p.top + wt) as f32 / scale;
        return Some([sx, sy]);
    }
    let work_w = (wr - wl) as f32 / scale;
    let work_h = (wb - wt) as f32 / scale;
    let x = wl as f32 / scale + ((work_w - default_logical_w) * 0.5).max(0.0);
    let y = wt as f32 / scale + ((work_h - default_logical_h) * 0.5).max(0.0);
    Some([x.round(), y.round()])
}

/// Read the top-level window's restored rectangle and maximized state.
pub fn get_window_placement(owner: isize) -> Option<WindowPlacement> {
    // SAFETY: `owner` is a live top-level HWND; `WINDOWPLACEMENT` length is initialized.
    unsafe {
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(owner, &mut wp) == 0 {
            return None;
        }
        let r = wp.rcNormalPosition;
        let placement = WindowPlacement {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
            maximized: wp.showCmd == SW_SHOWMAXIMIZED as u32,
        };
        placement.is_valid().then_some(placement)
    }
}

/// Restore a previously saved window placement (clamped to the nearest attached
/// monitor) or center the window cleanly on the primary monitor's work area.
pub fn apply_window_placement(owner: isize, saved: Option<WindowPlacement>, background: bool) {
    use windows_sys::Win32::Graphics::Gdi::*;
    // SAFETY: `owner` is a live top-level HWND owned by this UI thread; all
    // Win32 structs are stack-allocated and size-initialized.
    unsafe {
        let Some(((pwl, pwt, pwr, pwb), _)) = primary_monitor_work_and_scale() else {
            return;
        };
        if let Some(p) = saved.filter(|p| p.is_valid()) {
            // Convert workspace coordinates to virtual screen coordinates to
            // look up the nearest live monitor (handles unplugged displays).
            let screen_rc = RECT {
                left: p.left.saturating_add(pwl),
                top: p.top.saturating_add(pwt),
                right: p.right.saturating_add(pwl),
                bottom: p.bottom.saturating_add(pwt),
            };
            let monitor = MonitorFromRect(&screen_rc, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            let work = if monitor != 0 && GetMonitorInfoW(monitor, &mut info) != 0 {
                let r = info.rcWork;
                (r.left, r.top, r.right, r.bottom)
            } else {
                (pwl, pwt, pwr, pwb)
            };
            let (sl, st, sr, sb) = clamp_rect_to_work(
                (
                    screen_rc.left,
                    screen_rc.top,
                    screen_rc.right,
                    screen_rc.bottom,
                ),
                work,
            );
            // Convert clamped virtual-screen rect back to workspace coordinates.
            let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            wp.rcNormalPosition = RECT {
                left: sl - pwl,
                top: st - pwt,
                right: sr - pwl,
                bottom: sb - pwt,
            };
            if background {
                wp.flags = if p.maximized {
                    WPF_RESTORETOMAXIMIZED
                } else {
                    0
                };
                wp.showCmd = SW_SHOWMINNOACTIVE as u32;
            } else {
                wp.showCmd = if p.maximized {
                    SW_SHOWMAXIMIZED as u32
                } else {
                    SW_SHOWNORMAL as u32
                };
            }
            let _ = SetWindowPlacement(owner, &wp);
            return;
        }
        // First launch (no saved placement): center outer window in primary work area.
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(owner, &mut rect) == 0 {
            return;
        }
        let work_w = (pwr - pwl).max(400);
        let work_h = (pwb - pwt).max(300);
        let win_w = (rect.right - rect.left).clamp(400, work_w);
        let win_h = (rect.bottom - rect.top).clamp(300, work_h);
        let x = pwl + ((work_w - win_w) / 2).max(0);
        let y = pwt + ((work_h - win_h) / 2).max(0);
        let _ = SetWindowPos(owner, 0, x, y, win_w, win_h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
impl Drop for VideoWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.handle);
        }
    }
}

pub fn choose_files(owner: isize, save: bool, projects: bool) -> io::Result<Vec<PathBuf>> {
    let mut buffer = vec![0_u16; 65536];
    let filter = if projects {
        "Editor projects\0*.sveproject\0All files\0*.*\0\0"
    } else if save {
        "MP4 video\0*.mp4\0\0"
    } else {
        "Recordings\0*.mp4;*.mkv;*.mov;*.webm;*.avi;*.m4v;*.ts\0All files\0*.*\0\0"
    };
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let extension: Vec<u16> = if projects { "sveproject\0" } else { "mp4\0" }
        .encode_utf16()
        .collect();
    // SAFETY: zero initialization and cbSize follow OPENFILENAMEW's ABI. Owned
    // UTF-16 buffers remain valid throughout the modal native dialog call.
    unsafe {
        let mut dialog: OPENFILENAMEW = std::mem::zeroed();
        dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = owner;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrFile = buffer.as_mut_ptr();
        dialog.nMaxFile = buffer.len() as u32;
        dialog.lpstrDefExt = extension.as_ptr();
        dialog.Flags = OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST | if projects { 0 } else { OFN_ALLOWMULTISELECT }
            };
        let accepted = if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        };
        if accepted == 0 {
            let code = CommDlgExtendedError();
            return if code == 0 {
                Ok(Vec::new())
            } else {
                Err(io::Error::other(format!("File dialog failed ({code})")))
            };
        }
    }
    let parts: Vec<_> = buffer
        .split(|c| *c == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    if parts.len() == 1 {
        return Ok(vec![PathBuf::from(&parts[0])]);
    }
    Ok(parts[1..]
        .iter()
        .map(|s| Path::new(&parts[0]).join(s))
        .collect())
}

fn ensure_lnk_extension(path: PathBuf) -> PathBuf {
    let has_lnk = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"));
    if has_lnk {
        return path;
    }
    let mut os = path.into_os_string();
    os.push(".lnk");
    PathBuf::from(os)
}

/// Open a native Windows Save As dialog to choose where to save a `.lnk` shortcut.
pub fn choose_shortcut_save_path(
    owner: isize,
    default_dir: Option<&Path>,
    default_name: &str,
) -> io::Result<Option<PathBuf>> {
    let mut buffer = vec![0_u16; 4096];
    let name_units: Vec<u16> = default_name.encode_utf16().collect();
    if name_units.len() < buffer.len() {
        buffer[..name_units.len()].copy_from_slice(&name_units);
    }
    let filter: Vec<u16> = "Windows Shortcut (*.lnk)\0*.lnk\0All files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let extension: Vec<u16> = "lnk\0".encode_utf16().collect();
    let title: Vec<u16> = "Save Stream Deck shortcut\0".encode_utf16().collect();
    let initial_dir = default_dir
        .filter(|dir| dir.is_dir())
        .map(|dir| wide(dir.as_os_str()));
    // SAFETY: zero initialization and cbSize follow OPENFILENAMEW's ABI. Owned
    // UTF-16 buffers remain valid throughout the modal native dialog call.
    unsafe {
        let mut dialog: OPENFILENAMEW = std::mem::zeroed();
        dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = owner;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrFile = buffer.as_mut_ptr();
        dialog.nMaxFile = buffer.len() as u32;
        dialog.lpstrDefExt = extension.as_ptr();
        dialog.lpstrTitle = title.as_ptr();
        if let Some(dir) = &initial_dir {
            dialog.lpstrInitialDir = dir.as_ptr();
        }
        dialog.Flags = OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_OVERWRITEPROMPT
            | OFN_NODEREFERENCELINKS;
        if GetSaveFileNameW(&mut dialog) == 0 {
            let code = CommDlgExtendedError();
            return if code == 0 {
                Ok(None)
            } else {
                Err(io::Error::other(format!("File dialog failed ({code})")))
            };
        }
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    if len == 0 {
        return Ok(None);
    }
    let chosen = PathBuf::from(String::from_utf16_lossy(&buffer[..len]));
    Ok(Some(ensure_lnk_extension(chosen)))
}

pub fn confirm(owner: isize, message: &str, title: &str) -> bool {
    unsafe {
        MessageBoxW(
            owner,
            wide(std::ffi::OsStr::new(message)).as_ptr(),
            wide(std::ffi::OsStr::new(title)).as_ptr(),
            MB_YESNO | MB_ICONQUESTION,
        ) == IDYES
    }
}

pub fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    // SAFETY: both paths are NUL-terminated and chosen by the caller; MoveFileEx
    // atomically replaces on the same volume without deleting the old file first.
    if unsafe {
        windows_sys::Win32::Storage::FileSystem::MoveFileExW(
            wide(source.as_os_str()).as_ptr(),
            wide(destination.as_os_str()).as_ptr(),
            windows_sys::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING
                | windows_sys::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn known_folder(folder_id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::SHGetKnownFolderPath};
    let mut raw: *mut u16 = std::ptr::null_mut();
    // SAFETY: `folder_id` is a valid known-folder GUID and `raw` is freed via
    // `CoTaskMemFree` when `SHGetKnownFolderPath` succeeds.
    let hr = unsafe { SHGetKnownFolderPath(folder_id, 0, 0, &mut raw) };
    if hr != 0 || raw.is_null() {
        return None;
    }
    let path = unsafe {
        let mut len = 0usize;
        while *raw.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(raw, len);
        let os = std::ffi::OsString::from_wide(slice);
        CoTaskMemFree(raw.cast());
        PathBuf::from(os)
    };
    path.is_dir().then_some(path)
}

/// Read NVIDIA Shadowplay's configured capture folder from HKCU when present.
pub fn shadowplay_capture_directory() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Registry::*;
    let subkey = wide(std::ffi::OsStr::new(
        r"Software\NVIDIA Corporation\Global\ShadowPlay\NVSPCAPS",
    ));
    let value_name = wide(std::ffi::OsStr::new("DefaultPathW"));
    let mut key: HKEY = 0;
    // SAFETY: NUL-terminated UTF-16 subkey under HKCU, opened read-only.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key) } != 0 {
        return None;
    }
    let mut kind = 0u32;
    let mut size = 0u32;
    let query_result = unsafe {
        RegQueryValueExW(
            key,
            value_name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if query_result != 0 || size == 0 || size > 65536 {
        unsafe {
            RegCloseKey(key);
        }
        return None;
    }
    let mut bytes = vec![0u8; size as usize];
    let read_result = unsafe {
        RegQueryValueExW(
            key,
            value_name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            bytes.as_mut_ptr(),
            &mut size,
        )
    };
    unsafe {
        RegCloseKey(key);
    }
    if read_result != 0 || !matches!(kind, REG_BINARY | REG_SZ | REG_EXPAND_SZ) {
        return None;
    }
    bytes.truncate(size as usize);
    let mut units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect();
    if let Some(nul) = units.iter().position(|&c| c == 0) {
        units.truncate(nul);
    }
    if units.is_empty() {
        return None;
    }
    let path = PathBuf::from(std::ffi::OsString::from_wide(&units));
    path.is_dir().then_some(path)
}

/// Return the current Windows user's Videos folder (respecting moved libraries).
pub fn known_videos_directory() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Videos).or_else(|| {
        std::env::var_os("USERPROFILE")
            .map(|home| PathBuf::from(home).join("Videos"))
            .filter(|p| p.is_dir())
    })
}

/// Auto-detect the best default capture folder for this PC: NVIDIA Shadowplay's
/// configured recording directory if present, otherwise Windows Videos.
pub fn default_capture_directory() -> Option<PathBuf> {
    shadowplay_capture_directory().or_else(known_videos_directory)
}

/// Open Windows File Explorer with `path` selected.
pub fn reveal_in_explorer(path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    let escaped = path.to_string_lossy().replace('"', "");
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{escaped}\""))
        .spawn()?;
    Ok(())
}

/// Open an https:// address in the default browser.
pub fn open_url(url: &str) -> io::Result<()> {
    if !url.starts_with("https://") {
        return Err(io::Error::other("Only https addresses can be opened"));
    }
    let (verb, target) = (wide("open".as_ref()), wide(url.as_ref()));
    // SAFETY: NUL-terminated buffers live across the call; no owner window.
    let result = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            0,
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    if result <= 32 {
        Err(io::Error::other("The browser could not be opened"))
    } else {
        Ok(())
    }
}

/// Return the current Windows user's Desktop folder (including OneDrive Desktop).
pub fn desktop_directory() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Desktop).or_else(|| {
        std::env::var_os("USERPROFILE")
            .map(|home| PathBuf::from(home).join("Desktop"))
            .filter(|p| p.is_dir())
    })
}

#[cfg(test)]
mod video_region_tests {
    use super::*;

    #[test]
    fn floating_controls_cut_only_their_own_pixels_and_restore_after_resize() {
        struct Parent(HWND);
        impl Drop for Parent {
            fn drop(&mut self) {
                // SAFETY: the hidden test-owned parent outlives its video child.
                unsafe {
                    DestroyWindow(self.0);
                }
            }
        }
        // SAFETY: registered STATIC class and terminated text; no window is activated.
        let parent = Parent(unsafe {
            CreateWindowExW(
                0,
                wide(std::ffi::OsStr::new("STATIC")).as_ptr(),
                std::ptr::null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                800,
                600,
                0,
                0,
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        });
        assert_ne!(parent.0, 0);
        let video = VideoWindow::new(parent.0).unwrap();
        video.layout(10, 20, 400, 200, true);
        let holes = [
            (0, 0, 90, 60),
            (100, 70, 180, 130),
            (100, 70, 180, 130),
            (-20, -20, -1, -1),
        ];
        assert!(video.occlude(&holes).unwrap());
        assert!(!video.visible_at(40, 20).unwrap());
        assert!(!video.visible_at(130, 100).unwrap());
        assert!(video.visible_at(350, 150).unwrap());
        assert!(
            !video
                .occlude(&holes.into_iter().rev().collect::<Vec<_>>())
                .unwrap()
        );
        video.layout(10, 20, 800, 400, true);
        assert!(video.occlude(&holes).unwrap());
        assert!(video.visible_at(700, 300).unwrap());
        assert!(video.occlude(&[]).unwrap());
        assert!(video.visible_at(40, 20).unwrap());
        assert!(video.visible_at(130, 100).unwrap());
        video.layout(10, 20, 800, 400, false);
        assert!(!video.visible_at(350, 150).unwrap());
        // SAFETY: both windows are live and owned by this thread; the class
        // brush is read only, and the hit test does not change any state.
        unsafe {
            // Pointer input still reaches the UI under the video, as with STATIC.
            assert_eq!(
                SendMessageW(video.handle(), WM_NCHITTEST, 0, 0),
                HTTRANSPARENT as LRESULT
            );
            // Without a frame the child shows black, never the light face color.
            assert_eq!(
                GetClassLongPtrW(video.handle(), GCLP_HBRBACKGROUND) as isize,
                windows_sys::Win32::Graphics::Gdi::GetStockObject(
                    windows_sys::Win32::Graphics::Gdi::BLACK_BRUSH
                )
            );
        }
        // A second editor window reuses the registered class.
        let second = VideoWindow::new(parent.0).unwrap();
        drop(second);
        // Closing hides the top-level window before its renderers go away.
        // SAFETY: the parent is a live test-owned window on this thread.
        unsafe { ShowWindow(parent.0, SW_SHOWNOACTIVATE) };
        assert!(is_restored_visible(parent.0));
        hide_window(parent.0);
        assert!(!is_restored_visible(parent.0));
    }

    #[test]
    fn known_folders_and_shortcut_creation_work_without_hardcoded_paths() {
        let videos = known_videos_directory().expect("Windows Videos folder should resolve");
        assert!(videos.is_dir());
        let desktop = desktop_directory().expect("Windows Desktop folder should resolve");
        assert!(desktop.is_dir());
        let default_capture = default_capture_directory().expect("Default capture folder");
        assert!(default_capture.is_dir());

        let temp_lnk =
            std::env::temp_dir().join(format!("sve-shortcut-test-{}.lnk", std::process::id()));
        let exe = std::env::current_exe().unwrap();
        let dir = exe.parent().unwrap();
        create_shortcut(
            &temp_lnk,
            &exe,
            "--background --watch-new-clip --apply-suggestion",
            dir,
            "Simple Video Editor shortcut test",
        )
        .unwrap();
        let meta = std::fs::metadata(&temp_lnk).unwrap();
        assert!(meta.len() > 64);
        let _ = std::fs::remove_file(&temp_lnk);
    }

    #[test]
    fn ensure_lnk_extension_preserves_existing_and_appends_when_missing() {
        assert_eq!(
            ensure_lnk_extension(PathBuf::from(r"C:\Shortcuts\Quick Clip.lnk")),
            PathBuf::from(r"C:\Shortcuts\Quick Clip.lnk")
        );
        assert_eq!(
            ensure_lnk_extension(PathBuf::from(r"C:\Shortcuts\Quick Clip.LNK")),
            PathBuf::from(r"C:\Shortcuts\Quick Clip.LNK")
        );
        assert_eq!(
            ensure_lnk_extension(PathBuf::from(r"C:\Shortcuts\Quick Clip")),
            PathBuf::from(r"C:\Shortcuts\Quick Clip.lnk")
        );
        assert_eq!(
            ensure_lnk_extension(PathBuf::from(r"C:\Shortcuts\Quick Clip 1.2")),
            PathBuf::from(r"C:\Shortcuts\Quick Clip 1.2.lnk")
        );
    }

    #[test]
    fn clamp_rect_to_work_keeps_offscreen_and_oversized_windows_visible() {
        let work = (0, 0, 1920, 1040);
        // Off-screen right (e.g. unplugged secondary monitor) clamps neatly inside work area.
        assert_eq!(
            clamp_rect_to_work((2400, 100, 3760, 1000), work),
            (560, 100, 1920, 1000)
        );
        // Oversized window clamps to work area dimensions.
        assert_eq!(
            clamp_rect_to_work((-50, -50, 2600, 1400), work),
            (0, 0, 1920, 1040)
        );
        // Valid in-bounds rectangle is preserved verbatim.
        assert_eq!(
            clamp_rect_to_work((280, 70, 1640, 970), work),
            (280, 70, 1640, 970)
        );
    }
}
