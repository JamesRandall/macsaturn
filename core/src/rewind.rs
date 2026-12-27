//! The last minute: snapshots that share the memory that didn't change,
//! and the controllers' inputs between them. The machine is deterministic,
//! so replaying from a snapshot reaches any instruction exactly.

use crate::console::{Console, HZ, Moment};
use crate::smpc::Device;
use crate::vdp2::WIDEST;
use std::collections::VecDeque;
use std::sync::Arc;

const PAGE: usize = 4096;

pub struct Snapshot {
    /// When it was, by the outside's clock; and exactly.
    pub at: u64,
    pub moment: Moment,
    pages: Vec<Arc<[u8]>>,
    /// Something from outside changed the machine here: what came before doesn't lead to it.
    edited: bool,
    /// A small picture: 80 x 60, RGBA.
    pub thumbnail: Vec<u32>,
}

/// A controller, as the host set it. `moved` is how far a mouse has gone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Input {
    pub at: Moment,
    pub port: usize,
    pub kind: u8,
    pub buttons: u16,
    pub sticks: [u8; 4],
    pub moved: [i16; 2],
}
impl Input {
    fn apply(&self, c: &mut Console) {
        let p = &mut c.bus.smpc.ports[self.port];
        p.device = Device::new(self.kind);
        p.buttons = self.buttons;
        p.sticks = self.sticks;
        for (to, by) in p.moved.iter_mut().zip(self.moved) {
            *to = (*to + by as i32).clamp(-10_000, 10_000);
        }
    }
}

pub struct Rewinder {
    pub snapshots: VecDeque<Snapshot>,
    inputs: VecDeque<Input>,
    pub interval: u64,
    pub keep: usize,
    pub enabled: bool,
}

impl Default for Rewinder {
    fn default() -> Self {
        Rewinder { snapshots: VecDeque::new(), inputs: VecDeque::new(), interval: HZ / 2, keep: 120, enabled: true }
    }
}

pub const THUMB: (usize, usize) = (80, 60);
/// A frame and a bit: replaying at least this much draws the whole of the picture.
const FRAME: u64 = HZ / 40;

impl Rewinder {
    pub fn reset(&mut self) {
        self.snapshots.clear();
        self.inputs.clear();
    }

    pub fn capture_if_due(&mut self, c: &mut Console) {
        let due = self.snapshots.back().is_none_or(|s| c.time() >= s.at + self.interval);
        if self.enabled && due {
            self.capture(c, false);
        }
    }

    /// Takes a snapshot now: also needed, as `edited`, after anything from outside that isn't an input.
    pub fn capture(&mut self, c: &mut Console, edited: bool) {
        if !self.enabled {
            return;
        }
        let state = c.save_state();
        let last = self.snapshots.back();
        let pages = state
            .chunks(PAGE)
            .enumerate()
            .map(|(i, p)| match last.and_then(|l| l.pages.get(i)) {
                Some(old) if **old == *p => old.clone(),
                _ => p.into(),
            })
            .collect();
        let v = &c.bus.vdp2;
        let (w, h) = THUMB;
        let thumbnail = (0..w * h).map(|i| v.picture[i / w * v.height / h * WIDEST + i % w * v.width / w] | 0xFF00_0000).collect();
        self.snapshots.push_back(Snapshot { at: c.time(), moment: c.moment(), pages, edited, thumbnail });
        while self.snapshots.len() > self.keep {
            self.snapshots.pop_front();
            let first = self.snapshots[0].moment;
            while self.inputs.front().is_some_and(|i| i.at < first) {
                self.inputs.pop_front();
            }
        }
    }

    /// Sets a controller, remembering when.
    pub fn input(&mut self, c: &mut Console, mut i: Input) {
        i.at = c.moment();
        let p = &c.bus.smpc.ports[i.port];
        if (p.device as u8, p.buttons, p.sticks, [0; 2]) == (i.kind, i.buttons, i.sticks, i.moved) {
            return;
        }
        i.apply(c);
        if self.enabled {
            self.inputs.push_back(i);
        }
    }

    /// The oldest moment there is to go back to.
    pub fn oldest(&self) -> Option<u64> {
        self.snapshots.front().map(|s| s.at)
    }

    fn restore(&self, c: &mut Console, i: usize) {
        let bytes: Vec<u8> = self.snapshots[i].pages.iter().flat_map(|p| p.iter().copied()).collect();
        let _ = c.load_state(&bytes);
    }

    /// The snapshot to start from to be somewhere before `at`.
    pub fn before(&self, at: Moment) -> Option<usize> {
        self.snapshots.iter().rposition(|s| s.moment < at)
    }

    /// Restores a snapshot and replays from it: quickly until `fast`, one of
    /// the machine's own times, and then an instruction at a time, until
    /// `done` says so (it's asked before each).
    pub fn replay(&self, c: &mut Console, from: usize, fast: u64, mut done: impl FnMut(&mut Console) -> bool) {
        self.restore(c, from);
        let start = self.snapshots[from].moment;
        let mut inputs = self.inputs.iter().filter(|i| i.at >= start).peekable();
        let mut edits = (from + 1..self.snapshots.len()).filter(|&i| self.snapshots[i].edited).peekable();
        loop {
            let at = c.moment();
            while let Some(i) = edits.next_if(|&i| self.snapshots[i].moment <= at) {
                self.restore(c, i);
            }
            while let Some(i) = inputs.next_if(|i| i.at <= at) {
                i.apply(c);
            }
            let next = inputs.peek().map_or(u64::MAX, |i| i.at.now).min(edits.peek().map_or(u64::MAX, |&i| self.snapshots[i].moment.now));
            // (A turn's always done by one after the longest it can be.)
            let quick = fast.min(next.saturating_sub(64));
            if c.now + 64 < quick {
                c.hasten(quick - 64);
                continue;
            }
            if c.now >= fast && done(c) {
                break;
            }
            c.step();
        }
        c.bus.scsp.out.clear();
        c.bus.seen.clear();
    }

    /// Goes to a moment in the past, exactly. What came after stays until
    /// the machine runs on: see `truncate`.
    pub fn go_to(&self, c: &mut Console, to: Moment) -> bool {
        // (From far enough back that the picture's all there, if that can be.)
        let i = self.snapshots.iter().rposition(|s| s.moment.now + FRAME <= to.now).or_else(|| self.snapshots.iter().position(|s| s.moment <= to));
        if let Some(i) = i {
            self.replay(c, i, to.now.saturating_sub(64), |c| c.moment() >= to);
        }
        i.is_some()
    }
    /// The same, for a time by the outside's clock.
    pub fn go_to_time(&self, c: &mut Console, at: u64) -> bool {
        let Some(i) = self.snapshots.iter().rposition(|s| s.at + FRAME <= at).or_else(|| self.snapshots.iter().position(|s| s.at <= at)) else { return false };
        // (Clocks only change at a snapshot's own rate or slower: so this doesn't go past it.)
        let s = &self.snapshots[i];
        let fast = s.moment.now + ((at - s.at) as f64 * 0.93) as u64;
        self.replay(c, i, fast.saturating_sub(64), |c| c.time() >= at);
        true
    }

    /// Forgets what was to come: the past has changed.
    pub fn truncate(&mut self, now: Moment) {
        while self.snapshots.back().is_some_and(|s| s.moment > now) {
            self.snapshots.pop_back();
        }
        while self.inputs.back().is_some_and(|i| i.at > now) {
            self.inputs.pop_back();
        }
    }

    /// Memory used, counting shared pages once.
    pub fn bytes(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        self.snapshots.iter().flat_map(|s| &s.pages).filter(|p| seen.insert(p.as_ptr())).map(|p| p.len()).sum()
    }
}
