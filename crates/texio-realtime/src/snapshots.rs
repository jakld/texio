//! Which forked engine to go back to after an edit: TeXpresso's rollback logic
//! (`src/frontend/engine_tex.c`), separated from processes and sockets.
//!
//! The engine processes form a stack. Only the topmost one runs; every other one is a
//! snapshot that sleeps until the process above it is gone. A trace records which part of
//! which file was read when. An edit is undone by finding the first trace entry that used
//! the edited text, dropping all processes forked after it and letting the next one read the
//! new text.
//!
//! Differences from TeXpresso:
//!
//! - Times are milliseconds of engine run time measured by the server; the engine itself
//!   only reports a token count.
//! - Long reads of one file are split into several trace entries, so fences land closer to
//!   the times they are meant for.
//! - A snapshot that is used forks again at once. TeXpresso lets it run on, which loses the
//!   position for the next edit in the same place.
//! - At the limit, the snapshot that leaves the smallest gap goes, instead of thinning out
//!   exponentially towards the start. Snapshots made for an edit are kept longest.

use std::collections::VecDeque;

use crate::vfs::{Change, EVERYTHING, FileId, UNOPENED};

/// Engine run time between two snapshots. TeXpresso uses 500; this bounds how long the first
/// edit in a new place takes, and a fork costs just 2 to 3 ms.
pub const INTERVAL_MS: u32 = 200;
/// Most processes alive at the same time, including the running one.
pub const MAX_PROCESSES: usize = 32;
/// Reads of one file within this time share a trace entry.
const MERGE_MS: u32 = 10;
/// How far before an edit the next snapshot is taken, in bytes. Typing then stays after it.
const FENCE_MARGIN: i64 = 64;
const MAX_FENCES: usize = 16;

/// "From `start` to `time`, `file` was read on from `before`."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceEntry {
    pub file: FileId,
    /// How much of the file had been seen before.
    pub before: i64,
    pub start: u32,
    pub time: u32,
}

/// A place to fork at when the engine is about to read past it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fence {
    pub file: FileId,
    pub position: i64,
}

/// What to do with a `READ` query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadAction {
    Fork,
    /// Answer with at most this many bytes.
    Serve(u32),
}

/// A sleeping process.
#[derive(Debug)]
struct Snapshot<P, S> {
    process: P,
    state: S,
    trace_len: usize,
    time: u32,
    /// Made by a fence, close to the last edit.
    at_fence: bool,
}

/// The position an edit leads back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// Everything from this trace entry on is invalid.
    pub trace_len: usize,
    /// The change responsible for it.
    pub change: Change,
}

/// The stack of engine processes `P` with their saved states `S`, and the trace.
#[derive(Debug)]
pub struct History<P, S> {
    trace: Vec<TraceEntry>,
    sleeping: Vec<Snapshot<P, S>>,
    top: Option<P>,
    /// Earliest first.
    fences: VecDeque<Fence>,
    /// The topmost process was just woken up and has to leave a snapshot behind.
    refork: bool,
    /// The next fork is caused by a fence.
    fork_at_fence: bool,
}

impl<P, S> Default for History<P, S> {
    fn default() -> Self {
        History {
            trace: Vec::new(),
            sleeping: Vec::new(),
            top: None,
            fences: VecDeque::new(),
            refork: false,
            fork_at_fence: false,
        }
    }
}

impl<P, S: Clone> History<P, S> {
    /// Starts over with a fresh process.
    pub fn restart(&mut self, process: P) {
        self.clear();
        self.top = Some(process);
    }

    /// Drops all processes, topmost first.
    pub fn clear(&mut self) {
        self.top = None;
        while self.sleeping.pop().is_some() {}
        self.trace.clear();
        self.fences.clear();
        self.refork = false;
    }

    pub fn top(&mut self) -> Option<&mut P> {
        self.top.as_mut()
    }

    /// Number of snapshots besides the running process.
    pub fn snapshots(&self) -> usize {
        self.sleeping.len()
    }

    pub fn trace(&self) -> &[TraceEntry] {
        &self.trace
    }

    /// Records that `file`, of which `before` had been seen, was read on.
    pub fn record(&mut self, file: FileId, before: i64, time: u32) {
        let floor = self.sleeping.last().map_or(0, |s| s.trace_len);
        if self.trace.len() > floor
            && let Some(last) = self.trace.last_mut()
            && last.file == file
            // opening and reading stay apart: a file can only be fenced once it is open
            && last.before != UNOPENED
            && time.saturating_sub(last.start) < MERGE_MS
        {
            last.time = time;
            return;
        }
        self.trace.push(TraceEntry {
            file,
            before,
            start: time,
            time,
        });
    }

    fn need_snapshot(&self, time: u32) -> bool {
        let last = match self.sleeping.last() {
            // Nothing has been read since the last one: it would be the same again.
            Some(s) if s.trace_len == self.trace.len() => return false,
            Some(s) => s.time,
            None => 0,
        };
        // Pending fences are better places, unless the engine does not get there any more.
        let interval = if self.fences.is_empty() {
            INTERVAL_MS
        } else {
            2 * INTERVAL_MS
        };
        time > last.saturating_add(interval)
    }

    /// Decides about a `READ` of `size` bytes at `pos`.
    pub fn on_read(
        &mut self,
        file: FileId,
        pos: i64,
        size: u32,
        time: u32,
        can_fork: bool,
    ) -> ReadAction {
        // Fences that were passed without a chance to fork are of no use any more. Earlier
        // ones that have not been reached before a later one never will be.
        while let Some(i) = self
            .fences
            .iter()
            .rposition(|f| f.file == file && f.position < pos)
        {
            self.fences.drain(..=i);
        }
        if !can_fork {
            return ReadAction::Serve(size);
        }
        let reached = self
            .fences
            .iter()
            .rposition(|f| f.file == file && f.position == pos);
        if let Some(i) = reached {
            self.fences.drain(..=i);
            // A snapshot of this very position may exist already.
            let here = self
                .sleeping
                .last()
                .is_some_and(|s| s.trace_len == self.trace.len() && s.time == time);
            if !here || self.refork {
                self.refork = false;
                self.fork_at_fence = true;
                return ReadAction::Fork;
            }
        }
        if self.refork {
            self.refork = false;
            self.fork_at_fence = true;
            return ReadAction::Fork;
        }
        if self.need_snapshot(time) {
            self.fork_at_fence = false;
            return ReadAction::Fork;
        }
        let limit = self
            .fences
            .iter()
            .filter(|f| f.file == file && f.position < pos + i64::from(size))
            .map(|f| (f.position - pos) as u32)
            .min();
        ReadAction::Serve(limit.unwrap_or(size))
    }

    /// The topmost process has forked: `child` runs on, the parent sleeps with `state`.
    pub fn forked(&mut self, child: P, state: S, time: u32) {
        let parent = self.top.replace(child).expect("only a process can fork");
        self.sleeping.push(Snapshot {
            process: parent,
            state,
            trace_len: self.trace.len(),
            time,
            at_fence: std::mem::take(&mut self.fork_at_fence),
        });
        if self.sleeping.len() + 1 > MAX_PROCESSES {
            self.thin_out();
        }
    }

    /// Drops the snapshot that will be missed least.
    fn thin_out(&mut self) {
        // The last one stays: it is the fallback for a stuck process.
        let last = self.sleeping.len() - 1;
        let gap = |i: usize| {
            let before = if i == 0 { 0 } else { self.sleeping[i - 1].time };
            self.sleeping[i + 1].time.saturating_sub(before)
        };
        let best = |fences: bool| {
            (0..last)
                .filter(|&i| fences || !self.sleeping[i].at_fence)
                .min_by_key(|&i| gap(i))
        };
        if let Some(i) = best(false).or_else(|| best(true)) {
            self.sleeping.remove(i);
        }
    }

    /// The first trace entry that depends on one of the `changes`, if any does.
    pub fn target(&self, seen: impl Fn(FileId) -> i64, changes: &[Change]) -> Option<Target> {
        changes
            .iter()
            .filter_map(|&change| {
                // "Seen up to n" includes having noticed that the file ends there, so an
                // edit right at n counts.
                let mut seen = seen(change.file);
                if seen < change.offset {
                    return None;
                }
                let mut trace_len = self.trace.len();
                while seen >= change.offset && trace_len > 0 {
                    trace_len -= 1;
                    let entry = &self.trace[trace_len];
                    if entry.file == change.file {
                        seen = entry.before;
                    }
                }
                Some(Target { trace_len, change })
            })
            .min_by_key(|t| t.trace_len)
    }

    /// Drops all processes that depend on trace entries from `trace_len` on and returns the
    /// state and time of the one that goes on. `None` if a new engine has to be started.
    pub fn roll_back(&mut self, trace_len: usize) -> Option<(S, u32)> {
        self.top = None;
        while self
            .sleeping
            .last()
            .is_some_and(|s| s.trace_len > trace_len)
        {
            self.sleeping.pop();
        }
        self.fences.clear();
        self.wake()
    }

    /// Gives up the topmost process, which is stuck or dead, for the snapshot below it.
    pub fn fall_back(&mut self) -> Option<(S, u32)> {
        self.top = None;
        self.wake()
    }

    fn wake(&mut self) -> Option<(S, u32)> {
        let Some(s) = self.sleeping.pop() else {
            self.clear();
            return None;
        };
        self.top = Some(s.process);
        self.trace.truncate(s.trace_len);
        self.refork = true;
        Some((s.state, s.time))
    }

    /// Plans snapshots shortly before `target`, for the next edits in the same place: one
    /// right before the change and others with doubling distance in time. Has to be called
    /// before [`roll_back`](Self::roll_back), which needs the result.
    pub fn plan_fences(&self, target: Target, can_fence: impl Fn(FileId) -> bool) -> Vec<Fence> {
        let Some(entry) = self.trace.get(target.trace_len) else {
            return Vec::new();
        };
        let offset = (target.change.offset - FENCE_MARGIN) & !(FENCE_MARGIN - 1);
        let mut fences = vec![Fence {
            file: target.change.file,
            position: offset.max(entry.before).max(0),
        }];
        let floor = self
            .sleeping
            .iter()
            .rfind(|s| s.trace_len <= target.trace_len)
            .map_or(0, |s| s.trace_len);
        let mut delta = 50;
        let mut time = i64::from(entry.time) - 10;
        for e in self.trace[floor..=target.trace_len].iter().rev() {
            if fences.len() == MAX_FENCES {
                break;
            }
            if i64::from(e.time) <= time
                && e.before != UNOPENED
                && e.before != EVERYTHING
                && can_fence(e.file)
            {
                fences.push(Fence {
                    file: e.file,
                    position: e.before,
                });
                time -= delta;
                delta *= 2;
            }
        }
        fences.reverse();
        fences
    }

    pub fn set_fences(&mut self, fences: Vec<Fence>) {
        self.fences = fences.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const A: FileId = FileId(0);
    const B: FileId = FileId(1);

    /// A simulated engine that reads a list of files line by line, taking `cost` ms per line.
    /// Its "output" is everything it has read.
    struct Sim {
        files: HashMap<FileId, String>,
        script: Vec<FileId>,
        history: History<u32, State>,
        state: State,
        next_process: u32,
        lines_run: usize,
        cost: u32,
    }

    #[derive(Debug, Clone, Default)]
    struct State {
        step: usize,
        pos: usize,
        seen: HashMap<FileId, i64>,
        time: u32,
        out: String,
    }

    impl Sim {
        fn new(files: &[(FileId, String)], script: &[FileId], cost: u32) -> Self {
            let mut s = Sim {
                files: files.iter().cloned().collect(),
                script: script.to_vec(),
                history: History::default(),
                state: State::default(),
                next_process: 1,
                lines_run: 0,
                cost,
            };
            s.history.restart(0);
            s
        }

        fn seen(&self, f: FileId) -> i64 {
            self.state.seen.get(&f).copied().unwrap_or(UNOPENED)
        }

        fn see(&mut self, f: FileId, pos: i64) {
            let before = self.seen(f);
            if pos > before {
                self.history.record(f, before, self.state.time);
                self.state.seen.insert(f, pos);
            }
        }

        fn run(&mut self, lines: usize) {
            for _ in 0..lines {
                let Some(&f) = self.script.get(self.state.step) else {
                    return;
                };
                self.see(f, 0);
                // read up to the end of the line; fences may cut that into pieces
                loop {
                    let text = &self.files[&f];
                    let rest = &text[self.state.pos..];
                    let line = rest.find('\n').map_or(rest.len(), |n| n + 1) as u32;
                    let action = self.history.on_read(
                        f,
                        self.state.pos as i64,
                        line.max(1),
                        self.state.time,
                        true,
                    );
                    match action {
                        ReadAction::Fork => {
                            self.history.forked(
                                self.next_process,
                                self.state.clone(),
                                self.state.time,
                            );
                            self.next_process += 1;
                            assert!(self.history.snapshots() < MAX_PROCESSES);
                        }
                        ReadAction::Serve(n) => {
                            assert!(n > 0);
                            let piece = rest[..rest.len().min(n as usize)].to_owned();
                            self.state.out.push_str(&piece);
                            self.state.pos += piece.len();
                            self.see(f, self.state.pos as i64);
                            if piece.is_empty() {
                                self.state.step += 1;
                                self.state.pos = 0;
                                break;
                            }
                            if piece.ends_with('\n') {
                                break;
                            }
                        }
                    }
                }
                self.lines_run += 1;
                self.state.time += self.cost;
            }
        }

        /// Returns how many lines had to be read again up to the old position.
        fn edit(&mut self, f: FileId, text: String) -> usize {
            let offset = crate::vfs::common_prefix(self.files[&f].as_bytes(), text.as_bytes());
            self.files.insert(f, text);
            let change = Change {
                file: f,
                offset: offset as i64,
            };
            if let Some(target) = self.history.target(|f| self.seen(f), &[change]) {
                let fences = self.history.plan_fences(target, |_| true);
                match self.history.roll_back(target.trace_len) {
                    Some((state, time)) => {
                        assert_eq!(state.time, time);
                        self.state = state;
                    }
                    None => {
                        self.history.restart(self.next_process);
                        self.next_process += 1;
                        self.state = State::default();
                    }
                }
                self.history.set_fences(fences);
                // nothing that goes on may have used the changed text
                assert!(self.seen(f) < change.offset);
            }
            let start = self.lines_run;
            self.run(usize::MAX);
            self.lines_run - start
        }

        fn check(&self) {
            let expected: String = self.script.iter().map(|f| self.files[f].as_str()).collect();
            assert_eq!(self.state.out, expected);
        }
    }

    fn lines(prefix: &str, n: usize) -> String {
        (0..n).map(|i| format!("{prefix} line {i}\n")).collect()
    }

    #[test]
    fn snapshots_every_interval() {
        let mut s = Sim::new(&[(A, lines("a", 100))], &[A], 20);
        s.run(usize::MAX);
        s.check();
        // 100 lines × 20 ms, one snapshot every 220 ms
        let times: Vec<u32> = s.history.sleeping.iter().map(|s| s.time).collect();
        assert_eq!(times, (1..=9).map(|i| i * 220).collect::<Vec<_>>());
    }

    #[test]
    fn repeated_edits_restart_close_to_the_change() {
        let mut s = Sim::new(&[(A, lines("a", 100)), (B, lines("b", 400))], &[A, B], 20);
        s.run(usize::MAX);
        let mut text = s.files[&B].clone();
        let at = text.find("b line 250").unwrap();
        let total = s.lines_run;

        text.insert(at, 'x');
        let first = s.edit(B, text.clone());
        s.check();
        assert!(first < total, "{first} of {total}");

        for i in 1..20 {
            text.insert(at + i, 'y');
            let before = text[..at].matches('\n').count();
            let after = text.matches('\n').count() - before;
            let again = s.edit(B, text.clone());
            s.check();
            // only a few lines (the margin of the fence) in front of the edit
            assert!(again <= after + 10, "{again} > {after}");
        }
        // an edit a bit further up profits from the other fences
        let up = text.find("b line 247").unwrap();
        text.insert(up, 'z');
        let after = text[up..].matches('\n').count();
        let again = s.edit(B, text);
        s.check();
        assert!(again <= after + 12, "{again} > {after}");
    }

    #[test]
    fn edits_in_unread_text_change_nothing() {
        let mut s = Sim::new(&[(A, lines("a", 100))], &[A], 20);
        s.run(10);
        let time = s.state.time;
        let text = s.files[&A].replace("line 90", "line ninety");
        let change = Change {
            file: A,
            offset: 1000,
        };
        assert_eq!(s.history.target(|f| s.seen(f), &[change]), None);
        s.files.insert(A, text);
        assert_eq!(s.state.time, time);
        s.run(usize::MAX);
        s.check();
    }

    #[test]
    fn growing_at_the_end_is_noticed() {
        let mut s = Sim::new(&[(A, lines("a", 60)), (B, lines("b", 60))], &[A, B], 20);
        s.run(usize::MAX);
        let text = format!("{}one more\n", s.files[&A]);
        s.edit(A, text);
        s.check();
    }

    #[test]
    fn earliest_change_wins() {
        let mut h: History<u32, ()> = History::default();
        h.restart(0);
        h.record(A, UNOPENED, 0);
        h.record(A, 0, 5);
        h.record(B, UNOPENED, 100);
        h.record(B, 0, 120);
        h.record(A, 50, 200);
        let seen = |f: FileId| if f == A { 80 } else { 30 };
        let change = |file, offset| Change { file, offset };
        let target = |changes: &[Change]| h.target(seen, changes).map(|t| t.trace_len);
        assert_eq!(target(&[change(A, 81)]), None);
        assert_eq!(target(&[change(A, 80)]), Some(4));
        assert_eq!(target(&[change(A, 50)]), Some(1));
        assert_eq!(target(&[change(A, 60), change(B, 10)]), Some(3));
        assert_eq!(target(&[change(B, 0)]), Some(2));
    }

    #[test]
    fn reads_are_merged_but_not_across_snapshots() {
        let mut h: History<u32, ()> = History::default();
        h.restart(0);
        h.record(A, UNOPENED, 0);
        h.record(A, 0, 1);
        h.record(A, 10, 2);
        assert_eq!(h.trace().len(), 2);
        assert_eq!(h.trace()[1].time, 2);
        h.forked(1, (), 3);
        h.record(A, 20, 4);
        assert_eq!(h.trace().len(), 3);
        h.record(A, 30, 4 + MERGE_MS);
        assert_eq!(h.trace().len(), 4);
    }

    #[test]
    fn fences_double_their_distance() {
        let mut h: History<u32, ()> = History::default();
        h.restart(0);
        h.record(A, UNOPENED, 0);
        for i in 0..100 {
            h.record(A, i * 100, (i * 10) as u32);
        }
        let target = h
            .target(
                |_| 10_000,
                &[Change {
                    file: A,
                    offset: 9_050,
                }],
            )
            .unwrap();
        assert_eq!(h.trace()[target.trace_len].before, 9_000);
        let positions: Vec<i64> = h
            .plan_fences(target, |_| true)
            .iter()
            .map(|f| f.position)
            .collect();
        // 10, 60, 160, 360, 760 ms before the edit at 900 ms
        assert_eq!(positions, [1_400, 5_400, 7_400, 8_400, 8_900, 9_000]);
        assert_eq!(h.plan_fences(target, |_| false).len(), 1);
    }

    #[test]
    fn limit_keeps_snapshots_spread_out() {
        let mut s = Sim::new(&[(A, lines("a", 5000))], &[A], 20);
        s.run(usize::MAX);
        assert_eq!(s.history.snapshots(), MAX_PROCESSES - 1);
        let times: Vec<u32> = s.history.sleeping.iter().map(|s| s.time).collect();
        let widest = times.windows(2).map(|w| w[1] - w[0]).max().unwrap();
        // 100 s of run time: an even spread would be 3.2 s
        assert!(widest < 8_000, "{times:?}");
        let text = s.files[&A].replace("line 2500\n", "line X\n");
        s.edit(A, text);
        s.check();
    }

    #[test]
    fn fallback_uses_the_previous_snapshot() {
        let mut s = Sim::new(&[(A, lines("a", 100))], &[A], 20);
        s.run(usize::MAX);
        let n = s.history.snapshots();
        let (state, time) = s.history.fall_back().unwrap();
        assert!(time > 0 && state.time == time);
        s.state = state;
        s.run(usize::MAX);
        s.check();
        // it has left a snapshot behind again
        assert_eq!(s.history.snapshots(), n);
        for _ in 0..n {
            assert!(s.history.fall_back().is_some());
        }
        assert!(s.history.fall_back().is_none());
        assert!(s.history.top().is_none());
        assert!(s.history.trace().is_empty());
    }

    #[test]
    fn unreachable_fences_do_not_block_snapshots() {
        let mut s = Sim::new(&[(A, lines("a", 200))], &[A], 20);
        s.history.set_fences(vec![Fence {
            file: B,
            position: 0,
        }]);
        s.run(usize::MAX);
        assert!(s.history.snapshots() >= 2);
    }
}
