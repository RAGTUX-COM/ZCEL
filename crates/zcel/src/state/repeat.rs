//! F4 and Ctrl+Y repeat the last command on what is selected now. A
//! command that can be repeated says so in its first line
//! ([`GridState::repeated`]); what it was asked for is kept, not what it
//! found: bold pressed on a plain cell repeats as "bold on", and one more
//! decimal place as the format it gave, as Excel repeats them
//! (`tools/oracle/windows/repeat.ps1`). Any other step leaves nothing to
//! repeat. The window repeats the commands that need it
//! (`workbook/repeat.rs`).

use std::fmt;
use std::rc::Rc;

use super::{GridState, PasteSpecial};

/// A command to run again.
#[derive(Clone)]
pub enum Again {
    /// Gives back how many values it discarded, as a merge does.
    Grid(Rc<dyn Fn(&mut GridState) -> usize>),
    /// AutoFit Column Width, which measures text.
    FitColumns,
    /// Paste, which reads the clipboard, and what was on it (a number that
    /// stands for it): something copied since is not pasted unasked.
    Paste(PasteSpecial, u64),
}

/// What a command gives back: nothing, or why it was refused.
pub(super) trait Outcome {
    fn refusal(&self) -> Option<String>;

    /// How many values the command discarded.
    fn discarded(&self) -> usize {
        0
    }
}

impl Outcome for () {
    fn refusal(&self) -> Option<String> {
        None
    }
}

impl<E: fmt::Display> Outcome for Result<(), E> {
    fn refusal(&self) -> Option<String> {
        self.as_ref().err().map(E::to_string)
    }
}

/// A merge, which says how many values it discarded.
impl<E: fmt::Display> Outcome for Result<usize, E> {
    fn refusal(&self) -> Option<String> {
        self.as_ref().err().map(E::to_string)
    }

    fn discarded(&self) -> usize {
        *self.as_ref().unwrap_or(&0)
    }
}

/// What was done last.
#[derive(Clone, Default)]
pub(super) struct Repeats {
    /// What the last command did, in order: a dialog may do several.
    last: Vec<Again>,
    /// The window is running a command, and nothing of it is in `last`
    /// yet.
    running: bool,
    fresh: bool,
    /// The command under way did, after something that can be repeated,
    /// something that cannot: no part of it is repeated by itself.
    spoiled: bool,
    /// A command that can be repeated is running: what it runs is its own.
    inside: bool,
    /// It is F4 that runs it.
    again: bool,
}

impl Repeats {
    /// What there is to repeat.
    pub(super) fn last(&self) -> &[Again] {
        &self.last
    }
}

impl fmt::Debug for Repeats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Repeats")
            .field("last", &self.last.len())
            .field("inside", &self.inside)
            .finish_non_exhaustive()
    }
}

impl GridState {
    /// The window starts a command: what it does is repeated together.
    pub fn begin_command(&mut self) {
        (self.repeats.running, self.repeats.fresh) = (true, true);
        self.repeats.spoiled = false;
    }

    pub fn end_command(&mut self) {
        (self.repeats.running, self.repeats.spoiled) = (false, false);
    }

    /// Runs `run`, in which another command uses one that can be repeated
    /// by itself: a PivotTable adds a sheet, a drag of a heading's edge
    /// sizes the lines selected. A step of it leaves nothing to repeat.
    pub fn as_part<R>(&mut self, run: impl FnOnce(&mut Self) -> R) -> R {
        let steps = self.steps_made;
        let nested = std::mem::replace(&mut self.repeats.inside, true);
        let result = run(self);
        self.repeats.inside = nested;
        if !nested && self.steps_made != steps {
            self.spoil();
        }
        result
    }

    fn spoil(&mut self) {
        self.repeats.last.clear();
        self.repeats.spoiled = self.repeats.running;
    }

    /// What there is to repeat, for the other windows on the book.
    pub(super) fn repeats_shared(&self) -> (Repeats, u64) {
        let last = self.repeats.last.clone();
        let repeats = Repeats {
            last,
            ..Repeats::default()
        };
        (repeats, self.steps_made)
    }

    /// Runs `command`, the function that calls this, and keeps it to be
    /// repeated if it made a step on the cells. `None` when it is part of
    /// another command, or this is the run just begun: the caller then
    /// does its work.
    pub(super) fn repeated<R: Outcome>(
        &mut self,
        command: impl Fn(&mut Self) -> R + 'static,
    ) -> Option<R> {
        // What is done to a drawing, or to the letters of an entry, is
        // nothing to do to cells.
        if self.repeats.inside || self.selected_drawing().is_some() {
            return None;
        }
        let (steps, refusals) = (self.steps_made, self.refusal_count());
        self.repeats.inside = true;
        let result = command(self);
        self.repeats.inside = false;
        if self.steps_made == steps || self.editor.is_some() {
            return Some(result);
        }
        if self.refusal_count() == refusals && result.refusal().is_none() {
            self.can_be_repeated(Again::Grid(Rc::new(move |s| {
                let result = command(s);
                if let Some(why) = result.refusal() {
                    s.refuse(&why);
                }
                result.discarded()
            })));
        } else {
            self.repeats.last.clear();
        }
        Some(result)
    }

    /// Keeps `again` as what the command under way did.
    pub fn can_be_repeated(&mut self, again: Again) {
        if self.repeats.inside || self.repeats.spoiled {
            return;
        }
        if !self.repeats.running || self.repeats.fresh {
            self.repeats.last.clear();
            self.repeats.fresh = false;
        }
        self.repeats.last.push(again);
    }

    /// A step was made. One that no repeatable command made leaves
    /// nothing to repeat of what was done before.
    pub(super) fn count_step(&mut self) {
        self.steps_made += 1;
        if self.repeats.inside {
            return;
        }
        if self.repeats.running && !self.repeats.fresh {
            self.spoil();
        } else {
            self.repeats.last.clear();
        }
    }

    /// The steps made so far, undone ones too.
    pub fn steps_made(&self) -> u64 {
        self.steps_made
    }

    /// Whether a command runs because it is repeated.
    pub(super) fn repeating(&self) -> bool {
        self.repeats.again
    }

    /// What F4 would run.
    pub fn to_repeat(&self) -> &[Again] {
        &self.repeats.last
    }

    /// Runs the last command again on the selection, as one undoable
    /// step. It stays the one to repeat. Returns how many values it
    /// discarded.
    pub fn repeat_on_grid(&mut self) -> usize {
        let last: Vec<_> = self
            .repeats
            .last
            .iter()
            .filter_map(|again| match again {
                Again::Grid(run) => Some(run.clone()),
                _ => None,
            })
            .collect();
        if self.repeats.inside || self.selected_drawing().is_some() || !self.commit() {
            return 0;
        }
        let mut discarded = 0;
        (self.repeats.inside, self.repeats.again) = (true, true);
        match &last[..] {
            [] => {}
            [run] => discarded = run(self),
            several => {
                let done = self.one_step(|s| {
                    discarded = several.iter().map(|run| run(s)).sum();
                    true
                });
                if !done {
                    discarded = 0;
                }
            }
        }
        (self.repeats.inside, self.repeats.again) = (false, false);
        discarded
    }
}
