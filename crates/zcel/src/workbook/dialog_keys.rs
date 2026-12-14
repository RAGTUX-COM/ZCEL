//! The keyboard in a dialog, as Excel's dialogs have it: which control Tab
//! and Shift+Tab go to, where an arrow key moves within a set of radio
//! buttons or a list, and what Space and Enter do on the control that has
//! the focus. This is the traversal alone, over the kinds of the controls
//! in the order the dialog made them; it knows nothing of how a control is
//! drawn or what pressing it runs (`dialog.rs` holds those), so it is
//! tested here without a window.

/// What a control of a dialog is to the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// A push button: Space and Enter press it.
    Button,
    /// A checkbox: Space ticks or clears it.
    Check,
    /// A radio button of the set `group`, or with `None` one by itself.
    /// Tab goes to a set once, to its chosen button; the arrows move the
    /// choice within it.
    Radio { chosen: bool, group: Option<usize> },
    /// A text field: typing, Space and the arrows are its own.
    Field,
    /// A row of the list `list`. Tab goes to a list once, to its selected
    /// row; Up and Down move the selection.
    Row { selected: bool, list: usize },
}

/// A key the dialog's controls answer together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    Space,
    Enter,
}

/// What a key does, given the controls and the one with the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    /// The focus moves to this control.
    Focus(usize),
    /// The focus moves to this control, which is chosen as by a press: an
    /// arrow in a set of radio buttons or a list.
    Choose(usize),
    /// This control, which has the focus, is pressed.
    Press(usize),
    /// The key is the dialog's own: Enter presses its default button, and
    /// a key in a text field edits the text.
    Pass,
    /// The key does nothing here.
    Nothing,
}

/// The set a control belongs to, when it shares one tab stop with others.
fn set_of(kind: Kind) -> Option<(bool, usize)> {
    match kind {
        Kind::Radio {
            group: Some(group), ..
        } => Some((false, group)),
        Kind::Row { list, .. } => Some((true, list)),
        _ => None,
    }
}

/// Whether a control is the chosen one of its set.
fn is_chosen(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Radio { chosen: true, .. } | Kind::Row { selected: true, .. }
    )
}

/// The controls of the set `at` is in, in order.
fn members(kinds: &[Kind], at: usize) -> Vec<usize> {
    match set_of(kinds[at]) {
        Some(set) => (0..kinds.len())
            .filter(|i| set_of(kinds[*i]) == Some(set))
            .collect(),
        None => vec![at],
    }
}

/// Whether Tab stops at `at`: every control by itself does, and of a set
/// its chosen control, or its first when none is chosen.
pub(super) fn is_tab_stop(kinds: &[Kind], at: usize) -> bool {
    let members = members(kinds, at);
    let stop = members
        .iter()
        .copied()
        .find(|i| is_chosen(kinds[*i]))
        .unwrap_or(members[0]);
    stop == at
}

/// Where Tab (`forward`) or Shift+Tab goes from `current`, around the
/// dialog's controls and back to the first. With no control focused yet
/// Tab goes to the first and Shift+Tab to the last.
pub(super) fn tab(kinds: &[Kind], current: Option<usize>, forward: bool) -> Option<usize> {
    let count = kinds.len();
    let current = current.filter(|c| *c < count);
    let from = current.map(|c| members(kinds, c));
    let outside = |i: &usize| {
        is_tab_stop(kinds, *i) && from.as_ref().is_none_or(|members| !members.contains(i))
    };
    let found = match (current, forward) {
        (None, true) => (0..count).find(outside),
        (None, false) => (0..count).rev().find(outside),
        (Some(c), true) => (1..count).map(|step| (c + step) % count).find(outside),
        (Some(c), false) => (1..count)
            .map(|step| (c + count - step) % count)
            .find(outside),
    };
    // A dialog whose only stop is the set the focus is in keeps it there.
    found.or(current)
}

/// Where an arrow goes from `current`: to the next or the last control of
/// its set. Radio buttons go round, as Windows has them; a list stops at
/// its ends.
fn arrow(kinds: &[Kind], current: usize, forward: bool) -> Option<usize> {
    let (list, _) = set_of(kinds[current])?;
    let members = members(kinds, current);
    let at = members.iter().position(|i| *i == current)?;
    let count = members.len();
    let to = match (forward, list) {
        (true, true) => (at + 1).min(count - 1),
        (false, true) => at.saturating_sub(1),
        (true, false) => (at + 1) % count,
        (false, false) => (at + count - 1) % count,
    };
    (to != at).then(|| members[to])
}

/// What `key` does in a dialog whose controls are `kinds`, the focus on
/// `current` (`None` before any control has it).
pub(super) fn press(kinds: &[Kind], current: Option<usize>, key: Key) -> Outcome {
    if kinds.is_empty() {
        return Outcome::Pass;
    }
    let current = current.filter(|c| *c < kinds.len());
    let kind = current.map(|c| kinds[c]);
    match key {
        Key::Tab | Key::BackTab => match tab(kinds, current, key == Key::Tab) {
            // A list with no row selected has its first selected on entry,
            // so that Up and Down have somewhere to start.
            Some(to)
                if matches!(
                    kinds[to],
                    Kind::Row {
                        selected: false,
                        ..
                    }
                ) =>
            {
                Outcome::Choose(to)
            }
            Some(to) if Some(to) != current => Outcome::Focus(to),
            _ => Outcome::Nothing,
        },
        Key::Up | Key::Down | Key::Left | Key::Right => match (current, kind) {
            (None, _) | (_, Some(Kind::Field)) => Outcome::Pass,
            // A list takes Up and Down; Left and Right do nothing in it.
            (Some(_), Some(Kind::Row { .. })) if matches!(key, Key::Left | Key::Right) => {
                Outcome::Nothing
            }
            (Some(c), _) => match arrow(kinds, c, matches!(key, Key::Down | Key::Right)) {
                Some(to) => Outcome::Choose(to),
                None => Outcome::Nothing,
            },
        },
        Key::Space => match (current, kind) {
            (None, _) | (_, Some(Kind::Field)) => Outcome::Pass,
            (Some(_), Some(Kind::Row { .. })) => Outcome::Nothing,
            (Some(c), _) => Outcome::Press(c),
        },
        Key::Enter => match (current, kind) {
            (Some(c), Some(Kind::Button)) => Outcome::Press(c),
            _ => Outcome::Pass,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn radio(chosen: bool, group: usize) -> Kind {
        Kind::Radio {
            chosen,
            group: Some(group),
        }
    }

    fn row(selected: bool) -> Kind {
        Kind::Row { selected, list: 0 }
    }

    /// A dialog like Calculation Options with a field and a list added: two
    /// radio buttons, a checkbox, a set of three, a field, a list of three
    /// rows and two buttons.
    fn dialog() -> Vec<Kind> {
        vec![
            radio(true, 0),  // 0 Automatic
            radio(false, 0), // 1 Manual
            Kind::Check,     // 2
            radio(false, 1), // 3
            radio(true, 1),  // 4
            radio(false, 1), // 5
            Kind::Field,     // 6
            row(false),      // 7
            row(true),       // 8
            row(false),      // 9
            Kind::Button,    // 10 OK
            Kind::Button,    // 11 Cancel
        ]
    }

    fn walk(kinds: &[Kind], from: Option<usize>, forward: bool) -> Vec<usize> {
        let mut at = from;
        let mut seen = Vec::new();
        for _ in 0..kinds.len() {
            at = tab(kinds, at, forward);
            let Some(i) = at else { break };
            if seen.contains(&i) {
                break;
            }
            seen.push(i);
        }
        seen
    }

    #[test]
    fn tab_visits_every_control_once_and_a_set_at_its_chosen_one() {
        let kinds = dialog();
        assert_eq!(walk(&kinds, None, true), [0, 2, 4, 6, 8, 10, 11]);
        assert_eq!(walk(&kinds, None, false), [11, 10, 8, 6, 4, 2, 0]);
        // From the last it goes round to the first, and back.
        assert_eq!(tab(&kinds, Some(11), true), Some(0));
        assert_eq!(tab(&kinds, Some(0), false), Some(11));
    }

    #[test]
    fn tab_leaves_a_set_from_any_of_its_controls() {
        let kinds = dialog();
        // From an unchosen radio button (reached by a reader, say) Tab
        // goes on to the next control, not to its set's chosen one.
        assert_eq!(tab(&kinds, Some(3), true), Some(6));
        assert_eq!(tab(&kinds, Some(5), false), Some(2));
        assert_eq!(tab(&kinds, Some(9), true), Some(10));
        assert_eq!(tab(&kinds, Some(7), false), Some(6));
    }

    #[test]
    fn a_set_with_nothing_chosen_is_entered_at_its_first() {
        let kinds = [
            Kind::Button,
            radio(false, 0),
            radio(false, 0),
            row(false),
            row(false),
        ];
        assert_eq!(walk(&kinds, None, true), [0, 1, 3]);
        // Radio buttons are entered without one being chosen; a list has
        // its first row selected.
        assert_eq!(press(&kinds, Some(0), Key::Tab), Outcome::Focus(1));
        assert_eq!(press(&kinds, Some(1), Key::Tab), Outcome::Choose(3));
    }

    #[test]
    fn radio_buttons_without_a_set_are_each_a_stop() {
        let lone = Kind::Radio {
            chosen: false,
            group: None,
        };
        let kinds = [lone, lone, Kind::Button];
        assert_eq!(walk(&kinds, None, true), [0, 1, 2]);
        assert_eq!(press(&kinds, Some(0), Key::Down), Outcome::Nothing);
        assert_eq!(press(&kinds, Some(1), Key::Space), Outcome::Press(1));
    }

    #[test]
    fn a_dialog_of_one_set_keeps_the_focus_in_it() {
        let kinds = [radio(false, 0), radio(true, 0)];
        assert_eq!(tab(&kinds, None, true), Some(1));
        assert_eq!(press(&kinds, Some(1), Key::Tab), Outcome::Nothing);
        assert_eq!(press(&[], None, Key::Tab), Outcome::Pass);
    }

    #[test]
    fn arrows_move_the_choice_round_a_set_of_radio_buttons() {
        let kinds = dialog();
        assert_eq!(press(&kinds, Some(4), Key::Down), Outcome::Choose(5));
        assert_eq!(press(&kinds, Some(5), Key::Right), Outcome::Choose(3));
        assert_eq!(press(&kinds, Some(3), Key::Up), Outcome::Choose(5));
        assert_eq!(press(&kinds, Some(0), Key::Left), Outcome::Choose(1));
        // They do not leave the set, and do nothing on a button or a box.
        assert_eq!(press(&kinds, Some(2), Key::Down), Outcome::Nothing);
        assert_eq!(press(&kinds, Some(10), Key::Right), Outcome::Nothing);
    }

    #[test]
    fn up_and_down_move_a_lists_selection_and_stop_at_its_ends() {
        let kinds = dialog();
        assert_eq!(press(&kinds, Some(8), Key::Down), Outcome::Choose(9));
        assert_eq!(press(&kinds, Some(9), Key::Down), Outcome::Nothing);
        assert_eq!(press(&kinds, Some(8), Key::Up), Outcome::Choose(7));
        assert_eq!(press(&kinds, Some(7), Key::Up), Outcome::Nothing);
        assert_eq!(press(&kinds, Some(8), Key::Right), Outcome::Nothing);
        assert_eq!(press(&kinds, Some(8), Key::Space), Outcome::Nothing);
    }

    #[test]
    fn space_presses_the_focused_control_and_enter_only_a_button() {
        let kinds = dialog();
        assert_eq!(press(&kinds, Some(2), Key::Space), Outcome::Press(2));
        assert_eq!(press(&kinds, Some(1), Key::Space), Outcome::Press(1));
        assert_eq!(press(&kinds, Some(11), Key::Space), Outcome::Press(11));
        assert_eq!(press(&kinds, Some(11), Key::Enter), Outcome::Press(11));
        // Enter anywhere else is the default button's, which the dialog
        // knows.
        for at in [0, 2, 6, 8] {
            assert_eq!(press(&kinds, Some(at), Key::Enter), Outcome::Pass);
        }
        assert_eq!(press(&kinds, None, Key::Enter), Outcome::Pass);
    }

    #[test]
    fn a_text_field_keeps_its_typing_keys() {
        let kinds = dialog();
        for key in [Key::Space, Key::Left, Key::Right, Key::Up, Key::Down] {
            assert_eq!(press(&kinds, Some(6), key), Outcome::Pass);
            assert_eq!(press(&kinds, None, key), Outcome::Pass);
        }
        assert_eq!(press(&kinds, Some(6), Key::Tab), Outcome::Focus(8));
        assert_eq!(press(&kinds, Some(6), Key::BackTab), Outcome::Focus(4));
    }

    #[test]
    fn a_focus_past_the_controls_counts_as_none() {
        let kinds = [Kind::Button, Kind::Button];
        assert_eq!(press(&kinds, Some(7), Key::Tab), Outcome::Focus(0));
        assert_eq!(press(&kinds, Some(7), Key::Space), Outcome::Pass);
    }
}
