use super::VisibleRow;
use nbt_model::NodeId;
use std::ops::Range;

/// A run of full-height rows, clipped as a group when its branch changes.
pub(super) struct Band {
    pub(super) rows: Range<usize>,
    hidden_before: usize,
    pub(super) changing: bool,
}

impl Band {
    pub(super) fn fixed(rows: Range<usize>) -> Self {
        Self {
            rows,
            hidden_before: 0,
            changing: false,
        }
    }

    // Coordinates are in row strides so zoom and spacing apply to the whole layout.
    pub(super) fn top(&self, openness: f32) -> f32 {
        (self.rows.start - self.hidden_before) as f32 + self.hidden_before as f32 * openness
    }

    pub(super) fn bottom(&self, openness: f32) -> f32 {
        let height = self.rows.len() as f32;
        self.top(openness)
            + if self.changing {
                height * openness
            } else {
                height
            }
    }

    pub(super) fn live_index(&self, index: usize, closing: bool) -> Option<usize> {
        if closing {
            (!self.changing).then(|| index - self.hidden_before)
        } else {
            Some(index)
        }
    }
}

pub(in crate::app) struct TreeAnimation {
    root: NodeId,
    pub(super) moving_expander: Option<NodeId>,
    started: f64,
    duration: f32,
    from: f32,
    pub(super) closing: bool,
    pub(super) bands: Vec<Band>,
    // Released descendants can still be painted, but never queried in the live arena.
    pub(super) outgoing: Vec<VisibleRow>,
}

fn descendants(rows: &[VisibleRow], root: NodeId) -> Option<Range<usize>> {
    let parent = rows.iter().position(|row| row.node == root)?;
    let start = parent + 1;
    let len = rows[start..]
        .iter()
        .take_while(|row| row.depth > rows[parent].depth)
        .count();
    Some(start..start + len)
}

impl TreeAnimation {
    pub(in crate::app) fn between(
        root: NodeId,
        old: Vec<VisibleRow>,
        new: &[VisibleRow],
        previous: Option<&Self>,
        now: f64,
        duration: f32,
    ) -> Option<Self> {
        if old.len() == new.len() || duration <= 0.0 {
            return None;
        }
        let before = descendants(&old, root)?;
        let after = descendants(new, root)?;
        let moving_expander =
            (old[before.start - 1].expanded != new[after.start - 1].expanded).then_some(root);
        let closing = after.len() < before.len();
        let (full, branch, stable) = if closing {
            (&old[..], before, &new[after])
        } else {
            (new, after, &old[before])
        };

        // Expansion preserves the order of existing rows. For Expand Children/Tree,
        // reveal each new run under its own parent while existing siblings slide down.
        let mut bands = Vec::new();
        let mut start = 0;
        let mut hidden = 0;
        let mut insert_gap = |gap: Range<usize>| {
            if start < gap.start {
                bands.push(Band {
                    rows: start..gap.start,
                    hidden_before: hidden,
                    changing: false,
                });
            }
            start = gap.end;
            bands.push(Band {
                hidden_before: hidden,
                rows: gap.clone(),
                changing: true,
            });
            hidden += gap.len();
        };
        let mut next = branch.start;
        for row in stable {
            let index = next
                + full[next..branch.end]
                    .iter()
                    .position(|r| r.node == row.node)?;
            if next < index {
                insert_gap(next..index);
            }
            next = index + 1;
        }
        if next < branch.end {
            insert_gap(next..branch.end);
        }
        if hidden != old.len().abs_diff(new.len()) {
            return None;
        }
        if start < full.len() {
            bands.push(Band {
                rows: start..full.len(),
                hidden_before: hidden,
                changing: false,
            });
        }
        let from = previous
            .filter(|a| a.root == root && a.closing != closing)
            .map(|a| a.openness(now))
            .unwrap_or(if closing { 1.0 } else { 0.0 });
        Some(Self {
            root,
            moving_expander,
            started: now,
            from,
            duration,
            closing,
            bands,
            outgoing: if closing { old } else { Vec::new() },
        })
    }

    pub(super) fn openness(&self, now: f64) -> f32 {
        let target = if self.closing { 0.0 } else { 1.0 };
        let distance = (target - self.from).abs();
        if distance == 0.0 {
            return target;
        }
        let t = ((now - self.started) as f32 / (self.duration * distance)).clamp(0.0, 1.0);
        if t >= 1.0 {
            return target;
        }
        self.from + (target - self.from) * t * t * (3.0 - 2.0 * t)
    }
}
