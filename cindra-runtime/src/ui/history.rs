//! Undo and redo for one text input.
//!
//! Each entry is the whole string and selection from before a change. Inputs are
//! single lines, so keeping copies is cheap and cannot get out of step the way
//! replaying edits could.
//!
//! Typing is undone a word at a time, not a letter at a time: changes of the same
//! kind in a row share one entry until a space, a caret move or another kind of
//! change breaks the run.

/// How many steps back an input remembers.
const LIMIT: usize = 100;

/// An input's string and selection at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub text: String,
    /// Where the selection started, as a byte position.
    pub anchor: usize,
    /// Where the caret is.
    pub focus: usize,
}

/// The kind of change, to tell whether it continues the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Run {
    Typing,
    Backspace,
    Delete,
    /// Always an entry of its own: a paste, a cut, replacing a selection.
    Single,
}

#[derive(Default)]
pub(crate) struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    run: Option<Run>,
}

impl History {
    /// Records that a change of kind `run` happened to `before`.
    pub fn record(&mut self, before: Snapshot, run: Run) {
        let continues = run != Run::Single && self.run == Some(run);
        self.run = Some(run);
        self.redo.clear();
        if continues {
            return;
        }
        if self.undo.len() == LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(before);
    }

    /// Ends the current run, as moving the caret does.
    pub fn break_run(&mut self) {
        self.run = None;
    }

    /// What to go back to from `now`.
    pub fn undo(&mut self, now: Snapshot) -> Option<Snapshot> {
        let earlier = self.undo.pop()?;
        self.redo.push(now);
        self.run = None;
        Some(earlier)
    }

    /// What was undone last, to go forward to from `now`.
    pub fn redo(&mut self, now: Snapshot) -> Option<Snapshot> {
        let later = self.redo.pop()?;
        self.undo.push(now);
        self.run = None;
        Some(later)
    }

    /// Forgets everything, as when the app replaces the string.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
