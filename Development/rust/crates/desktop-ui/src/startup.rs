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
                });
            }
        }
        requests
    }
}

/// Hand an incoming clip off to an already-running Simple Video Editor instance.
/// Returns `true` if a live host received the request, `false` if no host is running.
pub fn try_handoff(root: &Path, request: &IncomingClipRequest) -> bool {
    let lock_path = root.join("host.lock");
    match fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&lock_path)
    {
        // Either no lock file exists or we acquired it exclusively -> no live host.
        Ok(_) => return false,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return false,
        Err(_) => {}
    }
    let inbox = root.join("inbox");
    if fs::create_dir_all(&inbox).is_err() {
        return false;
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
    });
    let Ok(bytes) = serde_json::to_vec(&payload) else {
        return false;
    };
    if fs::write(&tmp, bytes).is_err() {
        return false;
    }
    if fs::rename(&tmp, &final_path).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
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
        };
        assert!(!try_handoff(&root, &request));

        let host = QuickClipHost::try_claim(&root).expect("First host should claim lock");
        assert!(QuickClipHost::try_claim(&root).is_none());
        assert!(try_handoff(&root, &request));
        let drained = host.drain_requests();
        assert_eq!(drained, vec![request.clone()]);
        assert!(host.drain_requests().is_empty());

        drop(host);
        assert!(!try_handoff(&root, &request));
        let _ = fs::remove_dir_all(&root);
    }
}
