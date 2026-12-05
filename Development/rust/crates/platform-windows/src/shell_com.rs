//! Direct Win32 COM bindings for Shell folder selection (`IFileOpenDialog`) and
//! `.lnk` shortcut creation (`IShellLinkW` + `IPersistFile`), avoiding slow
//! hidden `powershell.exe` subprocesses.

use crate::wide;
use std::{
    ffi::{OsStr, OsString, c_void},
    io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, RPC_E_CHANGED_MODE, S_FALSE, S_OK},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
        },
    },
    core::{GUID, HRESULT},
};

const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> GUID {
    GUID {
        data1: d1,
        data2: d2,
        data3: d3,
        data4: d4,
    }
}

// Official Windows SDK CLSIDs and IIDs (ShObjIdl_core.h / ObjIdl.h).
const CLSID_FILE_OPEN_DIALOG: GUID = guid(
    0xdc1c5a9c,
    0xe88a,
    0x4dde,
    [0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7],
);
const IID_IFILE_OPEN_DIALOG: GUID = guid(
    0xd57c7288,
    0xd4ad,
    0x4768,
    [0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60],
);
const CLSID_SHELL_LINK: GUID = guid(
    0x00021401,
    0x0000,
    0x0000,
    [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);
const IID_ISHELL_LINK_W: GUID = guid(
    0x000214f9,
    0x0000,
    0x0000,
    [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);
const IID_IPERSIST_FILE: GUID = guid(
    0x0000010b,
    0x0000,
    0x0000,
    [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);

const FOS_NOCHANGEDIR: u32 = 0x0000_0008;
const FOS_PICKFOLDERS: u32 = 0x0000_0020;
const FOS_FORCEFILESYSTEM: u32 = 0x0000_0040;
const SIGDN_FILESYSPATH: i32 = -2_147_123_200; // 0x80058000u32 as i32
const HRESULT_ERROR_CANCELLED: HRESULT = -2_147_023_673; // 0x800704C7u32 as i32

#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IModalWindowVtbl {
    base: IUnknownVtbl,
    show: unsafe extern "system" fn(*mut c_void, HWND) -> HRESULT,
}

#[repr(C)]
struct IFileDialogVtbl {
    base: IModalWindowVtbl,
    set_file_types: usize,
    set_file_type_index: usize,
    get_file_type_index: usize,
    advise: usize,
    unadvise: usize,
    set_options: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    get_options: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    set_default_folder: usize,
    set_folder: usize,
    get_folder: usize,
    get_current_selection: usize,
    set_file_name: usize,
    get_file_name: usize,
    set_title: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    set_ok_button_label: usize,
    set_file_name_label: usize,
    get_result: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    add_place: usize,
    set_default_extension: usize,
    close: usize,
    set_client_guid: usize,
    clear_client_data: usize,
    set_filter: usize,
}

#[repr(C)]
struct IShellItemVtbl {
    base: IUnknownVtbl,
    bind_to_handler: usize,
    get_parent: usize,
    get_display_name: unsafe extern "system" fn(*mut c_void, i32, *mut *mut u16) -> HRESULT,
    get_attributes: usize,
    compare: usize,
}

#[repr(C)]
struct IShellLinkWVtbl {
    base: IUnknownVtbl,
    get_path: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> HRESULT,
    get_id_list: usize,
    set_id_list: usize,
    get_description: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> HRESULT,
    set_description: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    get_working_directory: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> HRESULT,
    set_working_directory: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    get_arguments: unsafe extern "system" fn(*mut c_void, *mut u16, i32) -> HRESULT,
    set_arguments: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    get_hotkey: usize,
    set_hotkey: usize,
    get_show_cmd: usize,
    set_show_cmd: usize,
    get_icon_location: unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut i32) -> HRESULT,
    set_icon_location: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT,
    set_relative_path: usize,
    resolve: usize,
    set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
}

#[repr(C)]
struct IPersistVtbl {
    base: IUnknownVtbl,
    get_class_id: usize,
}

#[repr(C)]
struct IPersistFileVtbl {
    base: IPersistVtbl,
    is_dirty: usize,
    load: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> HRESULT,
    save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT,
    save_completed: usize,
    get_cur_file: usize,
}

struct ComGuard {
    uninit: bool,
}

impl ComGuard {
    fn enter() -> io::Result<Self> {
        // SAFETY: standard apartment-threaded COM initialization for Shell APIs.
        let hr = unsafe {
            CoInitializeEx(
                ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self { uninit: true })
        } else if hr == RPC_E_CHANGED_MODE {
            // Thread already initialized COM (e.g. MTA or UI host); do not uninit.
            Ok(Self { uninit: false })
        } else {
            Err(hresult_error("COM initialization failed", hr))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.uninit {
            // SAFETY: balanced with a successful CoInitializeEx on this thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

struct ComPtr<V> {
    raw: *mut c_void,
    _vtbl: std::marker::PhantomData<*const V>,
}

impl<V> ComPtr<V> {
    /// SAFETY: `raw` must be a non-null COM interface pointer whose vtable begins
    /// with `IUnknownVtbl` and matches layout `V`, with an owned reference count.
    unsafe fn from_raw(raw: *mut c_void) -> io::Result<Self> {
        if raw.is_null() {
            return Err(io::Error::other("COM returned a null interface pointer"));
        }
        Ok(Self {
            raw,
            _vtbl: std::marker::PhantomData,
        })
    }

    fn vtbl(&self) -> &V {
        // SAFETY: COM interface pointers point to a pointer to their vtable.
        unsafe { &*(*(self.raw as *const *const V)) }
    }

    fn unknown_vtbl(&self) -> &IUnknownVtbl {
        // SAFETY: every COM vtable starts with `IUnknownVtbl`.
        unsafe { &*(*(self.raw as *const *const IUnknownVtbl)) }
    }

    fn query_interface<U>(&self, iid: &GUID, context: &str) -> io::Result<ComPtr<U>> {
        let mut out: *mut c_void = ptr::null_mut();
        // SAFETY: `self.raw` is a valid COM object and `out` receives an owned pointer.
        let hr = unsafe { (self.unknown_vtbl().query_interface)(self.raw, iid, &mut out) };
        check_hr(context, hr)?;
        // SAFETY: `QueryInterface` succeeded and returned an owned interface matching `U`.
        unsafe { ComPtr::from_raw(out) }
    }
}

impl<V> Drop for ComPtr<V> {
    fn drop(&mut self) {
        // SAFETY: releases the owned COM reference count exactly once.
        unsafe {
            (self.unknown_vtbl().release)(self.raw);
        }
    }
}

fn hresult_error(context: &str, hr: HRESULT) -> io::Error {
    io::Error::other(format!("{context} (HRESULT 0x{:08X})", hr as u32))
}

fn check_hr(context: &str, hr: HRESULT) -> io::Result<()> {
    if hr >= 0 {
        Ok(())
    } else {
        Err(hresult_error(context, hr))
    }
}

fn co_create<V>(clsid: &GUID, iid: &GUID, context: &str) -> io::Result<ComPtr<V>> {
    let mut raw: *mut c_void = ptr::null_mut();
    // SAFETY: COM is initialized via `ComGuard`; `raw` receives an owned pointer on success.
    let hr =
        unsafe { CoCreateInstance(clsid, ptr::null_mut(), CLSCTX_INPROC_SERVER, iid, &mut raw) };
    check_hr(context, hr)?;
    // SAFETY: `CoCreateInstance` returned an owned interface matching `V`.
    unsafe { ComPtr::from_raw(raw) }
}

fn create_folder_dialog(title: &str) -> io::Result<ComPtr<IFileDialogVtbl>> {
    let dialog: ComPtr<IFileDialogVtbl> = co_create(
        &CLSID_FILE_OPEN_DIALOG,
        &IID_IFILE_OPEN_DIALOG,
        "Windows could not create the folder picker",
    )?;
    let mut options = 0_u32;
    // SAFETY: valid `IFileDialog` COM pointer and out-pointer.
    check_hr("Could not read folder picker options", unsafe {
        (dialog.vtbl().get_options)(dialog.raw, &mut options)
    })?;
    let flags = options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
    // SAFETY: valid `IFileDialog` COM pointer and standard FOS flags.
    check_hr("Could not configure folder picker options", unsafe {
        (dialog.vtbl().set_options)(dialog.raw, flags)
    })?;
    let title_w = wide(OsStr::new(title));
    // SAFETY: `title_w` is NUL-terminated UTF-16 valid for the duration of `SetTitle`.
    check_hr("Could not set folder picker title", unsafe {
        (dialog.vtbl().set_title)(dialog.raw, title_w.as_ptr())
    })?;
    Ok(dialog)
}

/// Open the native Windows Vista/10/11 Explorer folder picker via COM `IFileOpenDialog`.
pub fn choose_folder(owner: isize, title: &str) -> io::Result<Option<PathBuf>> {
    let _com = ComGuard::enter()?;
    let dialog = create_folder_dialog(title)?;
    // SAFETY: `owner` is the live parent HWND (or 0 for unowned).
    let hr = unsafe { (dialog.vtbl().base.show)(dialog.raw, owner) };
    if hr == HRESULT_ERROR_CANCELLED {
        return Ok(None);
    }
    check_hr("Windows could not show the folder picker", hr)?;
    let mut item_raw: *mut c_void = ptr::null_mut();
    // SAFETY: `Show` succeeded so `GetResult` yields an owned `IShellItem`.
    check_hr("Could not read selected folder", unsafe {
        (dialog.vtbl().get_result)(dialog.raw, &mut item_raw)
    })?;
    // SAFETY: `item_raw` is an owned `IShellItem` pointer.
    let item: ComPtr<IShellItemVtbl> = unsafe { ComPtr::from_raw(item_raw)? };
    let mut display_name: *mut u16 = ptr::null_mut();
    // SAFETY: `SIGDN_FILESYSPATH` returns a CoTaskMem-allocated NUL-terminated UTF-16 string.
    check_hr("Could not resolve selected folder path", unsafe {
        (item.vtbl().get_display_name)(item.raw, SIGDN_FILESYSPATH, &mut display_name)
    })?;
    if display_name.is_null() {
        return Ok(None);
    }
    // SAFETY: `display_name` is a valid NUL-terminated UTF-16 buffer freed via `CoTaskMemFree`.
    let path = unsafe {
        let mut len = 0usize;
        while *display_name.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(display_name, len);
        let path = PathBuf::from(OsString::from_wide(slice));
        CoTaskMemFree(display_name.cast());
        path
    };
    Ok(Some(path))
}

/// Create a Windows `.lnk` shortcut directly via COM `IShellLinkW` + `IPersistFile`.
pub fn create_shortcut(
    shortcut_path: &Path,
    target_exe: &Path,
    arguments: &str,
    working_dir: &Path,
    description: &str,
) -> io::Result<()> {
    let _com = ComGuard::enter()?;
    let link: ComPtr<IShellLinkWVtbl> = co_create(
        &CLSID_SHELL_LINK,
        &IID_ISHELL_LINK_W,
        "Windows could not initialize ShellLink",
    )?;
    let target_w = wide(target_exe.as_os_str());
    let args_w = wide(OsStr::new(arguments));
    let workdir_w = wide(working_dir.as_os_str());
    let desc_w = wide(OsStr::new(description));
    let shortcut_w = wide(shortcut_path.as_os_str());
    // SAFETY: all wide buffers are NUL-terminated UTF-16 and live across each COM setter.
    unsafe {
        check_hr(
            "Could not set shortcut target",
            (link.vtbl().set_path)(link.raw, target_w.as_ptr()),
        )?;
        check_hr(
            "Could not set shortcut arguments",
            (link.vtbl().set_arguments)(link.raw, args_w.as_ptr()),
        )?;
        check_hr(
            "Could not set shortcut working directory",
            (link.vtbl().set_working_directory)(link.raw, workdir_w.as_ptr()),
        )?;
        check_hr(
            "Could not set shortcut icon",
            (link.vtbl().set_icon_location)(link.raw, target_w.as_ptr(), 0),
        )?;
        check_hr(
            "Could not set shortcut description",
            (link.vtbl().set_description)(link.raw, desc_w.as_ptr()),
        )?;
    }
    let persist: ComPtr<IPersistFileVtbl> = link.query_interface(
        &IID_IPERSIST_FILE,
        "Windows could not query IPersistFile on ShellLink",
    )?;
    // SAFETY: `shortcut_w` is NUL-terminated UTF-16; `fRemember = TRUE (1)` writes the `.lnk`.
    check_hr("Windows could not save the shortcut", unsafe {
        (persist.vtbl().save)(persist.raw, shortcut_w.as_ptr(), 1)
    })?;
    Ok(())
}

/// Read the target executable path stored inside an existing Windows `.lnk`
/// shortcut via COM `IShellLinkW` + `IPersistFile`.
pub fn read_shortcut_target(shortcut_path: &Path) -> io::Result<Option<PathBuf>> {
    let _com = ComGuard::enter()?;
    let link: ComPtr<IShellLinkWVtbl> = co_create(
        &CLSID_SHELL_LINK,
        &IID_ISHELL_LINK_W,
        "Windows could not initialize ShellLink",
    )?;
    let persist: ComPtr<IPersistFileVtbl> = link.query_interface(
        &IID_IPERSIST_FILE,
        "Windows could not query IPersistFile on ShellLink",
    )?;
    let shortcut_w = wide(shortcut_path.as_os_str());
    // SAFETY: `STGM_READ` (0) loads the existing shortcut read-only.
    check_hr("Windows could not load the shortcut", unsafe {
        (persist.vtbl().load)(persist.raw, shortcut_w.as_ptr(), 0)
    })?;
    let mut path_buf = vec![0_u16; 2048];
    // SAFETY: valid writable UTF-16 buffer matching `path_buf.len()`.
    check_hr("Could not read shortcut target path", unsafe {
        (link.vtbl().get_path)(
            link.raw,
            path_buf.as_mut_ptr(),
            path_buf.len() as i32,
            ptr::null_mut(),
            0,
        )
    })?;
    let len = path_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(path_buf.len());
    if len == 0 {
        return Ok(None);
    }
    Ok(Some(PathBuf::from(OsString::from_wide(&path_buf[..len]))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide_buf_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    #[test]
    fn file_open_dialog_can_be_instantiated_and_configured() {
        let _com = ComGuard::enter().expect("COM should initialize");
        let dialog =
            create_folder_dialog("Select test folder").expect("IFileOpenDialog should configure");
        let mut opts = 0_u32;
        // SAFETY: valid configured COM dialog pointer.
        let hr = unsafe { (dialog.vtbl().get_options)(dialog.raw, &mut opts) };
        assert!(hr >= 0);
        assert_ne!(opts & FOS_PICKFOLDERS, 0);
        assert_ne!(opts & FOS_FORCEFILESYSTEM, 0);
        assert_ne!(opts & FOS_NOCHANGEDIR, 0);
    }

    #[test]
    fn com_shortcut_roundtrips_target_arguments_workdir_and_description() {
        let temp_lnk =
            std::env::temp_dir().join(format!("sve-com-shortcut-{}.lnk", std::process::id()));
        let exe = std::env::current_exe().unwrap();
        let dir = exe.parent().unwrap();
        let args = "--background --watch-new-clip --suggest-highlight";
        let desc = "Simple Video Editor COM shortcut roundtrip";
        create_shortcut(&temp_lnk, &exe, args, dir, desc).unwrap();

        let _com = ComGuard::enter().unwrap();
        let link: ComPtr<IShellLinkWVtbl> =
            co_create(&CLSID_SHELL_LINK, &IID_ISHELL_LINK_W, "load link").unwrap();
        let persist: ComPtr<IPersistFileVtbl> = link
            .query_interface(&IID_IPERSIST_FILE, "query IPersistFile")
            .unwrap();
        let lnk_w = wide(temp_lnk.as_os_str());
        // SAFETY: `STGM_READ` (0) loads the shortcut we just saved.
        check_hr("load shortcut", unsafe {
            (persist.vtbl().load)(persist.raw, lnk_w.as_ptr(), 0)
        })
        .unwrap();

        let mut path_buf = vec![0_u16; 1024];
        let mut args_buf = vec![0_u16; 1024];
        let mut dir_buf = vec![0_u16; 1024];
        let mut desc_buf = vec![0_u16; 1024];
        let mut icon_buf = vec![0_u16; 1024];
        let mut icon_idx = -1_i32;
        // SAFETY: all output buffers are valid writable UTF-16 arrays with matching lengths.
        unsafe {
            check_hr(
                "get path",
                (link.vtbl().get_path)(
                    link.raw,
                    path_buf.as_mut_ptr(),
                    path_buf.len() as i32,
                    ptr::null_mut(),
                    0,
                ),
            )
            .unwrap();
            check_hr(
                "get args",
                (link.vtbl().get_arguments)(link.raw, args_buf.as_mut_ptr(), args_buf.len() as i32),
            )
            .unwrap();
            check_hr(
                "get dir",
                (link.vtbl().get_working_directory)(
                    link.raw,
                    dir_buf.as_mut_ptr(),
                    dir_buf.len() as i32,
                ),
            )
            .unwrap();
            check_hr(
                "get desc",
                (link.vtbl().get_description)(
                    link.raw,
                    desc_buf.as_mut_ptr(),
                    desc_buf.len() as i32,
                ),
            )
            .unwrap();
            check_hr(
                "get icon",
                (link.vtbl().get_icon_location)(
                    link.raw,
                    icon_buf.as_mut_ptr(),
                    icon_buf.len() as i32,
                    &mut icon_idx,
                ),
            )
            .unwrap();
        }
        assert!(wide_buf_to_string(&path_buf).eq_ignore_ascii_case(&exe.to_string_lossy()));
        assert_eq!(wide_buf_to_string(&args_buf), args);
        assert!(wide_buf_to_string(&dir_buf).eq_ignore_ascii_case(&dir.to_string_lossy()));
        assert_eq!(wide_buf_to_string(&desc_buf), desc);
        assert!(wide_buf_to_string(&icon_buf).eq_ignore_ascii_case(&exe.to_string_lossy()));
        assert_eq!(icon_idx, 0);

        let _ = std::fs::remove_file(&temp_lnk);
    }
}
