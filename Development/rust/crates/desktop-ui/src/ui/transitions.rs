//! Background renders of crossfades for the preview. Each crossfade is
//! rendered once, with the export graph, into a short cached file. The preview
//! plays that file over the crossfade's span of the timeline; until it is
//! ready the preview shows a plain cut there.
use super::*;
use media_engine::TransitionWindow;
use std::{
    collections::BTreeSet,
    sync::atomic::{AtomicBool, Ordering},
};

/// A crossfade the preview can play now.
#[derive(Clone)]
pub(super) struct ReadyTransition {
    pub start: f64,
    pub duration: f64,
    pub source: MediaSource,
    pub key: String,
}

struct Job {
    index: usize,
    cancel: Cancel,
    result: mpsc::Receiver<Result<MediaSource, String>>,
    handle: std::thread::JoinHandle<()>,
}

#[derive(Default)]
pub(super) struct TransitionPreviews {
    fingerprint: String,
    document: Option<SavedProject>,
    windows: Vec<TransitionWindow>,
    ready: BTreeMap<usize, MediaSource>,
    failed: BTreeSet<usize>,
    job: Option<Job>,
    /// Canceled renders still stopping; joined without blocking the UI.
    retired: Vec<std::thread::JoinHandle<()>>,
    pub(super) last_error: Option<String>,
}

impl TransitionPreviews {
    /// Follow the committed project. Call once per frame; cheap when nothing changed.
    pub(super) fn update(
        &mut self,
        tools: Option<&Tools>,
        editor: &ProjectEditor,
        context: &egui::Context,
    ) {
        let metadata = editor.metadata();
        let fingerprint = if metadata.adjustments.values().any(|a| a.crossfade_in > 0.0) {
            format!(
                "{:?}|{:?}|{:?}|{:?}|{:?}",
                editor.timeline().clips(),
                metadata.adjustments,
                metadata.sources,
                metadata.interpretations,
                metadata.output
            )
        } else {
            String::new()
        };
        self.retired.retain(|handle| !handle.is_finished());
        if fingerprint != self.fingerprint {
            self.cancel();
            self.fingerprint = fingerprint;
            self.ready.clear();
            self.failed.clear();
            self.last_error = None;
            let document = SavedProject::capture(editor);
            self.windows = match media_engine::transition_windows(&document) {
                Ok(windows) => windows,
                Err(error) => {
                    self.last_error = Some(error.to_string());
                    Vec::new()
                }
            };
            self.document = (!self.windows.is_empty()).then_some(document);
        }
        if let Some(job) = &self.job
            && let Ok(result) = job.result.try_recv()
        {
            let job = self.job.take().unwrap();
            let _ = job.handle.join();
            match result {
                Ok(source) => {
                    self.ready.insert(job.index, source);
                }
                Err(error) => {
                    self.failed.insert(job.index);
                    self.last_error = Some(error);
                }
            }
        }
        if self.job.is_none()
            && let (Some(tools), Some(document)) = (tools, &self.document)
            && let Some(index) = (0..self.windows.len())
                .find(|i| !self.ready.contains_key(i) && !self.failed.contains(i))
        {
            let (sender, result) = mpsc::channel();
            let cancel: Cancel = Arc::new(AtomicBool::new(false));
            let (tools, document, window, flag, context) = (
                tools.clone(),
                document.clone(),
                self.windows[index],
                cancel.clone(),
                context.clone(),
            );
            let handle = std::thread::spawn(move || {
                let outcome = tools
                    .transition_preview(&document, &window, &flag)
                    .map_err(|e| e.to_string());
                let _ = sender.send(outcome);
                context.request_repaint();
            });
            self.job = Some(Job {
                index,
                cancel,
                result,
                handle,
            });
        }
    }

    /// The rendered crossfade covering `time`, if any.
    pub(super) fn ready_at(&self, time: f64) -> Option<ReadyTransition> {
        let (index, window) = self
            .windows
            .iter()
            .enumerate()
            .find(|(_, w)| time >= w.start && time < w.start + w.duration)?;
        let source = self.ready.get(&index)?;
        Some(ReadyTransition {
            start: window.start,
            duration: window.duration,
            source: source.clone(),
            key: source.path.clone(),
        })
    }

    /// Every crossfade window as (start, length, rendered).
    pub(super) fn windows(&self) -> Vec<(f64, f64, bool)> {
        self.windows
            .iter()
            .enumerate()
            .map(|(index, w)| (w.start, w.duration, self.ready.contains_key(&index)))
            .collect()
    }

    /// Whether `time` falls in a crossfade whose preview is still rendering.
    pub(super) fn pending_at(&self, time: f64) -> bool {
        self.windows.iter().enumerate().any(|(index, w)| {
            time >= w.start
                && time < w.start + w.duration
                && !self.ready.contains_key(&index)
                && !self.failed.contains(&index)
        })
    }

    fn cancel(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Release);
            self.retired.push(job.handle);
        }
    }
}

impl Drop for TransitionPreviews {
    fn drop(&mut self) {
        self.cancel();
        for handle in self.retired.drain(..) {
            let _ = handle.join();
        }
    }
}
