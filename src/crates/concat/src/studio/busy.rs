// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah
//! Shared app-wide loading overlay state for background UI tasks.

use std::sync::atomic::Ordering;

use super::*;

/// Live state for the shared background-task loading overlay.
pub struct BusyTask {
    pub(crate) id: u64,
    pub(crate) claimed_path: Option<String>,
    pub(crate) project_epoch: Option<u64>,
    pub(crate) title: String,
    pub(crate) status: String,
    pub(crate) detail: String,
    pub(crate) note: String,
    /// `0.0..=1.0` when determinate, `< 0.0` for an indeterminate pulse.
    pub(crate) progress: f32,
    pub(crate) cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) cancelling: bool,
}

impl Studio {
    /// True while a background task holds the shared loading overlay.
    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }

    /// Starts a new busy task on the shared loading overlay and returns a
    /// `Send`-safe [`BusyHandle`] for progress updates and completion.
    pub fn start_busy(
        &mut self,
        title: impl Into<String>,
        status: impl Into<String>,
        note: impl Into<String>,
        cancellable: bool,
        project_scoped: bool,
    ) -> BusyHandle {
        let id = self.next_busy_id;
        self.next_busy_id += 1;
        let cancel = cancellable.then(|| Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let project_epoch = project_scoped.then(crate::host::project_epoch);
        self.busy = Some(BusyTask {
            id,
            claimed_path: None,
            project_epoch,
            title: title.into(),
            status: status.into(),
            detail: String::new(),
            note: note.into(),
            progress: -1.0,
            cancel: cancel.clone(),
            cancelling: false,
        });
        BusyHandle::new(id, cancel)
    }

    /// Requests cancellation of the active busy task, if it is cancellable.
    pub fn cancel_busy(&mut self) {
        if let Some(task) = self.busy.as_mut()
            && let Some(flag) = &task.cancel
        {
            flag.store(true, Ordering::Relaxed);
            task.cancelling = true;
            task.status = t("loading.cancelling");
        }
    }

    /// Clears `self.busy` if its id matches `id`, returning whether it matched.
    pub fn clear_busy_if(&mut self, id: u64) -> bool {
        if self.busy.as_ref().is_some_and(|task| task.id == id) {
            self.busy = None;
            true
        } else {
            false
        }
    }

    /// Updates status, detail, and progress for task `id`. Preserves
    /// `"Cancelling…"` once cancellation has been requested.
    pub fn update_busy(&mut self, id: u64, status: String, detail: String, progress: f32) {
        if let Some(task) = self.busy.as_mut().filter(|task| task.id == id) {
            if !task.cancelling {
                task.status = status;
            }
            task.detail = detail;
            task.progress = progress;
        }
    }

    /// Updates the heading of task `id`.
    pub fn update_busy_title(&mut self, id: u64, title: String) {
        if let Some(task) = self.busy.as_mut().filter(|task| task.id == id) {
            task.title = title;
        }
    }

    /// Records the `open_projects` lock path owned by task `id`.
    pub fn set_busy_claimed_path(&mut self, id: u64, path: String) {
        if let Some(task) = self.busy.as_mut().filter(|task| task.id == id) {
            task.claimed_path = Some(path);
        }
    }

    /// Cancels any active busy task, releases any claimed project lock, and
    /// clears the overlay (called when saving/closing the window).
    pub fn abort_busy_on_close(&mut self) {
        if let Some(task) = self.busy.take() {
            if let Some(flag) = &task.cancel {
                flag.store(true, Ordering::Relaxed);
            }
            if let Some(path) = task.claimed_path
                && !path.is_empty()
            {
                self.host.open_projects.release(&path);
            }
        }
    }

    /// Cancels and clears any busy task scoped to the closing project.
    pub fn abort_project_busy(&mut self) {
        if self
            .busy
            .as_ref()
            .is_some_and(|task| task.project_epoch.is_some())
            && let Some(task) = self.busy.take()
            && let Some(flag) = &task.cancel
        {
            flag.store(true, Ordering::Relaxed);
        }
    }

    /// Publishes only the shared loading overlay state.
    pub fn publish_busy(&self, app: &App) {
        app.set_loading(match &self.busy {
            Some(task) => LoadingData {
                open: true,
                title: task.title.as_str().into(),
                status: task.status.as_str().into(),
                detail: task.detail.as_str().into(),
                note: task.note.as_str().into(),
                progress: task.progress,
                cancellable: task.cancel.is_some(),
                cancelling: task.cancelling,
            },
            None => LoadingData::default(),
        });
    }
}

#[cfg(test)]
mod busy_tests {
    use super::*;

    #[test]
    fn busy_handle_tracks_cancellation_flag() {
        let uncancellable = BusyHandle::new(1, None);
        assert_eq!(uncancellable.id(), 1);
        assert!(!uncancellable.is_cancelled());
        assert!(uncancellable.cancel_flag().is_none());

        let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancellable = BusyHandle::new(2, Some(Arc::clone(&flag)));
        assert_eq!(cancellable.id(), 2);
        assert!(!cancellable.is_cancelled());
        flag.store(true, Ordering::Relaxed);
        assert!(cancellable.is_cancelled());
    }
}
