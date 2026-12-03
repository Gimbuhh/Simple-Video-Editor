use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

const DEFAULT_WATCH_TIMEOUT_SECS: u64 = 15;
const RECENT_CLIP_WINDOW: Duration = Duration::from_secs(4);
const WATCH_POLL_INTERVAL: Duration = Duration::from_millis(300);
const MAX_WATCH_DEPTH: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchOptions {
    pub paths: Vec<PathBuf>,
    pub background: bool,
    pub add_to_timeline: bool,
    pub suggest_highlight: bool,
    pub apply_suggestion: bool,
    pub software_preview: bool,
    pub watch_new_clip: Option<PathBuf>,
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
                    if let Some(dir) = args.next() {
                        let path = PathBuf::from(dir);
                        options.watch_new_clip = Some(std::path::absolute(&path).unwrap_or(path));
                    }
                    continue;
                }
                "--watch-timeout" => {
                    if let Some(secs) = args.next()
                        && let Ok(parsed) = secs.to_string_lossy().parse::<u64>()
                    {
                        options.watch_timeout_secs = parsed.clamp(1, 120);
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
            let readable = fs::File::open(&path).is_ok();
            match &mut tracked {
                Some((prev_path, prev_len, stable_ticks)) if *prev_path == path => {
                    if len == *prev_len && readable {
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
            // If we tracked a readable non-empty file that stabilized right at
            // the deadline, accept it; otherwise exit silently.
            if let Some((path, len, stable_ticks)) = tracked
                && len > 0
                && stable_ticks >= 1
                && fs::File::open(&path).is_ok()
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
        assert_eq!(opts.watch_new_clip, Some(PathBuf::from("C:/Captures")));
        assert_eq!(opts.watch_timeout_secs, 25);
        assert_eq!(
            opts.paths,
            vec![std::env::current_dir().unwrap().join("clip one.mp4")]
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
}
