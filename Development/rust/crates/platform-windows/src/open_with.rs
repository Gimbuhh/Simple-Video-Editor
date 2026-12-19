//! Windows "Open with" registration for a portable copy of the editor, for the current user
//! only. It writes the same per-user entries as the installer
//! (Development/installer/simple-video-editor.nsi); keep the two in step. Registration never
//! changes a video type's default app, and removal deletes only the editor's own values.
use std::{
    ffi::{OsStr, OsString},
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::*,
};

/// Video types listed under Open with. They match the import filter, except `.ts`, which is
/// also the TypeScript extension.
pub const OPEN_WITH_VIDEO_TYPES: [&str; 6] = [".mp4", ".mkv", ".mov", ".webm", ".avi", ".m4v"];
const PROJECT_TYPE: &str = ".sveproject";
const APP_NAME: &str = "Simple Video Editor";
const EXE_NAME: &str = "Simple Video Editor.exe";
const VIDEO_PROGID: &str = "SimpleVideoEditor.Video";
const PROJECT_PROGID: &str = "SimpleVideoEditor.Project";
/// Marks a registration made from inside a portable copy, which may follow that copy.
const PORTABLE_VALUE: &str = "PortableOpenWith";
const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenWithState {
    /// Setup installed the editor; setup and its uninstaller manage Open with.
    Installed,
    /// The editor is not listed for this account.
    Off,
    /// Open with starts this executable.
    ThisCopy,
    /// Open with starts another copy, which may no longer exist.
    OtherCopy(PathBuf),
}

pub struct OpenWithRegistry {
    root: String,
    sandbox: bool,
}

impl OpenWithRegistry {
    /// The real per-user registration under `HKCU\Software`.
    pub fn current_user() -> Self {
        Self {
            root: "Software".into(),
            sandbox: false,
        }
    }
    /// A private tree under `HKCU\Software\SimpleVideoEditorTests` for tests. The shell never
    /// reads it, and it is deleted when this value is dropped.
    pub fn sandbox(name: &str) -> Self {
        Self {
            root: format!(r"Software\SimpleVideoEditorTests\{name}"),
            sandbox: true,
        }
    }
    fn classes(&self, rest: &str) -> String {
        format!(r"{}\Classes\{rest}", self.root)
    }
    fn application(&self) -> String {
        self.classes(&format!(r"Applications\{EXE_NAME}"))
    }
    fn app_key(&self) -> String {
        format!(r"{}\SimpleVideoEditor", self.root)
    }
    fn capabilities(&self) -> String {
        format!(r"{}\Capabilities", self.app_key())
    }
    fn uninstall_key(&self) -> String {
        format!(
            r"{}\Microsoft\Windows\CurrentVersion\Uninstall\SimpleVideoEditor",
            self.root
        )
    }

    pub fn state(&self, exe: &Path) -> OpenWithState {
        let uninstall = self.uninstall_key();
        if Key::open(HKEY_CURRENT_USER, &uninstall).is_some()
            || !self.sandbox && Key::open(HKEY_LOCAL_MACHINE, &uninstall).is_some()
        {
            return OpenWithState::Installed;
        }
        let Some(command) = read_string(
            HKEY_CURRENT_USER,
            &format!(r"{}\shell\open\command", self.application()),
            "",
        ) else {
            return OpenWithState::Off;
        };
        let registered = command_executable(&command);
        if same_path(&registered, exe) {
            OpenWithState::ThisCopy
        } else {
            OpenWithState::OtherCopy(registered)
        }
    }

    /// Lists `exe` under Open with for videos and opens `.sveproject` files with it.
    pub fn register(&self, exe: &Path) -> io::Result<()> {
        let mut icon = OsString::from("\"");
        icon.push(exe.as_os_str());
        icon.push("\",0");
        let mut command = OsString::from("\"");
        command.push(exe.as_os_str());
        command.push("\" \"%1\"");
        let empty = OsStr::new("");
        let application = self.application();
        set_string(&application, "FriendlyAppName", OsStr::new(APP_NAME))?;
        set_string(&format!(r"{application}\DefaultIcon"), "", &icon)?;
        set_string(&format!(r"{application}\shell\open\command"), "", &command)?;
        for (progid, description) in [
            (VIDEO_PROGID, "Video recording"),
            (PROJECT_PROGID, "Simple Video Editor project"),
        ] {
            let key = self.classes(progid);
            set_string(&key, "", OsStr::new(description))?;
            set_string(&key, "FriendlyTypeName", OsStr::new(description))?;
            set_string(&format!(r"{key}\DefaultIcon"), "", &icon)?;
            set_string(&format!(r"{key}\shell\open\command"), "", &command)?;
        }
        let capabilities = self.capabilities();
        set_string(&capabilities, "ApplicationName", OsStr::new(APP_NAME))?;
        set_string(
            &capabilities,
            "ApplicationDescription",
            OsStr::new("Trim, arrange and export game recordings."),
        )?;
        for kind in OPEN_WITH_VIDEO_TYPES {
            set_string(
                &self.classes(&format!(r"{kind}\OpenWithProgids")),
                VIDEO_PROGID,
                empty,
            )?;
            set_string(&format!(r"{application}\SupportedTypes"), kind, empty)?;
            set_string(
                &format!(r"{capabilities}\FileAssociations"),
                kind,
                OsStr::new(VIDEO_PROGID),
            )?;
        }
        // Claim .sveproject only when no other app owns it.
        let project = self.classes(PROJECT_TYPE);
        if read_string(HKEY_CURRENT_USER, &project, "")
            .is_none_or(|owner| owner.is_empty() || owner == PROJECT_PROGID)
        {
            set_string(&project, "", OsStr::new(PROJECT_PROGID))?;
        }
        set_string(
            &format!(r"{project}\OpenWithProgids"),
            PROJECT_PROGID,
            empty,
        )?;
        set_string(
            &format!(r"{application}\SupportedTypes"),
            PROJECT_TYPE,
            empty,
        )?;
        set_string(
            &format!(r"{capabilities}\FileAssociations"),
            PROJECT_TYPE,
            OsStr::new(PROJECT_PROGID),
        )?;
        set_string(
            &format!(r"{}\RegisteredApplications", self.root),
            APP_NAME,
            OsStr::new(&capabilities),
        )?;
        set_string(&self.app_key(), PORTABLE_VALUE, exe.as_os_str())?;
        self.notify();
        Ok(())
    }

    /// Removes the editor from Open with, keeping every value another app wrote.
    pub fn unregister(&self) -> io::Result<()> {
        for kind in OPEN_WITH_VIDEO_TYPES {
            let progids = self.classes(&format!(r"{kind}\OpenWithProgids"));
            delete_value(&progids, VIDEO_PROGID)?;
            delete_if_empty(&progids)?;
            delete_if_empty(&self.classes(kind))?;
        }
        let project = self.classes(PROJECT_TYPE);
        if read_string(HKEY_CURRENT_USER, &project, "").as_deref() == Some(PROJECT_PROGID) {
            delete_value(&project, "")?;
        }
        let progids = format!(r"{project}\OpenWithProgids");
        delete_value(&progids, PROJECT_PROGID)?;
        delete_if_empty(&progids)?;
        delete_if_empty(&project)?;
        delete_tree(&self.classes(VIDEO_PROGID))?;
        delete_tree(&self.classes(PROJECT_PROGID))?;
        delete_tree(&self.application())?;
        delete_value(&format!(r"{}\RegisteredApplications", self.root), APP_NAME)?;
        delete_tree(&self.capabilities())?;
        delete_value(&self.app_key(), PORTABLE_VALUE)?;
        delete_if_empty(&self.app_key())?;
        self.notify();
        Ok(())
    }

    /// Points a portable registration at `exe` when its copy was moved or deleted. Returns
    /// whether it changed. Registrations of copies that still exist stay untouched.
    pub fn follow_moved_copy(&self, exe: &Path) -> io::Result<bool> {
        let OpenWithState::OtherCopy(previous) = self.state(exe) else {
            return Ok(false);
        };
        if previous.exists()
            || read_string(HKEY_CURRENT_USER, &self.app_key(), PORTABLE_VALUE).is_none()
        {
            return Ok(false);
        }
        self.register(exe)?;
        Ok(true)
    }

    fn notify(&self) {
        if !self.sandbox {
            // SAFETY: SHCNE_ASSOCCHANGED takes no items.
            unsafe {
                windows_sys::Win32::UI::Shell::SHChangeNotify(
                    SHCNE_ASSOCCHANGED,
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                );
            }
        }
    }
}

impl Drop for OpenWithRegistry {
    fn drop(&mut self) {
        if self.sandbox {
            let _ = delete_tree(&self.root);
            let _ = delete_if_empty(r"Software\SimpleVideoEditorTests");
        }
    }
}

/// The executable in a `"path" "%1"` command.
fn command_executable(command: &str) -> PathBuf {
    let text = command.trim();
    let path = match text.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => text.split(" \"").next().unwrap_or(text),
    };
    PathBuf::from(path)
}

fn same_path(left: &Path, right: &Path) -> bool {
    match crate::same_file(left, right) {
        Ok(same) => same,
        Err(_) => crate::ordinal_ignore_case(&left.to_string_lossy(), &right.to_string_lossy()),
    }
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0)).collect()
}

fn status(code: u32) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

struct Key(HKEY);

impl Key {
    fn open(root: HKEY, path: &str) -> Option<Self> {
        Self::open_with(root, path, KEY_READ)
    }
    fn open_with(root: HKEY, path: &str, access: u32) -> Option<Self> {
        let path = wide(OsStr::new(path));
        let mut key: HKEY = 0;
        // SAFETY: NUL-terminated UTF-16 path; the key is closed on drop.
        let code = unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, access, &mut key) };
        (code == ERROR_SUCCESS).then_some(Self(key))
    }
    fn create(path: &str) -> io::Result<Self> {
        let path = wide(OsStr::new(path));
        let mut key: HKEY = 0;
        // SAFETY: NUL-terminated UTF-16 path; the key is closed on drop.
        status(unsafe { RegCreateKeyW(HKEY_CURRENT_USER, path.as_ptr(), &mut key) })?;
        Ok(Self(key))
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key was opened by this value.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

fn set_string(path: &str, name: &str, value: &OsStr) -> io::Result<()> {
    let key = Key::create(path)?;
    let name = wide(OsStr::new(name));
    let value = wide(value);
    // SAFETY: REG_SZ data is the NUL-terminated UTF-16 value, its size in bytes.
    status(unsafe {
        RegSetValueExW(
            key.0,
            name.as_ptr(),
            0,
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    })
}

fn read_string(root: HKEY, path: &str, name: &str) -> Option<String> {
    let key = Key::open(root, path)?;
    let name = wide(OsStr::new(name));
    let mut kind = 0u32;
    let mut size = 0u32;
    // SAFETY: size query with a null buffer, then a read into a buffer of that size.
    let code = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if code != ERROR_SUCCESS || !matches!(kind, REG_SZ | REG_EXPAND_SZ) || size > 65536 {
        return None;
    }
    let mut units = vec![0u16; (size as usize).div_ceil(2)];
    let code = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            units.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if code != ERROR_SUCCESS {
        return None;
    }
    units.truncate((size as usize) / 2);
    if let Some(nul) = units.iter().position(|&c| c == 0) {
        units.truncate(nul);
    }
    Some(OsString::from_wide(&units).to_string_lossy().into_owned())
}

fn delete_value(path: &str, name: &str) -> io::Result<()> {
    let Some(key) = Key::open_with(HKEY_CURRENT_USER, path, KEY_SET_VALUE) else {
        return Ok(());
    };
    let name = wide(OsStr::new(name));
    // SAFETY: NUL-terminated value name on an open key.
    match unsafe { RegDeleteValueW(key.0, name.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        code => status(code),
    }
}

fn delete_tree(path: &str) -> io::Result<()> {
    let wide_path = wide(OsStr::new(path));
    // SAFETY: NUL-terminated subkey path under HKCU.
    match unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide_path.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => {}
        code => status(code)?,
    }
    // RegDeleteTreeW empties the key; remove the key itself too.
    // SAFETY: as above.
    match unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide_path.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        code => status(code),
    }
}

/// Deletes the key only when it has no subkeys and no values, including a default value.
fn delete_if_empty(path: &str) -> io::Result<()> {
    let Some(key) = Key::open(HKEY_CURRENT_USER, path) else {
        return Ok(());
    };
    let (mut subkeys, mut values) = (0u32, 0u32);
    // SAFETY: only the two counts are requested.
    status(unsafe {
        RegQueryInfoKeyW(
            key.0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
            &mut subkeys,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut values,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    })?;
    drop(key);
    if subkeys > 0 || values > 0 {
        return Ok(());
    }
    let wide_path = wide(OsStr::new(path));
    // SAFETY: NUL-terminated subkey path under HKCU.
    match unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide_path.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        code => status(code),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox(test: &str) -> OpenWithRegistry {
        OpenWithRegistry::sandbox(&format!("{test}-{}", std::process::id()))
    }

    #[test]
    fn registration_adds_and_removes_only_the_editor_entries() {
        let registry = sandbox("register");
        let exe = std::env::current_exe().unwrap();
        // Another app's entries for the same types must survive.
        let mp4 = registry.classes(r".mp4\OpenWithProgids");
        set_string(&mp4, "Other.Video", OsStr::new("")).unwrap();
        let mkv = registry.classes(".mkv");
        set_string(&mkv, "", OsStr::new("Other.Player")).unwrap();
        assert_eq!(registry.state(&exe), OpenWithState::Off);

        registry.register(&exe).unwrap();
        assert_eq!(registry.state(&exe), OpenWithState::ThisCopy);
        let command = read_string(
            HKEY_CURRENT_USER,
            &format!(r"{}\shell\open\command", registry.application()),
            "",
        )
        .unwrap();
        assert_eq!(command, format!("\"{}\" \"%1\"", exe.display()));
        for kind in OPEN_WITH_VIDEO_TYPES {
            assert_eq!(
                read_string(
                    HKEY_CURRENT_USER,
                    &registry.classes(&format!(r"{kind}\OpenWithProgids")),
                    VIDEO_PROGID
                )
                .as_deref(),
                Some(""),
                "{kind}"
            );
        }
        assert_eq!(
            read_string(HKEY_CURRENT_USER, &mkv, "").as_deref(),
            Some("Other.Player"),
            "the default app of a video type never changes"
        );
        assert_eq!(
            read_string(HKEY_CURRENT_USER, &registry.classes(".sveproject"), "").as_deref(),
            Some(PROJECT_PROGID)
        );

        registry.unregister().unwrap();
        assert_eq!(registry.state(&exe), OpenWithState::Off);
        assert!(Key::open(HKEY_CURRENT_USER, &registry.application()).is_none());
        assert!(Key::open(HKEY_CURRENT_USER, &registry.classes(VIDEO_PROGID)).is_none());
        assert!(Key::open(HKEY_CURRENT_USER, &registry.classes(".sveproject")).is_none());
        assert!(Key::open(HKEY_CURRENT_USER, &registry.app_key()).is_none());
        assert!(Key::open(HKEY_CURRENT_USER, &registry.classes(".mov")).is_none());
        assert_eq!(
            read_string(HKEY_CURRENT_USER, &mp4, "Other.Video").as_deref(),
            Some("")
        );
        assert_eq!(
            read_string(HKEY_CURRENT_USER, &mkv, "").as_deref(),
            Some("Other.Player")
        );
    }

    #[test]
    fn project_files_stay_with_another_owner() {
        let registry = sandbox("owner");
        let exe = std::env::current_exe().unwrap();
        let project = registry.classes(".sveproject");
        set_string(&project, "", OsStr::new("Other.Project")).unwrap();
        registry.register(&exe).unwrap();
        assert_eq!(
            read_string(HKEY_CURRENT_USER, &project, "").as_deref(),
            Some("Other.Project")
        );
        registry.unregister().unwrap();
        assert_eq!(
            read_string(HKEY_CURRENT_USER, &project, "").as_deref(),
            Some("Other.Project")
        );
    }

    #[test]
    fn a_moved_portable_copy_takes_over_but_an_existing_one_is_kept() {
        let registry = sandbox("moved");
        let exe = std::env::current_exe().unwrap();
        let gone = std::env::temp_dir().join("sve-moved-copy-that-does-not-exist.exe");
        registry.register(&gone).unwrap();
        assert_eq!(registry.state(&exe), OpenWithState::OtherCopy(gone.clone()));
        assert!(registry.follow_moved_copy(&exe).unwrap());
        assert_eq!(registry.state(&exe), OpenWithState::ThisCopy);

        // Another copy that still exists keeps its registration.
        let other = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        registry.register(&other).unwrap();
        assert!(!registry.follow_moved_copy(&exe).unwrap());
        assert_eq!(registry.state(&exe), OpenWithState::OtherCopy(other));
    }

    #[test]
    fn an_installed_editor_is_left_to_setup() {
        let registry = sandbox("installed");
        set_string(
            &registry.uninstall_key(),
            "DisplayVersion",
            OsStr::new("1.0.0"),
        )
        .unwrap();
        let exe = std::env::current_exe().unwrap();
        assert_eq!(registry.state(&exe), OpenWithState::Installed);
    }

    #[test]
    fn sandboxes_are_removed_on_drop() {
        let name = format!("drop-{}", std::process::id());
        let path = {
            let registry = OpenWithRegistry::sandbox(&name);
            registry
                .register(&std::env::current_exe().unwrap())
                .unwrap();
            registry.root.clone()
        };
        assert!(Key::open(HKEY_CURRENT_USER, &path).is_none());
    }

    #[test]
    fn commands_name_their_executable() {
        assert_eq!(
            command_executable(r#""C:\Apps\Simple Video Editor.exe" "%1""#),
            PathBuf::from(r"C:\Apps\Simple Video Editor.exe")
        );
        assert_eq!(
            command_executable(r#"C:\Apps\editor.exe "%1""#),
            PathBuf::from(r"C:\Apps\editor.exe")
        );
    }
}
