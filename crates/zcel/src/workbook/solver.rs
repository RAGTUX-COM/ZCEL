//! Data > Analyze > Solver: Solver Parameters and the pages its buttons
//! open in its place (a constraint, the options, a model saved in cells),
//! the page shown while it solves, and Solver Results. Solving is on a
//! thread of its own, over a copy of the book (`zcel_core`'s
//! `book/solver.rs`); the grid keeps the model and the solution
//! (`state/solver.rs`). Boxes that take cells take them pointed at.
//!
//! The dialogs are laid out and worded as Excel's Solver add-in's are,
//! from its documentation: the add-in's own could not be opened to be
//! read control by control.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    Context, Div, ScrollHandle, SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{
    CellRange, CellValue, SheetId, SolverAnswer, SolverConstraint, SolverEngine, SolverGoal,
    SolverModel, SolverProgress, SolverRelation, SolverReport, TextBuffer,
};

use super::data_tools::{DataDialog, tick_list};
use super::dialog_field::{column, error_line, framed, labelled, row};
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, controls, dialog, widgets};
use crate::state::{comment_author, solver_reference};

actions!(zcel, [OpenSolver]);

const WIDTH: f32 = 480.;
const LIST_W: f32 = 340.;
const LIST_H: f32 = 132.;
const CONSTRAINT_W: f32 = 420.;
const OPTIONS_W: f32 = 400.;
const OPTION_W: f32 = 100.;
const SMALL_W: f32 = 320.;
const RESULTS_W: f32 = 460.;
/// How often the page of a run shows how far it is.
const SHOWN_EVERY: Duration = Duration::from_millis(250);

const BAD_OBJECTIVE: &str = "Objective Cell must be a single cell on the active sheet.";
const BAD_VARIABLES: &str = "Variable Cells must be a reference to cells on the active sheet.";
const BAD_LEFT: &str = "Cell Reference must be a reference to cells on the active sheet.";
const BAD_VALUE: &str = "The value to reach must be a number.";

/// The boxes of Solver Parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Objective,
    Value,
    Variables,
}

struct Parameters {
    objective: TextBuffer,
    value: TextBuffer,
    variables: TextBuffer,
    field: Field,
    /// The constraint chosen in the list.
    picked: Option<usize>,
}

impl Parameters {
    fn new(model: &SolverModel) -> Self {
        let objective = model.objective.map(CellRange::single);
        let value = match model.goal {
            SolverGoal::Value(v) => v,
            _ => 0.,
        };
        let mut made = Self {
            objective: TextBuffer::new(solver_reference(objective.as_slice())),
            value: TextBuffer::new(CellValue::Number(value).to_string()),
            variables: TextBuffer::new(solver_reference(&model.variables)),
            field: Field::Objective,
            picked: (!model.constraints.is_empty()).then_some(0),
        };
        made.enter(Field::Objective);
        made
    }

    fn text_of(&self, field: Field) -> &TextBuffer {
        match field {
            Field::Objective => &self.objective,
            Field::Value => &self.value,
            Field::Variables => &self.variables,
        }
    }

    fn buffer(&mut self) -> &mut TextBuffer {
        match self.field {
            Field::Objective => &mut self.objective,
            Field::Value => &mut self.value,
            Field::Variables => &mut self.variables,
        }
    }

    fn enter(&mut self, field: Field) {
        self.field = field;
        self.buffer().select_all();
    }
}

/// Add Constraint, or Change Constraint with a place in the list.
struct Constraint {
    at: Option<usize>,
    left: TextBuffer,
    relation: SolverRelation,
    right: TextBuffer,
    in_right: bool,
}

impl Constraint {
    fn new(at: Option<usize>, from: Option<&SolverConstraint>) -> Self {
        let mut left = from.map_or_else(TextBuffer::default, |c| {
            TextBuffer::new(solver_reference(&[c.left]))
        });
        left.select_all();
        Self {
            at,
            left,
            relation: from.map_or(SolverRelation::AtMost, |c| c.relation),
            right: from.map_or_else(TextBuffer::default, |c| TextBuffer::new(c.right.clone())),
            in_right: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Grg,
    Evolutionary,
}

/// The numbers of the Options dialog, by their places in its texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Number {
    Precision,
    Tolerance,
    MaxTime,
    Iterations,
    Subproblems,
    Feasible,
    Convergence,
    Population,
    Seed,
    Mutation,
    Improve,
}

impl Number {
    const ALL: [Self; 11] = [
        Self::Precision,
        Self::Tolerance,
        Self::MaxTime,
        Self::Iterations,
        Self::Subproblems,
        Self::Feasible,
        Self::Convergence,
        Self::Population,
        Self::Seed,
        Self::Mutation,
        Self::Improve,
    ];

    /// Its label, and the tab it is first on.
    fn label(self) -> (&'static str, Tab) {
        match self {
            Self::Precision => ("Constraint &Precision:", Tab::All),
            Self::Tolerance => ("Integer &Optimality (%):", Tab::All),
            Self::MaxTime => ("Max &Time (Seconds):", Tab::All),
            Self::Iterations => ("&Iterations:", Tab::All),
            Self::Subproblems => ("Max &Subproblems:", Tab::All),
            Self::Feasible => ("Max &Feasible Solutions:", Tab::All),
            Self::Convergence => ("&Convergence:", Tab::Grg),
            Self::Population => ("&Population Size:", Tab::Grg),
            Self::Seed => ("&Random Seed:", Tab::Grg),
            Self::Mutation => ("&Mutation Rate:", Tab::Evolutionary),
            Self::Improve => ("Maximum &Time without improvement:", Tab::Evolutionary),
        }
    }

    /// Its label without the access key's mark and the colon.
    fn name(self) -> SharedString {
        dialog::field_name(&controls::access_label(self.label().0).0)
    }

    fn read(self, model: &SolverModel) -> String {
        let o = &model.options;
        let number = |v: f64| CellValue::Number(v).to_string();
        let limit = |v: Option<u32>| v.map_or_else(String::new, |v| v.to_string());
        match self {
            Self::Precision => number(o.precision),
            Self::Tolerance => number(o.integer_tolerance * 100.),
            Self::MaxTime => limit(o.max_time),
            Self::Iterations => limit(o.iterations),
            Self::Subproblems => limit(o.max_subproblems),
            Self::Feasible => limit(o.max_feasible),
            Self::Convergence => number(o.convergence),
            Self::Population => o.population.to_string(),
            Self::Seed => o.seed.to_string(),
            Self::Mutation => number(o.mutation),
            Self::Improve => o.time_without_improvement.to_string(),
        }
    }

    /// Puts what was typed in `model`, or says what it has to be.
    fn write(self, text: &str, model: &mut SolverModel) -> Result<(), String> {
        let text = text.trim();
        let name = self.name();
        let whole = |least: u32| match text.parse::<u32>() {
            Ok(v) if v >= least && v < i32::MAX as u32 => Ok(v),
            _ => Err(format!("{name} must be a whole number of {least} or more.")),
        };
        let limit = || match text {
            "" => Ok(None),
            _ => whole(1).map(Some),
        };
        let part = |most: f64, open: bool| match text.trim_end_matches('%').trim().parse::<f64>() {
            Ok(v) if v <= most && (v > 0. || (!open && v == 0.)) => Ok(v),
            _ => Err(format!(
                "{name} must be a number from 0 to {}.",
                zcel_core::format_general(most)
            )),
        };
        let o = &mut model.options;
        match self {
            Self::Precision => o.precision = part(1., true)?,
            Self::Tolerance => o.integer_tolerance = part(100., false)? / 100.,
            Self::MaxTime => o.max_time = limit()?,
            Self::Iterations => o.iterations = limit()?,
            Self::Subproblems => o.max_subproblems = limit()?,
            Self::Feasible => o.max_feasible = limit()?,
            Self::Convergence => o.convergence = part(1., true)?,
            // Fewer than ten are ten to the engines.
            Self::Population => o.population = whole(0)?,
            Self::Seed => o.seed = whole(0)?,
            Self::Mutation => o.mutation = part(1., false)?,
            Self::Improve => o.time_without_improvement = whole(1)?,
        }
        Ok(())
    }
}

struct Options {
    tab: Tab,
    /// The model with the boxes ticked here; its numbers are in `texts`
    /// until OK.
    model: SolverModel,
    texts: Vec<TextBuffer>,
    field: Number,
}

impl Options {
    fn new(model: &SolverModel) -> Self {
        let texts = Number::ALL.map(|n| TextBuffer::new(n.read(model)));
        let mut made = Self {
            tab: Tab::All,
            model: model.clone(),
            texts: texts.into(),
            field: Number::Precision,
        };
        made.enter(Number::Precision);
        made
    }

    fn enter(&mut self, field: Number) {
        self.field = field;
        self.texts[field as usize].select_all();
    }

    fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.enter(match tab {
            Tab::All => Number::Precision,
            Tab::Grg | Tab::Evolutionary => Number::Convergence,
        });
    }
}

/// A run on its thread.
struct Run {
    stop: Arc<AtomicBool>,
    progress: Arc<Mutex<SolverProgress>>,
}

impl Drop for Run {
    /// The dialog went, with its window perhaps: the thread ends too.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Solver Results.
struct Results {
    answer: SolverAnswer,
    keep: bool,
    back: bool,
    reports: Vec<(SolverReport, bool)>,
    scroll: ScrollHandle,
}

enum Page {
    Parameters(Parameters),
    Constraint(Constraint),
    Options(Box<Options>),
    /// Load/Save Model, with the cells named.
    Cells(TextBuffer),
    /// Whether all is to be reset.
    Reset,
    Solving(Run),
    Results(Box<Results>),
    /// Save Scenario, with its name, over Solver Results.
    Scenario(TextBuffer, Box<Results>),
}

pub(super) struct SolverForm {
    /// The sheet solved on.
    sheet: SheetId,
    model: SolverModel,
    page: Page,
    error: Option<String>,
}

impl SolverForm {
    pub(super) fn takes_cells(&self) -> bool {
        match &self.page {
            Page::Parameters(p) => p.field != Field::Value,
            Page::Constraint(c) => !c.in_right || c.relation.word().is_none(),
            Page::Cells(_) => true,
            _ => false,
        }
    }

    pub(super) fn buffer_mut(&mut self) -> Option<&mut TextBuffer> {
        match &mut self.page {
            Page::Parameters(p) => Some(p.buffer()),
            Page::Constraint(c) => Some(if c.in_right {
                &mut c.right
            } else {
                &mut c.left
            }),
            Page::Options(o) => o.texts.get_mut(o.field as usize),
            Page::Cells(text) | Page::Scenario(text, _) => Some(text),
            Page::Reset | Page::Solving(_) | Page::Results(_) => None,
        }
    }

    pub(super) fn buffer(&self) -> Option<&TextBuffer> {
        match &self.page {
            Page::Parameters(p) => Some(p.text_of(p.field)),
            Page::Constraint(c) if c.in_right => Some(&c.right),
            Page::Constraint(c) => Some(&c.left),
            Page::Options(o) => o.texts.get(o.field as usize),
            Page::Cells(text) | Page::Scenario(text, _) => Some(text),
            Page::Reset | Page::Solving(_) | Page::Results(_) => None,
        }
    }
}

/// Now as Excel writes it in a report.
fn now() -> String {
    let t = zcel_core::format::local_now();
    let (hour, half) = match t.hour {
        0 => (12, "AM"),
        h @ 1..=11 => (h, "AM"),
        12 => (12, "PM"),
        h => (h - 12, "PM"),
    };
    format!(
        "{}/{}/{} {hour}:{:02}:{:02} {half}",
        t.month, t.day, t.year, t.minute, t.second
    )
}

impl Workbook {
    pub(super) fn on_solver_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &OpenSolver, window, cx| {
            if !this.is_modal() && !this.state.commit() {
                cx.notify();
                return;
            }
            let form = this.solver_parameters();
            this.open_data_dialog(DataDialog::Solver(Box::new(form)), window, cx);
        }))
    }

    /// Solver Parameters with the sheet's model.
    fn solver_parameters(&self) -> SolverForm {
        let model = self.state.solver_model();
        SolverForm {
            sheet: self.state.sheet(),
            page: Page::Parameters(Parameters::new(&model)),
            model,
            error: None,
        }
    }

    fn solver_form(&mut self) -> Option<&mut SolverForm> {
        match self.data_ui.dialog.as_mut()? {
            DataDialog::Solver(d) => Some(d),
            _ => None,
        }
    }

    fn change_solver(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut SolverForm)) {
        if let Some(d) = self.solver_form() {
            d.error = None;
            change(d);
        }
        cx.notify();
    }

    fn change_parameters(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Parameters)) {
        self.change_solver(cx, |d| {
            if let Page::Parameters(p) = &mut d.page {
                change(p);
            }
        });
    }

    fn change_constraint(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Constraint)) {
        self.change_solver(cx, |d| {
            if let Page::Constraint(c) = &mut d.page {
                change(c);
            }
        });
    }

    fn change_options(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Options)) {
        self.change_solver(cx, |d| {
            if let Page::Options(o) = &mut d.page {
                change(o);
            }
        });
    }

    fn change_results(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Results)) {
        self.change_solver(cx, |d| {
            if let Page::Results(r) = &mut d.page {
                change(r);
            }
        });
    }

    fn refuse_solver(&mut self, error: impl Into<String>, cx: &mut Context<Self>) {
        self.change_solver(cx, |d| d.error = Some(error.into()));
    }

    /// Opens `page` in place of the one shown, its first box ready.
    fn solver_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.data_dialog_home(cx);
        self.change_solver(cx, |d| d.page = page);
        self.dialog_keys.enter_field();
        window.focus(&self.data_ui.focus, cx);
    }

    /// Back to Solver Parameters, with the constraint at `pick` chosen.
    fn back_to_parameters(
        &mut self,
        pick: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.solver_form() else { return };
        let mut page = Parameters::new(&d.model);
        if pick.is_some() {
            page.picked = pick.filter(|i| *i < d.model.constraints.len());
        }
        self.solver_page(Page::Parameters(page), window, cx);
    }

    /// Takes the boxes of Solver Parameters into the model; false when
    /// one cannot be read, which the dialog says when asked to.
    fn take_parameters(&mut self, say: bool, cx: &mut Context<Self>) -> bool {
        self.data_dialog_home(cx);
        let Some(SolverForm {
            page: Page::Parameters(p),
            ..
        }) = self.solver_form()
        else {
            return false;
        };
        let [objective, value, variables] =
            [&p.objective, &p.value, &p.variables].map(|b| b.text().to_owned());
        let objective = match self.state.solver_ranges(&objective).as_deref() {
            Ok([]) => Ok(None),
            Ok([r]) if r.is_single() => Ok(Some(r.start)),
            _ => Err((Field::Objective, BAD_OBJECTIVE)),
        };
        let variables = self
            .state
            .solver_ranges(&variables)
            .map_err(|_| (Field::Variables, BAD_VARIABLES));
        let system = self.state.book.date_system();
        let value = match CellValue::parse_input_in(value.trim(), system) {
            Some((CellValue::Number(v), _)) => Ok(v),
            _ => Err((Field::Value, BAD_VALUE)),
        };
        let mut refused = None;
        self.change_solver(cx, |d| {
            let model = &mut d.model;
            match objective {
                Ok(at) => model.objective = at,
                Err(e) => refused = Some(e),
            }
            match (&mut model.goal, value) {
                (SolverGoal::Value(to), Ok(v)) => *to = v,
                (SolverGoal::Value(_), Err(e)) => refused = refused.or(Some(e)),
                _ => {}
            }
            match variables {
                Ok(cells) => model.variables = cells,
                Err(e) => refused = refused.or(Some(e)),
            }
            if let (Some((field, error)), Page::Parameters(p), true) = (refused, &mut d.page, say) {
                p.enter(field);
                d.error = Some(error.to_owned());
            }
        });
        if say && refused.is_some() {
            self.dialog_keys.enter_field();
        }
        refused.is_none()
    }

    fn edit_constraint(&mut self, change: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.take_parameters(false, cx);
        let Some(d) = self.solver_form() else { return };
        let Page::Parameters(p) = &d.page else { return };
        let at = p.picked.filter(|_| change);
        if change && at.is_none() {
            return;
        }
        let page = Constraint::new(at, at.and_then(|i| d.model.constraints.get(i)));
        self.solver_page(Page::Constraint(page), window, cx);
    }

    fn delete_constraint(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.change_solver(cx, |d| {
            if let Page::Parameters(p) = &mut d.page
                && let Some(at) = p.picked
                && at < d.model.constraints.len()
            {
                d.model.constraints.remove(at);
                let last = d.model.constraints.len().checked_sub(1);
                p.picked = last.map(|last| at.min(last));
            }
        });
    }

    /// OK, or with `more` Add, in Add Constraint: the constraint joins the
    /// list.
    fn confirm_constraint(&mut self, more: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.data_dialog_home(cx);
        let Some(SolverForm {
            page: Page::Constraint(c),
            model,
            ..
        }) = self.solver_form()
        else {
            return;
        };
        let (at, relation) = (c.at, c.relation);
        let (left, right) = (c.left.text().to_owned(), c.right.text().trim().to_owned());
        let variables = model.variables.clone();
        let read = match self.state.solver_ranges(&left).as_deref() {
            Ok([left]) => {
                let constraint = SolverConstraint {
                    left: *left,
                    relation,
                    right: match relation.word() {
                        Some(_) => String::new(),
                        None => right.strip_prefix('=').unwrap_or(&right).to_owned(),
                    },
                };
                self.state
                    .check_solver_constraint(&constraint, &variables)
                    .map(|()| constraint)
                    .map_err(|e| (relation.word().is_none(), e))
            }
            _ => Err((false, BAD_LEFT.to_owned())),
        };
        let constraint = match read {
            Ok(constraint) => constraint,
            Err((in_right, error)) => {
                self.change_constraint(cx, |c| {
                    c.in_right = in_right;
                    if in_right {
                        c.right.select_all();
                    } else {
                        c.left.select_all();
                    }
                });
                self.refuse_solver(error, cx);
                self.dialog_keys.enter_field();
                return;
            }
        };
        let mut place = 0;
        self.change_solver(cx, |d| {
            let list = &mut d.model.constraints;
            place = at.unwrap_or(list.len());
            match list.get_mut(place) {
                Some(held) => *held = constraint,
                None => list.push(constraint),
            }
        });
        if more {
            self.solver_page(Page::Constraint(Constraint::new(None, None)), window, cx);
        } else {
            self.back_to_parameters(Some(place), window, cx);
        }
    }

    fn reset_solver(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_solver(cx, |d| d.model = SolverModel::default());
        self.back_to_parameters(None, window, cx);
    }

    fn open_solver_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_parameters(false, cx);
        if let Some(d) = self.solver_form() {
            let page = Page::Options(Box::new(Options::new(&d.model)));
            self.solver_page(page, window, cx);
        }
    }

    fn confirm_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut refused = false;
        self.change_solver(cx, |d| {
            let Page::Options(o) = &mut d.page else {
                return;
            };
            for n in Number::ALL {
                let text = o.texts[n as usize].text().to_owned();
                if let Err(e) = n.write(&text, &mut o.model) {
                    // A number on two tabs is shown on the one open.
                    let (_, tab) = n.label();
                    if tab == Tab::All || o.tab == Tab::All || n == Number::Mutation {
                        o.tab = tab;
                    }
                    if n == Number::Improve {
                        o.tab = tab;
                    }
                    o.enter(n);
                    d.error = Some(e);
                    refused = true;
                    return;
                }
            }
            d.model = o.model.clone();
        });
        if refused {
            self.dialog_keys.enter_field();
        } else {
            self.back_to_parameters(None, window, cx);
        }
    }

    fn open_solver_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_parameters(false, cx);
        self.solver_page(Page::Cells(TextBuffer::default()), window, cx);
    }

    /// Load or Save in Load/Save Model.
    fn use_solver_cells(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.data_dialog_home(cx);
        let Some(SolverForm {
            page: Page::Cells(text),
            model,
            ..
        }) = self.solver_form()
        else {
            return;
        };
        let (text, model) = (text.text().to_owned(), model.clone());
        let done = if save {
            match self.state.solver_refusal() {
                Some(refusal) => Err(refusal.to_owned()),
                None => {
                    let mut saved = Ok(());
                    self.apply(cx, |s| saved = s.save_solver_model(&model, &text));
                    saved
                }
            }
        } else {
            self.state.load_solver_model(&text).map(|model| {
                self.change_solver(cx, |d| d.model = model);
            })
        };
        match done {
            Ok(()) => self.back_to_parameters(None, window, cx),
            Err(e) => self.refuse_solver(e, cx),
        }
    }

    /// Solve: works on a copy of the book, on another thread.
    fn run_solver(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.take_parameters(true, cx) {
            return;
        }
        if let Some(refusal) = self.state.solver_refusal() {
            self.refuse_solver(refusal, cx);
            return;
        }
        let Some(d) = self.solver_form() else { return };
        let (sheet, model) = (d.sheet, d.model.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(SolverProgress::default()));
        let run = Run {
            stop: stop.clone(),
            progress: progress.clone(),
        };
        let mine = stop.clone();
        let book = self.state.book.clone();
        let solved = cx.background_executor().spawn(async move {
            let run = book.solver_run(sheet, &model)?;
            drop(book);
            Ok::<_, zcel_core::SolverModelError>(run.solve(&mut |now| {
                *progress.lock().unwrap_or_else(PoisonError::into_inner) = now;
                !stop.load(Ordering::Relaxed)
            }))
        });
        self.solver_page(Page::Solving(run), window, cx);
        let timer = cx.background_executor().clone();
        let shown = mine.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                timer.timer(SHOWN_EVERY).await;
                let going = this.update(cx, |this, cx| {
                    let going = this.solver_running(&shown);
                    if going {
                        cx.notify();
                    }
                    going
                });
                if !going.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let solved = solved.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // The dialog was closed meanwhile, or solves again.
                if !this.solver_running(&mine) {
                    return;
                }
                match solved {
                    Ok(answer) => this.show_solver_results(answer, window, cx),
                    Err(e) => {
                        this.back_to_parameters(None, window, cx);
                        this.refuse_solver(e.to_string(), cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Whether the run that `stop` ends is the one shown.
    fn solver_running(&self, stop: &Arc<AtomicBool>) -> bool {
        matches!(
            &self.data_ui.dialog,
            Some(DataDialog::Solver(d))
                if matches!(&d.page, Page::Solving(run) if Arc::ptr_eq(&run.stop, stop))
        )
    }

    fn stop_solver(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(SolverForm {
            page: Page::Solving(run),
            ..
        }) = self.solver_form()
        {
            run.stop.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    fn show_solver_results(
        &mut self,
        answer: SolverAnswer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reports = answer.reports().into_iter().map(|r| (r, false)).collect();
        let results = Results {
            answer,
            keep: true,
            back: false,
            reports,
            scroll: ScrollHandle::new(),
        };
        self.solver_page(Page::Results(Box::new(results)), window, cx);
    }

    /// OK in Solver Results.
    fn confirm_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.data_dialog_home(cx);
        let Some(SolverForm {
            page: Page::Results(r),
            ..
        }) = self.solver_form()
        else {
            return;
        };
        let (answer, keep, back) = (r.answer.clone(), r.keep, r.back);
        let ticked = r.reports.iter().filter(|(_, ticked)| *ticked);
        let reports: Vec<SolverReport> = ticked.map(|(report, _)| *report).collect();
        let file = self.display_name();
        let mut done = Ok(());
        self.apply(cx, |s| {
            done = s.finish_solver(&answer, keep, &reports, &file, &now());
        });
        match done {
            Err(e) => self.refuse_solver(e, cx),
            Ok(()) if back => {
                self.change_solver(cx, |d| d.model = answer.model);
                self.back_to_parameters(None, window, cx);
            }
            Ok(()) => self.close_data_dialog(window, cx),
        }
    }

    fn open_solver_scenario(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.solver_form() else { return };
        // The results wait in the page that takes the name.
        d.page = match std::mem::replace(&mut d.page, Page::Reset) {
            Page::Results(r) => Page::Scenario(TextBuffer::default(), r),
            other => other,
        };
        d.error = None;
        self.dialog_keys.enter_field();
        window.focus(&self.data_ui.focus, cx);
        cx.notify();
    }

    fn back_to_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.solver_form() else { return };
        d.page = match std::mem::replace(&mut d.page, Page::Reset) {
            Page::Scenario(_, r) => Page::Results(r),
            other => other,
        };
        d.error = None;
        self.dialog_keys.enter_field();
        window.focus(&self.data_ui.focus, cx);
        cx.notify();
    }

    fn confirm_solver_scenario(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.data_dialog_home(cx);
        let Some(SolverForm {
            page: Page::Scenario(name, r),
            ..
        }) = self.solver_form()
        else {
            return;
        };
        let (name, answer) = (name.text().to_owned(), r.answer.clone());
        let mut done = Ok(());
        self.apply(cx, |s| {
            done = s.save_solver_scenario(&answer, &name, comment_author());
        });
        match done {
            Ok(()) => self.back_to_results(window, cx),
            Err(e) => self.refuse_solver(e, cx),
        }
    }

    /// Close in Solver Parameters: the model is kept, as Excel keeps it.
    fn close_solver(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_parameters(false, cx);
        if let Some(model) = self.solver_form().map(|d| d.model.clone()) {
            self.apply(cx, |s| s.keep_solver_model(&model));
        }
        self.close_data_dialog(window, cx);
    }

    /// Escape: what the page's Cancel or Close does.
    fn cancel_solver(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.solver_form() else { return };
        match &d.page {
            Page::Parameters(_) => self.close_solver(window, cx),
            Page::Constraint(c) => {
                let at = c.at;
                self.back_to_parameters(at, window, cx);
            }
            Page::Options(_) | Page::Cells(_) | Page::Reset => {
                self.back_to_parameters(None, window, cx);
            }
            Page::Solving(_) => self.stop_solver(window, cx),
            Page::Results(_) => {
                // The cells were not touched; the model is kept.
                let model = d.model.clone();
                self.data_dialog_home(cx);
                self.apply(cx, |s| s.keep_solver_model(&model));
                self.close_data_dialog(window, cx);
            }
            Page::Scenario(..) => self.back_to_results(window, cx),
        }
    }

    /// Enter: what the page's default button does.
    fn confirm_solver(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.solver_form() else { return };
        match &d.page {
            Page::Parameters(_) => self.run_solver(window, cx),
            Page::Constraint(_) => self.confirm_constraint(false, window, cx),
            Page::Options(_) => self.confirm_options(window, cx),
            Page::Cells(_) => {}
            Page::Reset => self.reset_solver(window, cx),
            Page::Solving(_) => self.stop_solver(window, cx),
            Page::Results(_) => self.confirm_results(window, cx),
            Page::Scenario(..) => self.confirm_solver_scenario(window, cx),
        }
    }

    pub(super) fn render_solver(
        &self,
        d: &SolverForm,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (title, width) = match &d.page {
            Page::Parameters(_) => ("Solver Parameters", WIDTH),
            Page::Constraint(c) if c.at.is_some() => ("Change Constraint", CONSTRAINT_W),
            Page::Constraint(_) => ("Add Constraint", CONSTRAINT_W),
            Page::Options(_) => ("Options", OPTIONS_W),
            Page::Cells(_) => ("Load/Save Model", SMALL_W),
            Page::Reset => ("Reset All", SMALL_W),
            Page::Solving(_) => ("Solver", SMALL_W),
            Page::Results(_) => ("Solver Results", RESULTS_W),
            Page::Scenario(..) => ("Save Scenario", SMALL_W),
        };
        let panel = dialog::panel(title, width, self.bar_height() + 24., window, cx);
        let error = error_line(d.error.as_deref());
        let panel = match &d.page {
            Page::Parameters(p) => self.solver_main_page(panel, d, p, error, window, cx),
            Page::Constraint(c) => self.solver_constraint_page(panel, c, error, window, cx),
            Page::Options(o) => self.solver_options_page(panel, o, error, window, cx),
            Page::Cells(text) => self.solver_cells_page(panel, text, error, window, cx),
            Page::Reset => panel
                .child("Reset all Solver options and cell selections?")
                .child(dialog::buttons([
                    dialog::default_button("OK", cx, Self::reset_solver),
                    dialog::button("Cancel", cx, Self::cancel_solver),
                ])),
            Page::Solving(run) => Self::solver_running_page(panel, run, cx),
            Page::Results(r) => Self::solver_results_page(panel, r, error, cx),
            Page::Scenario(name, _) => self.solver_scenario_page(panel, name, error, window, cx),
        };
        let panel = panel
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.confirm_solver(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.cancel_solver(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }

    #[track_caller]
    fn parameter_field(
        &self,
        p: &Parameters,
        field: Field,
        name: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.dialog_field(
            TextTarget::DataTool,
            name,
            p.text_of(field).text(),
            p.field == field,
            false,
            window,
            cx,
            move |this, _, cx| this.change_parameters(cx, |p| p.enter(field)),
        )
    }

    fn solver_main_page(
        &self,
        panel: Stateful<Div>,
        d: &SolverForm,
        p: &Parameters,
        error: Option<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let model = &d.model;
        let objective = labelled(dialog::label("Se&t Objective:"), 110.);
        let objective = row().child(objective).child(
            self.parameter_field(p, Field::Objective, "Set Objective", window, cx)
                .w(px(WIDTH - 110. - 34.)),
        );
        let valued = matches!(model.goal, SolverGoal::Value(_));
        let goal = |to: SolverGoal| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.change_solver(cx, |d| {
                    d.model.goal = to;
                    if let Page::Parameters(p) = &mut d.page
                        && (to == SolverGoal::Value(0.)) != (p.field == Field::Value)
                        && (p.field == Field::Value || matches!(to, SolverGoal::Value(_)))
                    {
                        p.enter(match to {
                            SolverGoal::Value(_) => Field::Value,
                            _ => Field::Objective,
                        });
                    }
                });
            }
        };
        let mut max = dialog::choice(
            "&Max",
            model.goal == SolverGoal::Max,
            cx,
            goal(SolverGoal::Max),
        );
        let mut min = dialog::choice(
            "Mi&n",
            model.goal == SolverGoal::Min,
            cx,
            goal(SolverGoal::Min),
        );
        let mut of = dialog::choice("&Value Of:", valued, cx, goal(SolverGoal::Value(0.)));
        dialog::join([&mut max, &mut min, &mut of]);
        let value = self.dialog_field(
            TextTarget::DataTool,
            "Value",
            p.value.text(),
            p.field == Field::Value,
            false,
            window,
            cx,
            |this, _, cx| {
                this.change_solver(cx, |d| {
                    if !matches!(d.model.goal, SolverGoal::Value(_)) {
                        d.model.goal = SolverGoal::Value(0.);
                    }
                    if let Page::Parameters(p) = &mut d.page {
                        p.enter(Field::Value);
                    }
                });
            },
        );
        let to = row()
            .mt_2()
            .child("To:")
            .child(max)
            .child(min)
            .child(of)
            .child(value.w(px(100.)));
        let variables = dialog::label("&By Changing Variable Cells:");
        let variables = column().mt_2().child(variables).child(self.parameter_field(
            p,
            Field::Variables,
            "By Changing Variable Cells",
            window,
            cx,
        ));
        let label = dialog::label("S&ubject to the Constraints:");
        let rows = model.constraints.iter().enumerate().map(|(i, c)| {
            let text = c.to_string();
            widgets::row(
                i,
                text,
                p.picked == Some(i),
                false,
                cx,
                move |this, _, cx| {
                    this.change_parameters(cx, |p| p.picked = Some(i));
                },
            )
        });
        let rows: Vec<_> = rows.collect();
        let list = widgets::list_box("Subject to the Constraints", LIST_H)
            .w(px(LIST_W))
            .children(rows);
        let chosen = p.picked.is_some_and(|i| i < model.constraints.len());
        let change = if chosen {
            dialog::button("&Change", cx, |this, window, cx| {
                this.edit_constraint(true, window, cx);
            })
        } else {
            dialog::disabled_button("&Change")
        };
        let delete = if chosen {
            dialog::button("&Delete", cx, Self::delete_constraint)
        } else {
            dialog::disabled_button("&Delete")
        };
        let add = dialog::button("&Add", cx, |this, window, cx| {
            this.edit_constraint(false, window, cx);
        });
        let buttons = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(add)
            .child(change)
            .child(delete)
            .child(dialog::button("&Reset All", cx, |this, window, cx| {
                this.solver_page(Page::Reset, window, cx);
            }))
            .child(dialog::button("&Load/Save", cx, Self::open_solver_cells));
        let constraints = column()
            .mt_2()
            .child(label)
            .child(div().flex().justify_between().child(list).child(buttons));
        let positive = dialog::checkbox(
            "Ma&ke Unconstrained Variables Non-Negative",
            model.non_negative,
            cx,
            |this, _, cx| {
                this.change_solver(cx, |d| d.model.non_negative = !d.model.non_negative);
            },
        );
        let names = SolverEngine::ALL.map(|e| SharedString::from(e.name()));
        let engine = SolverEngine::ALL.iter().position(|e| *e == model.engine);
        let method = dialog::label("S&elect a Solving Method:");
        let method = row()
            .mt_1()
            .child(method)
            .child(widgets::combo(
                "Select a Solving Method",
                &names,
                engine,
                &[],
                160.,
                cx,
                |this, i, _, cx| {
                    this.change_solver(cx, |d| d.model.engine = SolverEngine::ALL[i]);
                },
            ))
            .child(dialog::button("O&ptions", cx, Self::open_solver_options));
        panel
            .child(objective.mt_1())
            .child(to)
            .child(variables)
            .child(constraints)
            .child(div().mt_2().child(positive))
            .child(method)
            .child(div().mt_2().child(
                "GRG Nonlinear is for smooth models, Simplex LP for linear ones and \
                 Evolutionary for models that are not smooth.",
            ))
            .children(error)
            .child(dialog::buttons([
                dialog::default_button("&Solve", cx, Self::run_solver),
                dialog::button("Cl&ose", cx, Self::close_solver),
            ]))
    }

    fn solver_constraint_page(
        &self,
        panel: Stateful<Div>,
        c: &Constraint,
        error: Option<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let field = |name: &'static str, in_right: bool, cx: &mut Context<Self>| {
            let text = if in_right { &c.right } else { &c.left };
            self.dialog_field(
                TextTarget::DataTool,
                name,
                text.text(),
                c.in_right == in_right,
                false,
                window,
                cx,
                move |this, _, cx| {
                    this.change_constraint(cx, |c| {
                        c.in_right = in_right;
                        if in_right {
                            c.right.select_all();
                        } else {
                            c.left.select_all();
                        }
                    });
                },
            )
            .w(px(150.))
        };
        let left = dialog::label("C&ell Reference:");
        let left = column()
            .child(left)
            .child(field("Cell Reference", false, cx));
        let labels = SolverRelation::ALL.map(|r| SharedString::from(r.label()));
        let at = SolverRelation::ALL.iter().position(|r| *r == c.relation);
        let relation = widgets::combo("Relation", &labels, at, &[], 64., cx, |this, i, _, cx| {
            this.change_constraint(cx, |c| {
                c.relation = SolverRelation::ALL[i];
                c.in_right &= c.relation.word().is_none();
            });
        });
        let right = dialog::label("Co&nstraint:");
        let right = column().child(right).child(match c.relation.word() {
            Some(word) => super::dialog_field::disabled_field("Constraint", word).w(px(150.)),
            None => field("Constraint", true, cx),
        });
        let mut buttons = vec![
            dialog::default_button("&OK", cx, |this, window, cx| {
                this.confirm_constraint(false, window, cx);
            }),
            dialog::button("&Cancel", cx, Self::cancel_solver),
        ];
        if c.at.is_none() {
            buttons.insert(
                1,
                dialog::button("&Add", cx, |this, window, cx| {
                    this.confirm_constraint(true, window, cx);
                }),
            );
        }
        panel
            .child(
                div()
                    .mt_1()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(left)
                    .child(relation)
                    .child(right),
            )
            .children(error)
            .child(dialog::buttons(buttons))
    }

    #[track_caller]
    fn option_row(&self, o: &Options, n: Number, window: &Window, cx: &mut Context<Self>) -> Div {
        let (label, _) = n.label();
        let text = labelled(dialog::label(label), OPTIONS_W - OPTION_W - 80.);
        let field = self.dialog_field(
            TextTarget::DataTool,
            &n.name(),
            o.texts[n as usize].text(),
            o.field == n,
            false,
            window,
            cx,
            move |this, _, cx| this.change_options(cx, |o| o.enter(n)),
        );
        row().child(text).child(field.w(px(OPTION_W)))
    }

    fn solver_options_page(
        &self,
        panel: Stateful<Div>,
        o: &Options,
        error: Option<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let tabs = [
            ("All Methods", Tab::All),
            ("GRG Nonlinear", Tab::Grg),
            ("Evolutionary", Tab::Evolutionary),
        ]
        .map(|(name, tab)| {
            widgets::tab(name, o.tab == tab, cx, move |this, _, cx| {
                this.change_options(cx, |o| o.show(tab));
            })
        });
        let strip = widgets::tabs("Options", tabs);
        let options = &o.model.options;
        let toggle = |change: fn(&mut SolverModel)| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.change_options(cx, |o| change(&mut o.model));
            }
        };
        let bounds = |cx: &mut Context<Self>| {
            dialog::checkbox(
                "Require &Bounds on Variables",
                options.require_bounds,
                cx,
                toggle(|m| m.options.require_bounds = !m.options.require_bounds),
            )
        };
        let page = match o.tab {
            Tab::All => {
                let precision = self.option_row(o, Number::Precision, window, cx);
                let scaling = dialog::checkbox(
                    "Use Automatic S&caling",
                    options.scaling,
                    cx,
                    toggle(|m| m.options.scaling = !m.options.scaling),
                );
                let trials =
                    dialog::disabled_checkbox("Show Iteration &Results", options.show_trials);
                let relaxed = dialog::checkbox(
                    "I&gnore Integer Constraints",
                    options.relaxed,
                    cx,
                    toggle(|m| m.options.relaxed = !m.options.relaxed),
                );
                let tolerance = self.option_row(o, Number::Tolerance, window, cx);
                let limits = column()
                    .gap_1()
                    .child(self.option_row(o, Number::MaxTime, window, cx))
                    .child(self.option_row(o, Number::Iterations, window, cx))
                    .child("Evolutionary and Integer Constraints:")
                    .child(self.option_row(o, Number::Subproblems, window, cx))
                    .child(self.option_row(o, Number::Feasible, window, cx));
                widgets::page()
                    .child(precision)
                    .child(scaling)
                    .child(trials)
                    .child(framed(
                        "Solving with Integer Constraints",
                        column().gap_1().child(relaxed).child(tolerance),
                    ))
                    .child(framed("Solving Limits", limits))
            }
            Tab::Grg => {
                let convergence = self.option_row(o, Number::Convergence, window, cx);
                let kind = |central: bool| {
                    move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                        this.change_options(cx, |o| o.model.options.central = central);
                    }
                };
                let forward = dialog::choice("&Forward", !options.central, cx, kind(false));
                let central = dialog::choice("C&entral", options.central, cx, kind(true));
                let multistart = dialog::checkbox(
                    "Use &Multistart",
                    options.multistart,
                    cx,
                    toggle(|m| m.options.multistart = !m.options.multistart),
                );
                let starts = column()
                    .gap_1()
                    .child(multistart)
                    .child(self.option_row(o, Number::Population, window, cx))
                    .child(self.option_row(o, Number::Seed, window, cx))
                    .child(bounds(cx));
                widgets::page()
                    .child(convergence)
                    .child(framed(
                        "Derivatives",
                        dialog::group("Derivatives", [forward, central]),
                    ))
                    .child(framed("Multistart", starts))
            }
            Tab::Evolutionary => widgets::page()
                .child(self.option_row(o, Number::Convergence, window, cx))
                .child(self.option_row(o, Number::Mutation, window, cx))
                .child(self.option_row(o, Number::Population, window, cx))
                .child(self.option_row(o, Number::Seed, window, cx))
                .child(self.option_row(o, Number::Improve, window, cx))
                .child(bounds(cx)),
        };
        panel
            .child(strip)
            .child(page.p_2().flex().flex_col().gap_1())
            .children(error)
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_options),
                dialog::button("Cancel", cx, Self::cancel_solver),
            ]))
    }

    fn solver_cells_page(
        &self,
        panel: Stateful<Div>,
        text: &TextBuffer,
        error: Option<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let field = self.dialog_field(
            TextTarget::DataTool,
            "Model cells",
            text.text(),
            true,
            false,
            window,
            cx,
            |_, _, _| {},
        );
        panel
            .child(
                "Select the cells that hold a saved model to load it, or the first of the \
                 empty cells to save this one in.",
            )
            .child(field.mt_2())
            .children(error)
            .child(dialog::buttons([
                dialog::button("&Load", cx, |this, window, cx| {
                    this.use_solver_cells(false, window, cx);
                }),
                dialog::button("&Save", cx, |this, window, cx| {
                    this.use_solver_cells(true, window, cx);
                }),
                dialog::button("Cancel", cx, Self::cancel_solver),
            ]))
    }

    fn solver_running_page(
        panel: Stateful<Div>,
        run: &Run,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let now = *run.progress.lock().unwrap_or_else(PoisonError::into_inner);
        let said = format!(
            "Solving\u{2026} Iterations: {}  Subproblems: {}",
            now.iterations, now.subproblems
        );
        let objective = now
            .objective
            .map(|v| format!("Objective Cell: {}", zcel_core::format_general(v)));
        let stop = if run.stop.load(Ordering::Relaxed) {
            dialog::disabled_button("&Stop")
        } else {
            dialog::default_button("&Stop", cx, Self::stop_solver)
        };
        panel
            .child(SharedString::from(said))
            .children(objective.map(SharedString::from))
            .child(dialog::buttons([stop]))
    }

    fn solver_results_page(
        panel: Stateful<Div>,
        r: &Results,
        error: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let choose = |keep: bool| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.change_results(cx, |r| r.keep = keep);
            }
        };
        let keep = dialog::choice("&Keep Solver Solution", r.keep, cx, choose(true));
        let restore = dialog::choice("&Restore Original Values", !r.keep, cx, choose(false));
        let values = dialog::group("Solution", [keep, restore])
            .flex_col()
            .items_start();
        let back = dialog::checkbox(
            "Return to Solver &Parameters Dialog",
            r.back,
            cx,
            |this, _, cx| this.change_results(cx, |r| r.back = !r.back),
        );
        let reports = (!r.reports.is_empty()).then(|| {
            let names: Vec<SharedString> = r.reports.iter().map(|(n, _)| n.name().into()).collect();
            let ticked: Vec<bool> = r.reports.iter().map(|(_, on)| *on).collect();
            let list = tick_list(
                "Reports",
                64.,
                &names,
                &ticked,
                &r.scroll,
                cx,
                |this, i, _, cx| {
                    this.change_results(cx, |r| {
                        if let Some((_, on)) = r.reports.get_mut(i) {
                            *on = !*on;
                        }
                    });
                },
            );
            column().child("Reports").child(list.w(px(150.)))
        });
        panel
            .child(div().child(r.answer.result.message()))
            .child(
                div()
                    .mt_2()
                    .flex()
                    .justify_between()
                    .child(column().gap_2().child(values).child(back))
                    .children(reports),
            )
            .children(error)
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_results),
                dialog::button("&Cancel", cx, Self::cancel_solver),
                dialog::button("&Save Scenario...", cx, Self::open_solver_scenario),
            ]))
    }

    fn solver_scenario_page(
        &self,
        panel: Stateful<Div>,
        name: &TextBuffer,
        error: Option<Div>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = dialog::label("Scenario &Name:");
        let field = self.dialog_field(
            TextTarget::DataTool,
            "Scenario Name",
            name.text(),
            true,
            false,
            window,
            cx,
            |_, _, _| {},
        );
        panel
            .child(column().child(label).child(field))
            .children(error)
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::confirm_solver_scenario),
                dialog::button("Cancel", cx, Self::cancel_solver),
            ]))
    }
}

#[cfg(test)]
#[path = "solver_tests.rs"]
mod tests;
