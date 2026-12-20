use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const DEFAULT_WATCH_TIMEOUT_SECS: u64 = 45;
const RECENT_CLIP_WINDOW: Duration = Duration::from_secs(4);
const WATCH_POLL_INTERVAL: Duration = Duration::from_millis(300);
const MAX_WATCH_DEPTH: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchTarget {
    Auto,
    Directory(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchOptions {
    pub paths: Vec<PathBuf>,
    pub background: bool,
    pub add_to_timeline: bool,
    pub suggest_highlight: bool,
    pub apply_suggestion: bool,
    pub software_preview: bool,
    pub watch_new_clip: Option<WatchTarget>,
    pub watch_timeout_secs: u64,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            background: false,
            add_to_timeline: false,
            suggest_highlight: false,
            apply_suggestion: false,
            software_preview: false,
            watch_new_clip: None,
            watch_timeout_secs: DEFAULT_WATCH_TIMEOUT_SECS,
        }
    }
}

pub fn parse_options(arguments: impl IntoIterator<Item = OsString>) -> LaunchOptions {
    let mut args = arguments.into_iter().peekable();
    if args
        .peek()
        .is_some_and(|a| a == "--verify-desktop" || a == "--verify-media")
    {
        return LaunchOptions::default();
    }
    let mut options = LaunchOptions::default();
    let mut literal = false;
    while let Some(argument) = args.next() {
        if !literal && argument == "--" {
            literal = true;
            continue;
        }
        if !literal {
            let text = argument.to_string_lossy();
            match text.as_ref() {
                "--background" => {
                    options.background = true;
                    continue;
                }
                "--add-to-timeline" => {
                    options.add_to_timeline = true;
                    continue;
                }
                "--suggest-highlight" => {
                    options.suggest_highlight = true;
                    options.add_to_timeline = true;
                    continue;
                }
                "--apply-suggestion" => {
                    options.apply_suggestion = true;
                    options.suggest_highlight = true;
                    options.add_to_timeline = true;
                    continue;
                }
                "--software-preview" => {
                    options.software_preview = true;
                    continue;
                }
                "--watch-new-clip" => {
                    let has_explicit_dir = args.peek().is_some_and(|next| {
                        let next_str = next.to_string_lossy();
                        !next_str.starts_with("--")
                    });
                    if has_explicit_dir && let Some(dir) = args.next() {
                        let text = dir.to_string_lossy();
                        if text.eq_ignore_ascii_case("auto") {
                            options.watch_new_clip = Some(WatchTarget::Auto);
                        } else {
                            let path = PathBuf::from(dir);
                            options.watch_new_clip = Some(WatchTarget::Directory(
                                std::path::absolute(&path).unwrap_or(path),
                            ));
                        }
                    } else {
                        options.watch_new_clip = Some(WatchTarget::Auto);
                    }
                    continue;
                }
                "--watch-timeout" => {
                    if let Some(secs) = args.next()
                        && let Ok(parsed) = secs.to_string_lossy().parse::<u64>()
                    {
                        options.watch_timeout_secs = parsed.clamp(1, 300);
                    }
                    continue;
                }
                _ if text.starts_with("--") => continue,
                _ => {}
            }
        }
        let path = PathBuf::from(argument);
        options
            .paths
            .push(std::path::absolute(&path).unwrap_or(path));
    }
    options
}

#[cfg(test)]
pub fn paths(arguments: impl IntoIterator<Item = OsString>) -> Vec<PathBuf> {
    parse_options(arguments).paths
}

pub fn is_project(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("sveproject"))
}

/// Build portable CLI arguments for the Quick-clip / Stream Deck workflow.
/// Omit the folder when auto-detection is used so no personal paths appear.
pub fn quick_clip_arguments(custom_folder: Option<&Path>, auto_apply: bool) -> String {
    let mode = if auto_apply {
        "--apply-suggestion"
    } else {
        "--suggest-highlight"
    };
    match custom_folder {
        Some(folder) => format!(
            "--background --watch-new-clip \"{}\" {mode}",
            folder.display()
        ),
        None => format!("--background --watch-new-clip {mode}"),
    }
}

/// Build the full quoted command line for Stream Deck's System -> Open action.
pub fn quick_clip_command(exe: &Path, custom_folder: Option<&Path>, auto_apply: bool) -> String {
    format!(
        "\"{}\" {}",
        exe.display(),
        quick_clip_arguments(custom_folder, auto_apply)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingClipRequest {
    pub path: PathBuf,
    pub add_to_timeline: bool,
    pub suggest_highlight: bool,
    pub apply_suggestion: bool,
    /// Opened by the user (for example with "Open with"): bring the running
    /// editor to the front and switch to the new tab. Quick Clip leaves this
    /// off so a game keeps focus.
    pub activate: bool,
}

pub fn quick_clip_inbox_root() -> Option<PathBuf> {
    if let Some(override_dir) = std::env::var_os("SVE_QUICK_CLIP_INBOX_DIR")
        && !override_dir.is_empty()
    {
        return Some(PathBuf::from(override_dir));
    }
    std::env::var_os("LOCALAPPDATA").map(|base| {
        PathBuf::from(base)
            .join("SimpleVideoEditor")
            .join("quick-clip")
    })
}

pub fn window_state_path() -> Option<PathBuf> {
    if let Some(override_path) = std::env::var_os("SVE_WINDOW_STATE_PATH")
        && !override_path.is_empty()
    {
        return Some(PathBuf::from(override_path));
    }
    std::env::var_os("LOCALAPPDATA").map(|base| {
        PathBuf::from(base)
            .join("SimpleVideoEditor")
            .join("window.json")
    })
}

pub fn load_window_placement(path: &Path) -> Option<platform_windows::WindowPlacement> {
    let bytes = fs::read(path).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let placement = platform_windows::WindowPlacement {
        left: value.get("left")?.as_i64()?.try_into().ok()?,
        top: value.get("top")?.as_i64()?.try_into().ok()?,
        right: value.get("right")?.as_i64()?.try_into().ok()?,
        bottom: value.get("bottom")?.as_i64()?.try_into().ok()?,
        maximized: value
            .get("maximized")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    };
    placement.is_valid().then_some(placement)
}

pub fn save_window_placement(
    path: &Path,
    placement: platform_windows::WindowPlacement,
) -> std::io::Result<()> {
    if !placement.is_valid() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", project_store::unique_id()));
    let json = serde_json::json!({
        "left": placement.left,
        "top": placement.top,
        "right": placement.right,
        "bottom": placement.bottom,
        "maximized": placement.maximized,
    });
    let bytes = serde_json::to_vec_pretty(&json).map_err(std::io::Error::other)?;
    fs::write(&tmp, bytes)?;
    if let Err(err) = platform_windows::replace_file(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

pub struct QuickClipHost {
    _lock: fs::File,
    inbox_dir: PathBuf,
}

impl QuickClipHost {
    /// Claim exclusive host ownership for incoming Quick-clip handoffs.
    /// Windows releases the file lock automatically if the process exits or crashes.
    pub fn try_claim(root: &Path) -> Option<Self> {
        let inbox_dir = root.join("inbox");
        fs::create_dir_all(&inbox_dir).ok()?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .share_mode(0)
            .open(root.join("host.lock"))
            .ok()?;
        Some(Self {
            _lock: lock,
            inbox_dir,
        })
    }

    pub fn drain_requests(&self) -> Vec<IncomingClipRequest> {
        let Ok(entries) = fs::read_dir(&self.inbox_dir) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            })
            .collect();
        files.sort();
        let mut requests = Vec::new();
        for file in files {
            let Ok(bytes) = fs::read(&file) else {
                continue;
            };
            let _ = fs::remove_file(&file);
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes)
                && let Some(path) = value.get("path").and_then(|v| v.as_str())
            {
                requests.push(IncomingClipRequest {
                    path: PathBuf::from(path),
                    add_to_timeline: value
                        .get("addToTimeline")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true),
                    suggest_highlight: value
                        .get("suggestHighlight")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    apply_suggestion: value
                        .get("applySuggestion")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                    activate: value
                        .get("activate")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                });
            }
        }
        requests
    }
}

/// Hand an incoming clip off to an already-running Simple Video Editor instance.
/// Returns the queued request file if a live host holds the inbox, or `None`
/// if no host is running.
pub fn try_handoff(root: &Path, request: &IncomingClipRequest) -> Option<PathBuf> {
    let lock_path = root.join("host.lock");
    match fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&lock_path)
    {
        // Either no lock file exists or we acquired it exclusively -> no live host.
        Ok(_) => return None,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => {}
    }
    let inbox = root.join("inbox");
    if fs::create_dir_all(&inbox).is_err() {
        return None;
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let id = format!(
        "{stamp:032}-{}-{}",
        std::process::id(),
        project_store::unique_id()
    );
    let tmp = inbox.join(format!("{id}.tmp"));
    let final_path = inbox.join(format!("{id}.json"));
    let payload = serde_json::json!({
        "path": request.path.to_string_lossy(),
        "addToTimeline": request.add_to_timeline,
        "suggestHighlight": request.suggest_highlight,
        "applySuggestion": request.apply_suggestion,
        "activate": request.activate,
    });
    let Ok(bytes) = serde_json::to_vec(&payload) else {
        return None;
    };
    if fs::write(&tmp, bytes).is_err() {
        return None;
    }
    if fs::rename(&tmp, &final_path).is_err() {
        let _ = fs::remove_file(&tmp);
        return None;
    }
    Some(final_path)
}

/// Wait until the running editor has picked up a handed-off request. If it
/// does not within `timeout`, withdraw the request so the caller can open the
/// file itself; returns whether the editor took it.
pub fn wait_for_handoff(request_file: &Path, timeout: Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if !request_file.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // Removal fails only if the editor took the file in the meantime.
    fs::remove_file(request_file).is_err()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredShortcut {
    pub path: PathBuf,
    pub target_exe: PathBuf,
    pub version: String,
    pub custom_folder: Option<PathBuf>,
    pub auto_apply: bool,
}

pub fn parse_semver(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.trim().split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    Some((major, minor, patch))
}

fn load_registered_shortcuts(root: &Path) -> Vec<RegisteredShortcut> {
    let Ok(bytes) = fs::read(root.join("shortcuts.json")) else {
        return Vec::new();
    };
    let Ok(serde_json::Value::Array(items)) = serde_json::from_slice(&bytes) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|v| {
            let path = PathBuf::from(v.get("path")?.as_str()?);
            let target_exe = PathBuf::from(v.get("targetExe")?.as_str()?);
            let version = v.get("version")?.as_str()?.to_owned();
            let custom_folder = v
                .get("customFolder")
                .and_then(|f| f.as_str())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from);
            let auto_apply = v
                .get("autoApply")
                .and_then(|b| b.as_bool())
                .unwrap_or(false);
            Some(RegisteredShortcut {
                path,
                target_exe,
                version,
                custom_folder,
                auto_apply,
            })
        })
        .collect()
}

fn save_registered_shortcuts(root: &Path, entries: &[RegisteredShortcut]) -> std::io::Result<()> {
    fs::create_dir_all(root)?;
    let tmp = root.join(format!("shortcuts-{}.tmp", project_store::unique_id()));
    let final_path = root.join("shortcuts.json");
    let json = serde_json::Value::Array(
        entries
            .iter()
            .map(|e| {
                serde_json::json!({
                    "path": e.path.to_string_lossy(),
                    "targetExe": e.target_exe.to_string_lossy(),
                    "version": e.version,
                    "customFolder": e.custom_folder.as_ref().map(|p| p.to_string_lossy().into_owned()),
                    "autoApply": e.auto_apply,
                })
            })
            .collect(),
    );
    let bytes = serde_json::to_vec_pretty(&json).map_err(std::io::Error::other)?;
    fs::write(&tmp, bytes)?;
    if let Err(err) = fs::rename(&tmp, &final_path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

/// Record a user-saved Quick Clip `.lnk` shortcut so future releases can keep
/// its target executable up to date automatically.
pub fn register_quick_clip_shortcut(root: &Path, entry: RegisteredShortcut) {
    let mut entries = load_registered_shortcuts(root);
    let key = entry.path.to_string_lossy().to_ascii_lowercase();
    entries.retain(|existing| existing.path.to_string_lossy().to_ascii_lowercase() != key);
    entries.push(entry);
    let _ = save_registered_shortcuts(root, &entries);
}

/// Reconcile previously saved Quick Clip `.lnk` shortcuts when a newer version
/// runs or an older target executable has been deleted.
///
/// Same-version launches never hijack an existing working shortcut (keeping a
/// live release shortcut safe when launching a local dev build).
pub fn reconcile_quick_clip_shortcuts(
    root: &Path,
    current_exe: &Path,
    current_version: &str,
) -> usize {
    let mut entries = load_registered_shortcuts(root);
    if entries.is_empty() {
        return 0;
    }
    let current_ver = parse_semver(current_version);
    let mut updated = 0_usize;
    let mut dirty = false;
    let mut retained = Vec::with_capacity(entries.len());

    for mut entry in entries.drain(..) {
        if !entry.path.is_file() {
            dirty = true;
            continue;
        }
        let live_target = platform_windows::read_shortcut_target(&entry.path)
            .ok()
            .flatten()
            .unwrap_or_else(|| entry.target_exe.clone());
        if platform_windows::same_file(&live_target, current_exe).unwrap_or(false) {
            if entry.version != current_version || entry.target_exe != current_exe {
                entry.version = current_version.to_owned();
                entry.target_exe = current_exe.to_path_buf();
                dirty = true;
            }
            retained.push(entry);
            continue;
        }
        let target_missing = !live_target.is_file();
        let strictly_newer = current_ver
            .zip(parse_semver(&entry.version))
            .is_some_and(|(cur, prev)| cur > prev);
        if target_missing || strictly_newer {
            let arguments = quick_clip_arguments(entry.custom_folder.as_deref(), entry.auto_apply);
            let working_dir = current_exe
                .parent()
                .or_else(|| entry.path.parent())
                .unwrap_or_else(|| Path::new("."));
            if platform_windows::create_shortcut(
                &entry.path,
                current_exe,
                &arguments,
                working_dir,
                "Catch the latest capture clip in the background with Simple Video Editor",
            )
            .is_ok()
            {
                entry.target_exe = current_exe.to_path_buf();
                entry.version = current_version.to_owned();
                updated += 1;
                dirty = true;
            }
        }
        retained.push(entry);
    }

    if dirty {
        let _ = save_registered_shortcuts(root, &retained);
    }
    updated
}

fn is_watchable_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "mkv" | "mov" | "m4v"
            )
        })
}

fn collect_videos(root: &Path, depth: usize, out: &mut HashMap<PathBuf, (u64, SystemTime)>) {
    if depth > MAX_WATCH_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_videos(&path, depth + 1, out);
        } else if meta.is_file() && is_watchable_video(&path) {
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.insert(path, (meta.len(), modified));
        }
    }
}

/// Wait quietly for a newly saved Shadowplay / capture recording inside
/// `directory` (including nested game folders) to finish flushing to disk.
///
/// Files modified within 4 seconds prior to invocation are still eligible so a
/// Stream Deck Multi Action that fires the capture hotkey immediately before
/// launching Simple Video Editor never misses the newly started file.
pub fn wait_for_new_clip(directory: &Path, timeout: Duration) -> Option<PathBuf> {
    if !directory.is_dir() {
        return None;
    }
    let started_wall = SystemTime::now();
    let deadline = Instant::now() + timeout;

    let mut baseline = HashMap::new();
    collect_videos(directory, 0, &mut baseline);
    // Keep only older pre-existing files in the exclusion set; anything written
    // in the last few seconds may be the clip that just triggered this launch.
    let excluded: HashMap<PathBuf, (u64, SystemTime)> = baseline
        .into_iter()
        .filter(|(_, (_, modified))| {
            started_wall
                .duration_since(*modified)
                .is_ok_and(|age| age > RECENT_CLIP_WINDOW)
        })
        .collect();

    let mut tracked: Option<(PathBuf, u64, u8)> = None;
    loop {
        let mut current = HashMap::new();
        collect_videos(directory, 0, &mut current);

        // Pick the newest non-excluded non-empty video file.
        let newest = current
            .into_iter()
            .filter(|(path, (len, modified))| {
                if *len == 0 {
                    return false;
                }
                match excluded.get(path) {
                    None => true,
                    Some((old_len, old_mod)) => *len != *old_len || *modified != *old_mod,
                }
            })
            .max_by_key(|(_, (_, modified))| *modified);

        if let Some((path, (len, _))) = newest {
            // Opening read-only with share_mode(0) succeeds only once Shadowplay
            // has closed its write handle, without modifying the recording.
            let finalized = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&path)
                .is_ok();
            match &mut tracked {
                Some((prev_path, prev_len, stable_ticks)) if *prev_path == path => {
                    if len == *prev_len && finalized {
                        *stable_ticks += 1;
                        if *stable_ticks >= 2 {
                            return Some(path);
                        }
                    } else {
                        *prev_len = len;
                        *stable_ticks = 0;
                    }
                }
                _ => {
                    tracked = Some((path, len, 0));
                }
            }
        }

        if Instant::now() >= deadline {
            // If we tracked a finalized non-empty file right at the deadline,
            // accept it; otherwise exit silently.
            if let Some((path, len, stable_ticks)) = tracked
                && len > 0
                && stable_ticks >= 1
                && fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&path)
                    .is_ok()
            {
                return Some(path);
            }
            return None;
        }
        std::thread::sleep(WATCH_POLL_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn startup_preserves_unicode_spaces_order_and_excludes_verification_arguments() {
        let parse = |args: &[&str]| paths(args.iter().map(OsString::from));
        assert_eq!(
            parse(&["--software-preview", "C:/録画/source one.mp4", "D:/two.mkv"]),
            vec![
                PathBuf::from("C:/録画/source one.mp4"),
                PathBuf::from("D:/two.mkv")
            ]
        );
        assert!(parse(&["--verify-desktop", "source.mp4", "report"]).is_empty());
        assert!(parse(&["--verify-media", "source.mp4"]).is_empty());
        assert_eq!(
            parse(&["--", "--recording.mp4"]),
            vec![std::env::current_dir().unwrap().join("--recording.mp4")]
        );
        assert_eq!(
            parse(&["local recording.mp4"]),
            vec![std::env::current_dir().unwrap().join("local recording.mp4")]
        );
        assert!(is_project(Path::new("edit.SVEPROJECT")));
    }

    #[test]
    fn parses_stream_deck_background_and_highlight_flags() {
        let opts = parse_options(
            [
                "--background",
                "--watch-new-clip",
                "C:/Captures",
                "--watch-timeout",
                "25",
                "--apply-suggestion",
                "clip one.mp4",
            ]
            .into_iter()
            .map(OsString::from),
        );
        assert!(opts.background);
        assert!(opts.add_to_timeline);
        assert!(opts.suggest_highlight);
        assert!(opts.apply_suggestion);
        assert_eq!(
            opts.watch_new_clip,
            Some(WatchTarget::Directory(PathBuf::from("C:/Captures")))
        );
        assert_eq!(opts.watch_timeout_secs, 25);
        assert_eq!(
            opts.paths,
            vec![std::env::current_dir().unwrap().join("clip one.mp4")]
        );
    }

    #[test]
    fn watch_new_clip_defaults_to_auto_without_requiring_a_folder() {
        let bare = parse_options(
            ["--background", "--watch-new-clip", "--apply-suggestion"]
                .into_iter()
                .map(OsString::from),
        );
        assert_eq!(bare.watch_new_clip, Some(WatchTarget::Auto));
        assert!(bare.background);
        assert!(bare.apply_suggestion);

        let explicit_auto = parse_options(
            [
                "--background",
                "--watch-new-clip",
                "auto",
                "--suggest-highlight",
            ]
            .into_iter()
            .map(OsString::from),
        );
        assert_eq!(explicit_auto.watch_new_clip, Some(WatchTarget::Auto));
        assert!(explicit_auto.suggest_highlight);
        assert!(!explicit_auto.apply_suggestion);

        assert_eq!(
            quick_clip_arguments(None, true),
            "--background --watch-new-clip --apply-suggestion"
        );
        assert_eq!(
            quick_clip_arguments(Some(Path::new(r"D:\Captures")), false),
            r#"--background --watch-new-clip "D:\Captures" --suggest-highlight"#
        );
    }

    #[test]
    fn wait_for_new_clip_detects_nested_finalized_recording_and_times_out_when_empty() {
        let root =
            std::env::temp_dir().join(format!("sve-watch-test-{}", project_store::unique_id()));
        let game = root.join("ARC Raiders");
        fs::create_dir_all(&game).unwrap();

        // Timeout cleanly when nothing new arrives.
        assert_eq!(wait_for_new_clip(&root, Duration::from_millis(450)), None);

        // Spawn a writer that creates and flushes a nested clip after 250 ms.
        let target = game.join("Instant Replay 2026.mp4");
        let writer_target = target.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            let mut file = fs::File::create(&writer_target).unwrap();
            file.write_all(&[0_u8; 4096]).unwrap();
            file.flush().unwrap();
        });

        let found = wait_for_new_clip(&root, Duration::from_secs(4));
        writer.join().unwrap();
        assert_eq!(found.as_deref(), Some(target.as_path()));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn quick_clip_host_lock_hands_off_requests_only_while_live() {
        let root =
            std::env::temp_dir().join(format!("sve-handoff-test-{}", project_store::unique_id()));
        let request = IncomingClipRequest {
            path: PathBuf::from("E:/Shadowplay Clips/ARC Raiders/Instant Replay.mp4"),
            add_to_timeline: true,
            suggest_highlight: true,
            apply_suggestion: true,
            activate: false,
        };
        assert!(try_handoff(&root, &request).is_none());

        let host = QuickClipHost::try_claim(&root).expect("First host should claim lock");
        assert!(QuickClipHost::try_claim(&root).is_none());
        assert!(try_handoff(&root, &request).is_some());
        let drained = host.drain_requests();
        assert_eq!(drained, vec![request.clone()]);
        assert!(host.drain_requests().is_empty());

        drop(host);
        assert!(try_handoff(&root, &request).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn opened_files_wait_for_the_running_editor_or_withdraw_the_request() {
        let root =
            std::env::temp_dir().join(format!("sve-open-with-test-{}", project_store::unique_id()));
        let request = IncomingClipRequest {
            path: PathBuf::from("D:/Videos/clip.mp4"),
            add_to_timeline: true,
            suggest_highlight: false,
            apply_suggestion: false,
            activate: true,
        };
        let host = QuickClipHost::try_claim(&root).expect("host lock");

        // A responsive editor takes the request and keeps the activate flag.
        let file = try_handoff(&root, &request).expect("queued");
        let drained = std::thread::scope(|scope| {
            let drain = scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(150));
                host.drain_requests()
            });
            assert!(wait_for_handoff(&file, Duration::from_secs(5)));
            drain.join().unwrap()
        });
        assert_eq!(drained, vec![request.clone()]);

        // An editor that never drains: the request is withdrawn, not left behind.
        let file = try_handoff(&root, &request).expect("queued");
        assert!(!wait_for_handoff(&file, Duration::from_millis(200)));
        assert!(!file.exists());
        assert!(host.drain_requests().is_empty());

        drop(host);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn quick_clip_shortcuts_auto_update_on_newer_version_or_missing_target_only() {
        let root = std::env::temp_dir().join(format!(
            "sve-shortcut-reconcile-{}",
            project_store::unique_id()
        ));
        fs::create_dir_all(&root).unwrap();
        let exe_a = root.join("old-release").join("Simple Video Editor.exe");
        let exe_b = root.join("new-release").join("Simple Video Editor.exe");
        fs::create_dir_all(exe_a.parent().unwrap()).unwrap();
        fs::create_dir_all(exe_b.parent().unwrap()).unwrap();
        fs::write(&exe_a, b"old").unwrap();
        fs::write(&exe_b, b"new").unwrap();
        let lnk = root.join("Quick Clip.lnk");
        platform_windows::create_shortcut(
            &lnk,
            &exe_a,
            &quick_clip_arguments(None, false),
            exe_a.parent().unwrap(),
            "test",
        )
        .unwrap();
        register_quick_clip_shortcut(
            &root,
            RegisteredShortcut {
                path: lnk.clone(),
                target_exe: exe_a.clone(),
                version: "1.2.0".into(),
                custom_folder: None,
                auto_apply: false,
            },
        );

        // Same version must NOT hijack a working shortcut.
        assert_eq!(reconcile_quick_clip_shortcuts(&root, &exe_b, "1.2.0"), 0);
        let target = platform_windows::read_shortcut_target(&lnk)
            .unwrap()
            .unwrap();
        assert!(platform_windows::same_file(&target, &exe_a).unwrap());

        // Strictly newer version upgrades the shortcut automatically.
        assert_eq!(reconcile_quick_clip_shortcuts(&root, &exe_b, "1.3.0"), 1);
        let target = platform_windows::read_shortcut_target(&lnk)
            .unwrap()
            .unwrap();
        assert!(platform_windows::same_file(&target, &exe_b).unwrap());

        // Deleting the current target heals the shortcut even on the same version.
        fs::remove_file(&exe_b).unwrap();
        assert_eq!(reconcile_quick_clip_shortcuts(&root, &exe_a, "1.3.0"), 1);
        let target = platform_windows::read_shortcut_target(&lnk)
            .unwrap()
            .unwrap();
        assert!(platform_windows::same_file(&target, &exe_a).unwrap());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn window_placement_round_trips_and_rejects_degenerate_bounds() {
        let root = std::env::temp_dir().join(format!(
            "sve-window-state-{}-{}",
            std::process::id(),
            project_store::unique_id()
        ));
        let path = root.join("window.json");
        let saved = platform_windows::WindowPlacement {
            left: 240,
            top: 80,
            right: 1640,
            bottom: 980,
            maximized: true,
        };
        save_window_placement(&path, saved).unwrap();
        assert_eq!(load_window_placement(&path), Some(saved));

        // Degenerate rectangles are ignored by save and rejected by load.
        fs::write(
            &path,
            br#"{"left": 0, "top": 0, "right": 100, "bottom": 100, "maximized": false}"#,
        )
        .unwrap();
        assert_eq!(load_window_placement(&path), None);

        let _ = fs::remove_dir_all(&root);
    }
}
