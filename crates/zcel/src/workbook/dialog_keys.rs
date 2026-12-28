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
    /// The dialog's default button, of which it has one at most: Space
    /// presses it, and so does Enter wherever the focus is but on another
    /// button. It is the one the dialog draws in the brand colour, made
    /// so by [`super::dialog::default_button`], so what is drawn and what
    /// Enter does cannot differ.
    Default,
    /// A checkbox: Space ticks or clears it.
    Check,
    /// A radio button of the set `group`, or with `None` one by itself.
    /// Tab goes to a set once, to its chosen button; the arrows move the
    /// choice within it.
    Radio { chosen: bool, group: Option<usize> },
    /// A text field: typing, Space and the arrows are its own.
    Field,
    /// A text box of several lines: as a field, and Enter breaks the
    /// line.
    Lines,
    /// A row of the list `list`. Tab goes to a list once, to its selected
    /// row; Up and Down move the selection.
    Row { selected: bool, list: usize },
    /// A combo box, closed: the arrows step its value and Space opens its
    /// list.
    Combo,
    /// A button that drops a menu: the arrows, Space and Enter open it.
    Menu,
    /// A slider: the arrows step its value.
    Slider,
    /// A text field with a pair of arrows: Up and Down step its value,
    /// and everything else is the text's.
    Spin,
    /// A cell of the grid `grid`, which is `columns` wide: a colour
    /// swatch, a style of a gallery. Tab goes to a grid once, to its
    /// chosen cell; the arrows move the focus over it without choosing,
    /// and Space chooses.
    Cell {
        chosen: bool,
        grid: usize,
        columns: usize,
    },
    /// A colour of the honeycomb of the Colors dialog, of which a dialog
    /// has one at most: `rows` says how many colours each row has, all
    /// centred. Tab goes to it once; the arrows choose as they move, up
    /// and down to the nearest colour of the next row.
    Comb {
        chosen: bool,
        rows: &'static [usize],
    },
    /// A chart of more cells than are made, one of them lit: the Symbol
    /// dialog's characters. It is one control, whose arrows are the
    /// dialog's own to follow; Space presses it.
    Chart,
}

impl Kind {
    /// Whether the control takes typing: a text field or a spin box.
    pub(super) fn is_field(self) -> bool {
        matches!(self, Self::Field | Self::Lines | Self::Spin)
    }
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
    /// This control's value steps, forward (the next item of a combo box,
    /// more of a spin box or a slider) or back.
    Adjust(usize, bool),
    /// The key is the dialog's own: a key in a text field edits the
    /// text, and Enter where nothing is the default is the surface's.
    Pass,
    /// The key does nothing here.
    Nothing,
}

/// What a set of controls that share one tab stop is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Set {
    Radios,
    List,
    Grid,
    Comb,
}

/// The set a control belongs to, when it shares one tab stop with others.
fn set_of(kind: Kind) -> Option<(Set, usize)> {
    match kind {
        Kind::Radio {
            group: Some(group), ..
        } => Some((Set::Radios, group)),
        Kind::Row { list, .. } => Some((Set::List, list)),
        Kind::Cell { grid, .. } => Some((Set::Grid, grid)),
        Kind::Comb { .. } => Some((Set::Comb, 0)),
        _ => None,
    }
}

/// Whether a control is the chosen one of its set.
fn is_chosen(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Radio { chosen: true, .. }
            | Kind::Row { selected: true, .. }
            | Kind::Cell { chosen: true, .. }
            | Kind::Comb { chosen: true, .. }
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
    let (set, _) = set_of(kinds[current])?;
    let members = members(kinds, current);
    let at = members.iter().position(|i| *i == current)?;
    let count = members.len();
    let to = match (forward, set == Set::Radios) {
        (true, false) => (at + 1).min(count - 1),
        (false, false) => at.saturating_sub(1),
        (true, true) => (at + 1) % count,
        (false, true) => (at + count - 1) % count,
    };
    (to != at).then(|| members[to])
}

/// Where an arrow goes from the cell `current` of a grid: one cell along
/// its row, or one row up or down in its column. It stops at the edges.
fn grid_arrow(kinds: &[Kind], current: usize, key: Key) -> Option<usize> {
    let Kind::Cell { columns, .. } = kinds[current] else {
        return None;
    };
    let columns = columns.max(1);
    let members = members(kinds, current);
    let at = members.iter().position(|i| *i == current)?;
    let to = match key {
        Key::Left if at % columns > 0 => at - 1,
        Key::Right if at % columns + 1 < columns && at + 1 < members.len() => at + 1,
        Key::Up if at >= columns => at - columns,
        Key::Down if at + columns < members.len() => at + columns,
        _ => return None,
    };
    Some(members[to])
}

/// Where an arrow goes from the colour `current` of the honeycomb: along
/// its row, or to the nearest colour of the row above or below.
fn comb_arrow(kinds: &[Kind], current: usize, key: Key) -> Option<usize> {
    let Kind::Comb { rows, .. } = kinds[current] else {
        return None;
    };
    let members = members(kinds, current);
    let at = members.iter().position(|i| *i == current)?;
    let (mut row, mut first) = (0, 0);
    while at >= first + rows[row] {
        first += rows[row];
        row += 1;
    }
    let col = at - first;
    let (to_row, to_first) = match key {
        Key::Left if col > 0 => return members.get(at - 1).copied(),
        Key::Right if col + 1 < rows[row] => return members.get(at + 1).copied(),
        Key::Up if row > 0 => (row - 1, first - rows[row - 1]),
        Key::Down if row + 1 < rows.len() => (row + 1, first + rows[row]),
        _ => return None,
    };
    // Places in half cells from the middle of the honeycomb.
    let x = 2 * col as isize - rows[row] as isize;
    let near = (x + rows[to_row] as isize + 1).div_euclid(2);
    let near = near.clamp(0, rows[to_row] as isize - 1) as usize;
    members.get(to_first + near).copied()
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
            (None, _) | (_, Some(Kind::Field | Kind::Lines | Kind::Chart)) => Outcome::Pass,
            // A spin box steps with Up and Down; Left and Right move its
            // caret.
            (Some(c), Some(Kind::Spin)) => match key {
                Key::Up => Outcome::Adjust(c, true),
                Key::Down => Outcome::Adjust(c, false),
                _ => Outcome::Pass,
            },
            // A combo box goes down its list; a slider grows to the right
            // and upwards.
            (Some(c), Some(Kind::Combo | Kind::Menu)) => {
                Outcome::Adjust(c, matches!(key, Key::Down | Key::Right))
            }
            (Some(c), Some(Kind::Slider)) => {
                Outcome::Adjust(c, matches!(key, Key::Up | Key::Right))
            }
            (Some(c), Some(Kind::Cell { .. })) => match grid_arrow(kinds, c, key) {
                Some(to) => Outcome::Focus(to),
                None => Outcome::Nothing,
            },
            (Some(c), Some(Kind::Comb { .. })) => match comb_arrow(kinds, c, key) {
                Some(to) => Outcome::Choose(to),
                None => Outcome::Nothing,
            },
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
            (None, _) | (_, Some(Kind::Field | Kind::Lines | Kind::Spin)) => Outcome::Pass,
            (Some(_), Some(Kind::Row { .. } | Kind::Slider)) => Outcome::Nothing,
            (Some(c), _) => Outcome::Press(c),
        },
        // Enter presses the button with the focus, else the default
        // button; a surface without one (the backstage, a task pane) has
        // it for its own.
        Key::Enter => match (current, kind) {
            (Some(c), Some(Kind::Button | Kind::Default | Kind::Menu)) => Outcome::Press(c),
            (Some(_), Some(Kind::Lines)) => Outcome::Pass,
            _ => match kinds.iter().position(|k| *k == Kind::Default) {
                Some(default) => Outcome::Press(default),
                None => Outcome::Pass,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chart_has_its_arrows_to_itself() {
        let kinds = [Kind::Combo, Kind::Chart, Kind::Default];
        assert_eq!(press(&kinds, Some(0), Key::Tab), Outcome::Focus(1));
        assert_eq!(press(&kinds, Some(1), Key::Down), Outcome::Pass);
        assert_eq!(press(&kinds, Some(1), Key::Space), Outcome::Press(1));
        assert_eq!(press(&kinds, Some(1), Key::Enter), Outcome::Press(2));
        assert!(!Kind::Chart.is_field());
    }

    #[test]
    fn the_arrows_go_to_the_nearest_colour_of_a_honeycomb() {
        const ROWS: [usize; 3] = [2, 3, 2];
        let mut kinds = vec![
            Kind::Comb {
                chosen: false,
                rows: &ROWS,
            };
            7
        ];
        kinds.push(Kind::Default);
        let go = |from, key| comb_arrow(&kinds, from, key);
        assert_eq!(go(0, Key::Right), Some(1));
        assert_eq!(go(1, Key::Right), None);
        assert_eq!(go(0, Key::Up), None);
        // Between two colours of the next row the right one is taken.
        assert_eq!(go(0, Key::Down), Some(3));
        assert_eq!(go(1, Key::Down), Some(4));
        assert_eq!(go(2, Key::Down), Some(5));
        assert_eq!(go(4, Key::Down), Some(6));
        assert_eq!(go(5, Key::Down), None);
        assert_eq!(press(&kinds, Some(0), Key::Right), Outcome::Choose(1));
        assert_eq!(press(&kinds, Some(3), Key::Tab), Outcome::Focus(7));
    }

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
            Kind::Default,   // 10 OK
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
    fn space_presses_the_focused_control_and_enter_a_button_or_the_default() {
        let kinds = dialog();
        assert_eq!(press(&kinds, Some(2), Key::Space), Outcome::Press(2));
        assert_eq!(press(&kinds, Some(1), Key::Space), Outcome::Press(1));
        assert_eq!(press(&kinds, Some(10), Key::Space), Outcome::Press(10));
        assert_eq!(press(&kinds, Some(11), Key::Space), Outcome::Press(11));
        assert_eq!(press(&kinds, Some(11), Key::Enter), Outcome::Press(11));
        // Enter anywhere else, a text field included, is the default
        // button's.
        for at in [Some(0), Some(2), Some(6), Some(8), Some(10), None] {
            assert_eq!(press(&kinds, at, Key::Enter), Outcome::Press(10));
        }
        // Where there is no default button, as in the backstage or a
        // task pane, Enter is the surface's own.
        let plain = [Kind::Field, Kind::Button];
        // In a box of several lines it breaks the line.
        let lines = [Kind::Lines, Kind::Default];
        assert_eq!(press(&lines, Some(0), Key::Enter), Outcome::Pass);
        assert_eq!(press(&lines, Some(0), Key::Down), Outcome::Pass);
        assert_eq!(press(&plain, Some(0), Key::Enter), Outcome::Pass);
        assert_eq!(press(&plain, Some(1), Key::Enter), Outcome::Press(1));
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
    fn a_combo_box_a_slider_and_a_spin_box_step_with_the_arrows() {
        let kinds = [Kind::Combo, Kind::Slider, Kind::Spin, Kind::Default];
        assert_eq!(walk(&kinds, None, true), [0, 1, 2, 3]);
        // A combo box goes down its list with Down or Right.
        assert_eq!(press(&kinds, Some(0), Key::Down), Outcome::Adjust(0, true));
        assert_eq!(press(&kinds, Some(0), Key::Right), Outcome::Adjust(0, true));
        assert_eq!(press(&kinds, Some(0), Key::Up), Outcome::Adjust(0, false));
        assert_eq!(press(&kinds, Some(0), Key::Left), Outcome::Adjust(0, false));
        // Space opens its list; Enter is the default button's.
        assert_eq!(press(&kinds, Some(0), Key::Space), Outcome::Press(0));
        assert_eq!(press(&kinds, Some(0), Key::Enter), Outcome::Press(3));
        // A slider grows with Up or Right and takes no Space.
        assert_eq!(press(&kinds, Some(1), Key::Up), Outcome::Adjust(1, true));
        assert_eq!(press(&kinds, Some(1), Key::Right), Outcome::Adjust(1, true));
        assert_eq!(press(&kinds, Some(1), Key::Down), Outcome::Adjust(1, false));
        assert_eq!(press(&kinds, Some(1), Key::Space), Outcome::Nothing);
        // A spin box steps with Up and Down and is a text field otherwise.
        assert_eq!(press(&kinds, Some(2), Key::Up), Outcome::Adjust(2, true));
        assert_eq!(press(&kinds, Some(2), Key::Down), Outcome::Adjust(2, false));
        for key in [Key::Left, Key::Right, Key::Space] {
            assert_eq!(press(&kinds, Some(2), key), Outcome::Pass);
        }
        assert_eq!(press(&kinds, Some(2), Key::Enter), Outcome::Press(3));
        assert!(Kind::Spin.is_field() && Kind::Field.is_field());
        assert!(!Kind::Combo.is_field());
    }

    #[test]
    fn the_arrows_move_over_a_grid_of_cells_without_choosing() {
        let cell = |chosen| Kind::Cell {
            chosen,
            grid: 0,
            columns: 3,
        };
        // A button, then seven cells three to a row, the fifth chosen:
        //   1 2 3
        //   4 5 6
        //   7
        let mut kinds = vec![Kind::Button];
        kinds.extend((0..7).map(|i| cell(i == 4)));
        kinds.push(Kind::Check);
        // Tab goes to the grid once, at its chosen cell.
        assert_eq!(walk(&kinds, None, true), [0, 5, 8]);
        assert_eq!(press(&kinds, Some(5), Key::Left), Outcome::Focus(4));
        assert_eq!(press(&kinds, Some(5), Key::Right), Outcome::Focus(6));
        assert_eq!(press(&kinds, Some(5), Key::Up), Outcome::Focus(2));
        // Nothing is under the fifth cell, and the rows do not wrap.
        assert_eq!(press(&kinds, Some(5), Key::Down), Outcome::Nothing);
        assert_eq!(press(&kinds, Some(4), Key::Down), Outcome::Focus(7));
        assert_eq!(press(&kinds, Some(6), Key::Right), Outcome::Nothing);
        assert_eq!(press(&kinds, Some(4), Key::Left), Outcome::Nothing);
        assert_eq!(press(&kinds, Some(1), Key::Up), Outcome::Nothing);
        assert_eq!(press(&kinds, Some(7), Key::Right), Outcome::Nothing);
        // Space chooses the cell with the focus; Enter is the default
        // button's, and where there is none the surface's own.
        assert_eq!(press(&kinds, Some(2), Key::Space), Outcome::Press(2));
        assert_eq!(press(&kinds, Some(2), Key::Enter), Outcome::Pass);
        // Tab leaves the grid from any of its cells.
        assert_eq!(press(&kinds, Some(2), Key::Tab), Outcome::Focus(8));
        assert_eq!(press(&kinds, Some(7), Key::BackTab), Outcome::Focus(0));
    }

    #[test]
    fn a_focus_past_the_controls_counts_as_none() {
        let kinds = [Kind::Button, Kind::Button];
        assert_eq!(press(&kinds, Some(7), Key::Tab), Outcome::Focus(0));
        assert_eq!(press(&kinds, Some(7), Key::Space), Outcome::Pass);
    }
}
