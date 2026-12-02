//! Only the worker or the UI owns the live arena at any given time. Jobs are
//! dispatched between frames, so widgets never observe a half-applied edit.
use super::{
    tree::{visible_rows, VisibleRow},
    App,
};
use crate::ui_text::{tr, TextKey};
use eframe::egui;
use nbt_model::{NodeId, NodeStore};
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
    queue: VecDeque<(JobKind, Work)>,
    running: Option<(JobKind, Receiver<JobResult>)>,
    started: f64,
}

#[derive(Clone, Copy)]
pub(super) enum JobKind {
    Background(TextKey),
    ExpandCollapse(NodeId),
}

impl From<TextKey> for JobKind {
    fn from(label: TextKey) -> Self {
        Self::Background(label)
    }
}

impl JobKind {
    fn label(self) -> &'static str {
        match self {
            Self::Background(label) => tr(label),
            Self::ExpandCollapse(_) => tr(TextKey::UpdatingTree),
        }
    }
}

impl App {
    pub(super) fn jobs_idle(&self) -> bool {
        self.jobs.queue.is_empty() && self.jobs.running.is_none()
    }
    pub(super) fn schedule<T: Send + 'static>(
        &mut self,
        kind: impl Into<JobKind>,
        work: impl FnOnce(&mut NodeStore) -> T + Send + 'static,
        finish: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        self.jobs.queue.push_back((
            kind.into(),
            Box::new(move |store| {
                let value = work(store);
                Box::new(move |app| finish(app, value))
            }),
        ));
    }

    pub(super) fn poll_jobs(&mut self, ctx: &egui::Context) -> Option<&'static str> {
        if let Some((kind, rx)) = &self.jobs.running {
            match rx.try_recv() {
                Ok(JobResult {
                    store,
                    rows,
                    finish,
                }) => {
                    let kind = *kind;
                    self.jobs.running = None;
                    self.store = store;
                    if let Some(rows) = rows {
                        let old = std::mem::replace(&mut self.visible, rows);
                        self.tree_animation = match kind {
                            JobKind::ExpandCollapse(node) => super::tree::TreeAnimation::between(
                                node,
                                old,
                                &self.visible,
                                self.tree_animation.as_ref(),
                                ctx.input(|i| i.time),
                                ctx.global_style().animation_time,
                            ),
                            JobKind::Background(_) => None,
                        };
                        self.visible_revision = self.store.revision();
                    }
                    finish(self);
                    self.prune_selection();
                }
                Err(mpsc::TryRecvError::Empty) => return Some(kind.label()),
                Err(mpsc::TryRecvError::Disconnected) => {
                    unreachable!("worker returns the arena on unwind")
                }
            }
        }
        if self.jobs.queue.is_empty() && self.visible_revision != self.store.revision() {
            self.schedule(TextKey::UpdatingTree, |_| (), |_, _| ());
        }
        let (kind, work) = self.jobs.queue.pop_front()?;
        let mut store = std::mem::take(&mut self.store);
        let revision = self.visible_revision;
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.jobs.started = ctx.input(|i| i.time);
        self.jobs.running = Some((kind, rx));
        std::thread::spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let finish = work(&mut store);
                let rows = (store.revision() != revision).then(|| visible_rows(&store));
                (rows, finish)
            }));
            let (rows, finish) = result.unwrap_or_else(|_| {
                (
                    None,
                    Box::new(|app| app.show_message("", tr(TextKey::BackgroundOperationFailed))),
                )
            });
            let _ = tx.send(JobResult {
                store,
                rows,
                finish,
            });
            ctx.request_repaint();
        });
        Some(kind.label())
    }

    pub(super) fn busy_indicator_due(&self, ctx: &egui::Context) -> bool {
        let remaining = 0.25 - (ctx.input(|i| i.time) - self.jobs.started);
        if remaining > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        }
        remaining <= 0.0
    }
}
