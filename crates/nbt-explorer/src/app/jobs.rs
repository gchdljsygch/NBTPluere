//! Only the worker or the UI owns the live arena at any given time. Jobs are
//! dispatched between frames, so widgets never observe a half-applied edit.
use super::{
    tree::{visible_rows, VisibleRow},
    App,
};
use eframe::egui;
use nbt_model::NodeStore;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver};

type Completion = Box<dyn FnOnce(&mut App) + Send>;
type Work = Box<dyn FnOnce(&mut NodeStore) -> Completion + Send>;
struct JobResult {
    store: NodeStore,
    rows: Option<Vec<VisibleRow>>,
    finish: Completion,
}

#[derive(Default)]
pub(super) struct Jobs {
    queue: VecDeque<(&'static str, Work)>,
    running: Option<(&'static str, Receiver<JobResult>)>,
}

impl App {
    pub(super) fn jobs_idle(&self) -> bool {
        self.jobs.queue.is_empty() && self.jobs.running.is_none()
    }
    pub(super) fn schedule<T: Send + 'static>(
        &mut self,
        label: &'static str,
        work: impl FnOnce(&mut NodeStore) -> T + Send + 'static,
        finish: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        self.jobs.queue.push_back((
            label,
            Box::new(move |store| {
                let value = work(store);
                Box::new(move |app| finish(app, value))
            }),
        ));
    }

    pub(super) fn poll_jobs(&mut self, ctx: &egui::Context) -> Option<&'static str> {
        if let Some((label, rx)) = &self.jobs.running {
            match rx.try_recv() {
                Ok(JobResult {
                    store,
                    rows,
                    finish,
                }) => {
                    self.jobs.running = None;
                    self.store = store;
                    if let Some(rows) = rows {
                        self.visible = rows;
                        self.visible_revision = self.store.revision();
                    }
                    finish(self);
                    self.prune_selection();
                }
                Err(mpsc::TryRecvError::Empty) => return Some(label),
                Err(mpsc::TryRecvError::Disconnected) => {
                    unreachable!("worker returns the arena on unwind")
                }
            }
        }
        if self.jobs.queue.is_empty() && self.visible_revision != self.store.revision() {
            self.schedule("Updating tree...", |_| (), |_, _| ());
        }
        let (label, work) = self.jobs.queue.pop_front()?;
        let mut store = std::mem::take(&mut self.store);
        let revision = self.visible_revision;
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.jobs.running = Some((label, rx));
        std::thread::spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let finish = work(&mut store);
                let rows = (store.revision() != revision).then(|| visible_rows(&store));
                (rows, finish)
            }));
            let (rows, finish) = result.unwrap_or_else(|_| {
                (
                    None,
                    Box::new(|app| app.show_message("", "The background operation failed.")),
                )
            });
            let _ = tx.send(JobResult {
                store,
                rows,
                finish,
            });
            ctx.request_repaint();
        });
        Some(label)
    }
}
