//! Defined names: words that stand for a reference, a range or another
//! formula, as in `=SUM(Sales) * TaxRate`.
//!
//! A name belongs to the whole book or to one sheet. A formula looks for a
//! name on its own sheet first, then in the book. Unqualified references in
//! a definition read from the sheet of the formula using the name, so
//! definitions usually name their sheet: `Data!$B$2:$B$20`.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::Deref;

use super::{Addr, Book};
use crate::formula::{self, Expr, FormulaError, StructuredRef};
use crate::{CellError, CellRange, CellRef, LineEdit, SheetId};

/// The most references and names followed for the areas a name stands for:
/// names of names of several areas multiply, and a file may have any.
const MOST_PARTS: u32 = 10_000;

/// Longest name other spreadsheets accept.
const MAX_NAME: usize = 255;

/// A name and what it stands for.
#[derive(Debug, Clone)]
pub struct DefinedName {
    name: String,
    scope: Option<SheetId>,
    /// The definition as written, without its `=`.
    formula: String,
    pub(super) expr: Expr,
    /// The definition is kept as text only (it refers to another workbook,
    /// or zcel cannot read it); the name stands for `#REF!`.
    opaque: bool,
    /// Hidden from name lists, as files can mark a name.
    hidden: bool,
    comment: Option<String>,
    /// The definition has references without `$`, which read relative to
    /// the cell of the formula using the name: `Sheet1!A2` is the cell
    /// below it, as in Excel.
    relative: bool,
}

impl DefinedName {
    /// The name as it was defined; names match ignoring case.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The sheet the name belongs to, or `None` for the whole book.
    pub fn scope(&self) -> Option<SheetId> {
        self.scope
    }

    /// The definition, without its `=`.
    pub fn formula(&self) -> &str {
        &self.formula
    }

    /// Whether the definition is kept as text zcel cannot read.
    pub fn is_opaque(&self) -> bool {
        self.opaque
    }

    /// Whether files hide the name from name lists.
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    pub fn comment(&self) -> Option<&str> {
        self.comment.as_deref()
    }
}

/// The defined names of a book, in the order they were defined, and where
/// each is among them.
#[derive(Debug, Clone, Default)]
pub(super) struct Names {
    list: Vec<DefinedName>,
    /// By the sheet a name belongs to and its lower-cased spelling.
    places: HashMap<(Option<SheetId>, String), usize>,
}

impl Deref for Names {
    type Target = [DefinedName];

    fn deref(&self) -> &[DefinedName] {
        &self.list
    }
}

impl From<Vec<DefinedName>> for Names {
    fn from(list: Vec<DefinedName>) -> Self {
        let mut names = Self::default();
        for name in list {
            names.push(name);
        }
        names
    }
}

impl Names {
    /// Where the name spelt `name` that belongs to exactly `scope` is.
    pub(super) fn find(&self, name: &str, scope: Option<SheetId>) -> Option<usize> {
        self.places.get(&(scope, name.to_lowercase())).copied()
    }

    fn push(&mut self, name: DefinedName) {
        let key = (name.scope, name.name.to_lowercase());
        self.places.entry(key).or_insert(self.list.len());
        self.list.push(name);
    }

    /// A name to change, but for its scope and what it is found by.
    fn at_mut(&mut self, place: usize) -> &mut DefinedName {
        &mut self.list[place]
    }

    /// Calls a name something else, where it is.
    pub(super) fn rename(&mut self, place: usize, name: &str) {
        self.list[place].name = name.to_owned();
        *self = std::mem::take(&mut self.list).into();
    }

    /// Writes a definition anew, `read` parsing it.
    pub(super) fn rewrite(
        &mut self,
        place: usize,
        text: String,
        read: &dyn Fn(&str) -> Option<Expr>,
    ) {
        let name = &mut self.list[place];
        if !name.opaque {
            name.expr = read(&text).unwrap_or(Expr::Error(CellError::Ref));
        }
        name.formula = text;
    }

    fn remove(&mut self, place: usize) -> DefinedName {
        let removed = self.list.remove(place);
        *self = std::mem::take(&mut self.list).into();
        removed
    }
}

/// A name to add to a book, as [`Book::add_names`] takes it.
#[derive(Debug, Clone)]
pub(super) struct NewName {
    pub name: String,
    pub scope: Option<SheetId>,
    pub formula: String,
    opaque: bool,
    hidden: bool,
    comment: Option<String>,
}

impl NewName {
    pub fn of(name: &DefinedName) -> Self {
        Self {
            name: name.name.clone(),
            scope: name.scope,
            formula: name.formula.clone(),
            opaque: name.opaque,
            hidden: name.hidden,
            comment: name.comment.clone(),
        }
    }
}

/// Why a name could not be defined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameError {
    EmptyName,
    NameTooLong,
    /// Names start with a letter or `_`.
    InvalidStart(char),
    /// Names hold letters, digits, `_` and `.`.
    InvalidCharacter(char),
    /// Names cannot read as a cell reference (`A1`, `R1C1`) or a boolean.
    Reserved(String),
    NoSuchSheet,
    NoSuchName,
    /// There is a name spelt like it.
    Taken,
    /// With it, a formula would be longer than one can be.
    FormulaTooLong,
    Formula(FormulaError),
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => f.write_str("A name cannot be empty"),
            Self::NameTooLong => write!(f, "A name can have at most {MAX_NAME} characters"),
            Self::InvalidStart(c) => write!(f, "A name cannot start with \"{c}\""),
            Self::InvalidCharacter(c) => write!(f, "A name cannot contain \"{c}\""),
            Self::Reserved(name) => write!(f, "\"{name}\" cannot be a name"),
            Self::NoSuchSheet => f.write_str("That sheet no longer exists"),
            Self::NoSuchName => f.write_str("That name no longer exists"),
            Self::Taken => f.write_str("The name you entered already exists. Enter a unique name."),
            Self::FormulaTooLong => f.write_str(
                "With this name a formula that uses it would be longer than 8192 characters. \
                 Enter a shorter name.",
            ),
            Self::Formula(e) => write!(f, "The definition is not a valid formula: {e}"),
        }
    }
}

impl std::error::Error for NameError {}

/// Checks a name against the rules other spreadsheets apply.
pub(super) fn check_name(name: &str) -> Result<(), NameError> {
    let first = name.chars().next().ok_or(NameError::EmptyName)?;
    if name.chars().count() > MAX_NAME {
        return Err(NameError::NameTooLong);
    }
    if !(first.is_alphabetic() || first == '_') {
        return Err(NameError::InvalidStart(first));
    }
    if let Some(c) = name
        .chars()
        .find(|c| !(c.is_alphanumeric() || matches!(c, '_' | '.')))
    {
        return Err(NameError::InvalidCharacter(c));
    }
    let boolean = name.eq_ignore_ascii_case("TRUE") || name.eq_ignore_ascii_case("FALSE");
    if boolean || formula::looks_like_reference(name) {
        return Err(NameError::Reserved(name.to_owned()));
    }
    Ok(())
}

impl Book {
    /// Every defined name, in the order they were defined.
    pub fn names(&self) -> &[DefinedName] {
        &self.names
    }

    /// The definition of `name` in exactly `scope` (`None`: the book),
    /// without its `=`.
    pub fn name_formula(&self, name: &str, scope: Option<SheetId>) -> Option<&str> {
        let place = self.names.find(name, scope)?;
        Some(self.names[place].formula.as_str())
    }

    /// Defines `name` in `scope` (`None`: the whole book) as `formula`, with
    /// or without a leading `=`, replacing any definition it had there.
    /// Formulas using the name recalculate. Returns the previous definition.
    pub fn define_name(
        &mut self,
        name: &str,
        scope: Option<SheetId>,
        formula: &str,
    ) -> Result<Option<String>, NameError> {
        check_name(name)?;
        if scope.is_some_and(|s| !self.contains_sheet(s)) {
            return Err(NameError::NoSuchSheet);
        }
        let src = formula.strip_prefix('=').unwrap_or(formula);
        let expr = self.parse_definition(src).map_err(NameError::Formula)?;
        let defined = DefinedName {
            name: name.to_owned(),
            scope,
            formula: src.to_owned(),
            expr,
            opaque: false,
            hidden: false,
            comment: None,
            relative: formula::has_relative_references(src),
        };
        Ok(self.place_name(defined))
    }

    /// Parses a definition as typed. Unlike a cell's formula it may be
    /// several references with commas between them and no brackets round
    /// them: `Sheet1!$A$1:$A$3,Sheet1!$D$1`.
    fn parse_definition(&self, src: &str) -> Result<Expr, FormulaError> {
        self.parse_entry(src)
            .or_else(|e| self.parse_areas(src).ok_or(e))
    }

    /// [`Book::parse_definition`] for one that was sound once.
    pub(super) fn read_definition(&self, src: &str) -> Result<Expr, FormulaError> {
        formula::parse_with(src, &|n| self.worksheet_by_name(n))
            .or_else(|e| self.parse_areas(src).ok_or(e))
    }

    fn parse_areas(&self, src: &str) -> Option<Expr> {
        let areas = format!("({src})");
        formula::parse_with(&areas, &|n| self.worksheet_by_name(n))
            .ok()
            .filter(|e| matches!(e, Expr::Union(_)))
    }

    /// Puts a name in, keeping the hidden flag and comment of the one it
    /// replaces, and returns that one's definition.
    fn place_name(&mut self, mut defined: DefinedName) -> Option<String> {
        let previous = match self.names.find(&defined.name, defined.scope) {
            Some(place) => {
                let slot = self.names.at_mut(place);
                defined.hidden = slot.hidden;
                defined.comment = slot.comment.take();
                Some(std::mem::replace(slot, defined).formula)
            }
            None => {
                self.names.push(defined);
                None
            }
        };
        self.names_changed(Vec::new());
        previous
    }

    /// Adds names that were sound where they were, but for one the book has
    /// already. Nothing is worked out again.
    pub(super) fn add_names(&mut self, names: Vec<NewName>) {
        for new in names {
            if self.names.find(&new.name, new.scope).is_some() {
                continue;
            }
            let read = match new.opaque {
                true => None,
                false => self.read_definition(&new.formula).ok(),
            };
            self.names.push(DefinedName {
                opaque: read.is_none(),
                relative: read.is_some() && formula::has_relative_references(&new.formula),
                expr: read.unwrap_or(Expr::Error(CellError::Ref)),
                name: new.name,
                scope: new.scope,
                formula: new.formula,
                hidden: new.hidden,
                comment: new.comment,
            });
        }
    }

    /// Gives names the definitions `f` says, or leaves those it says nothing
    /// of. Nothing is worked out again.
    pub(super) fn redefine_names(&mut self, f: &dyn Fn(&DefinedName) -> Option<String>) {
        for i in 0..self.names.len() {
            let Some(text) = f(&self.names[i]).filter(|t| *t != self.names[i].formula) else {
                continue;
            };
            let read = match self.names[i].opaque {
                true => None,
                false => self.read_definition(&text).ok(),
            };
            let name = self.names.at_mut(i);
            name.formula = text;
            name.opaque = read.is_none();
            name.expr = read.unwrap_or(Expr::Error(CellError::Ref));
        }
    }

    /// Defines `name` as text zcel does not read: a reference to another
    /// workbook, say. The name stands for `#REF!` but is saved as it was.
    pub fn define_opaque_name(
        &mut self,
        name: &str,
        scope: Option<SheetId>,
        formula: &str,
    ) -> Result<Option<String>, NameError> {
        check_name(name)?;
        if scope.is_some_and(|s| !self.contains_sheet(s)) {
            return Err(NameError::NoSuchSheet);
        }
        let src = formula.strip_prefix('=').unwrap_or(formula);
        Ok(self.place_name(DefinedName {
            name: name.to_owned(),
            scope,
            formula: src.to_owned(),
            expr: Expr::Error(CellError::Ref),
            opaque: true,
            hidden: false,
            comment: None,
            relative: false,
        }))
    }

    /// Sets whether files hide the name, and its comment. Does nothing for
    /// a name that is not defined in `scope`.
    pub fn set_name_details(
        &mut self,
        name: &str,
        scope: Option<SheetId>,
        hidden: bool,
        comment: Option<&str>,
    ) {
        if let Some(place) = self.names.find(name, scope) {
            let n = self.names.at_mut(place);
            n.hidden = hidden;
            n.comment = comment.map(str::to_owned);
        }
    }

    /// A name of `sheet` that name lists do not show, not yet defined.
    /// Text that is no formula is kept as it is.
    pub(super) fn hidden_name(&self, sheet: SheetId, name: String, formula: String) -> DefinedName {
        let parsed = self.parse_definition(&formula);
        DefinedName {
            name,
            scope: Some(sheet),
            opaque: parsed.is_err(),
            expr: parsed.unwrap_or(Expr::Error(CellError::Ref)),
            relative: formula::has_relative_references(&formula),
            formula,
            hidden: true,
            comment: None,
        }
    }

    /// Puts `names` in place of the hidden ones of `sheet` that begin with
    /// `prefix`, and returns the ones there were. A name the user sees is
    /// the user's own, whatever it begins with.
    pub(super) fn swap_names(
        &mut self,
        sheet: SheetId,
        prefix: &str,
        names: Vec<DefinedName>,
    ) -> Vec<DefinedName> {
        let ours = |n: &DefinedName| {
            n.scope == Some(sheet)
                && n.hidden
                && n.name
                    .get(..prefix.len())
                    .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
        };
        let (old, mut kept): (Vec<_>, Vec<_>) =
            (std::mem::take(&mut self.names).list.into_iter()).partition(ours);
        kept.extend(names);
        self.names = kept.into();
        self.names_changed(Vec::new());
        old
    }

    /// Removes `name` from exactly `scope`, returning its definition.
    /// Formulas using it show `#NAME?`, or fall back to a book-wide name of
    /// the same spelling.
    pub fn remove_name(&mut self, name: &str, scope: Option<SheetId>) -> Option<String> {
        let i = self.names.find(name, scope)?;
        let removed = self.names.remove(i);
        self.names_changed(Vec::new());
        Some(removed.formula)
    }

    /// The cells `name` stands for, as a formula on `sheet` sees it, when it
    /// stands for a cell or a range (possibly through other names).
    pub fn name_target(&self, sheet: SheetId, name: &str) -> Option<(SheetId, CellRange)> {
        let Some(mut expr) = self.name_expr(sheet, name) else {
            if let Some(data) = self.table_data(name) {
                return Some(data);
            }
            // A print area that is one plain range is no name here.
            let is_area = name.eq_ignore_ascii_case(super::PRINT_AREA_NAME);
            return match self.page_setup(sheet).print_area[..] {
                [area] if is_area => Some((sheet, area)),
                _ => None,
            };
        };
        // A name standing for a name, at most as deep as evaluation goes.
        for _ in 0..formula::MAX_NAME_DEPTH {
            match expr {
                Expr::Ref(at) => return Some((sheet, CellRange::single(*at))),
                Expr::Range(r) => return Some((sheet, *r)),
                Expr::SheetRef(s, r) => return Some((*s, *r)),
                Expr::Name(n) => match self.name_expr(sheet, n) {
                    Some(definition) => expr = definition,
                    None => return self.table_data(n),
                },
                Expr::Structured(s) => return self.resolve_structured(s, sheet, None).ok(),
                _ => return None,
            }
        }
        None
    }

    /// The areas `expr` stands for, as a formula on `sheet` sees them: a
    /// reference, a name (a table's too, which is its data), or several of
    /// them joined with commas, all on one sheet. In the order written.
    pub fn areas_meant_by(&self, sheet: SheetId, expr: &Expr) -> Option<(SheetId, Vec<CellRange>)> {
        self.areas_within(
            sheet,
            expr,
            formula::MAX_NAME_DEPTH,
            &mut MOST_PARTS.clone(),
        )
    }

    fn areas_within(
        &self,
        sheet: SheetId,
        expr: &Expr,
        depth: u16,
        left: &mut u32,
    ) -> Option<(SheetId, Vec<CellRange>)> {
        *left = left.checked_sub(1)?;
        match expr {
            Expr::Ref(at) => Some((sheet, vec![CellRange::single(*at)])),
            Expr::Range(r) => Some((sheet, vec![*r])),
            Expr::SheetRef(s, r) => Some((*s, vec![*r])),
            Expr::Name(name) => match self.name_expr(sheet, name) {
                Some(expr) => self.areas_within(sheet, expr, depth.checked_sub(1)?, left),
                None => {
                    if let Some((on, data)) = self.table_data(name) {
                        return Some((on, vec![data]));
                    }
                    // Print areas are kept with the page setup.
                    let areas = &self.page_setup(sheet).print_area;
                    let is_area = name.eq_ignore_ascii_case(super::PRINT_AREA_NAME);
                    (is_area && !areas.is_empty()).then(|| (sheet, areas.clone()))
                }
            },
            Expr::SheetName(on, name) => {
                let name = Expr::Name(name.to_string());
                self.areas_within(*on, &name, depth.checked_sub(1)?, left)
            }
            Expr::Structured(s) => {
                let (on, range) = self.resolve_structured(s, sheet, None).ok()?;
                Some((on, vec![range]))
            }
            Expr::Union(parts) => {
                let mut found: Option<(SheetId, Vec<CellRange>)> = None;
                for part in parts {
                    let (on, areas) =
                        self.areas_within(sheet, part, depth.checked_sub(1)?, left)?;
                    match &mut found {
                        Some((first, all)) if *first == on => all.extend(areas),
                        Some(_) => return None,
                        None => found = Some((on, areas)),
                    }
                }
                found
            }
            _ => None,
        }
    }

    /// A name that stands for exactly `range` on `sheet`, as seen from that
    /// sheet: the first such name defined, the sheet's own first.
    pub fn name_for_range(&self, sheet: SheetId, range: CellRange) -> Option<&str> {
        let visible = |n: &&DefinedName| match n.scope {
            Some(s) => s == sheet,
            // A book-wide name hidden by the sheet's own of that spelling.
            None => self
                .resolve_name(sheet, &n.name)
                .is_some_and(|i| self.names[i].scope.is_none()),
        };
        let mut candidates: Vec<&DefinedName> = self.names.iter().filter(visible).collect();
        candidates.sort_by_key(|n| n.scope.is_none());
        candidates
            .into_iter()
            .find(|n| self.name_target(sheet, &n.name) == Some((sheet, range)))
            .map(|n| n.name.as_str())
    }

    /// The name a formula on `sheet` means by `name`: the sheet's own, else
    /// the book's. Returns its index in `names`.
    pub(super) fn resolve_name(&self, sheet: SheetId, name: &str) -> Option<usize> {
        self.names
            .find(name, Some(sheet))
            .or_else(|| self.names.find(name, None))
    }

    /// The data of the table called `name`, which its name alone stands for
    /// in a formula, as `Sales[]` does.
    pub(super) fn table_data(&self, name: &str) -> Option<(SheetId, CellRange)> {
        let table = self.table_named(name)?;
        let data = table.resolve(&StructuredRef::default(), None).ok()?;
        Some((table.sheet, data))
    }

    pub(super) fn name_expr(&self, sheet: SheetId, name: &str) -> Option<&Expr> {
        self.resolve_name(sheet, name).map(|i| &self.names[i].expr)
    }

    /// What `name` stands for in a formula on `sheet` in cell `origin`: a
    /// definition with relative references is moved from A1 to there,
    /// round the sheet's edges. The name of a table stands for its data.
    pub(super) fn name_expr_at(
        &self,
        sheet: SheetId,
        name: &str,
        origin: Option<CellRef>,
    ) -> Option<Cow<'_, Expr>> {
        let Some(i) = self.resolve_name(sheet, name) else {
            let table = self.table_named(name)?;
            return Some(Cow::Owned(Expr::Structured(Box::new(StructuredRef {
                table: Some(table.name.clone()),
                ..StructuredRef::default()
            }))));
        };
        let defined = &self.names[i];
        match origin {
            Some(at) if defined.relative && (at.row != 0 || at.col != 0) => {
                // Read anew at each use, which the formula using it pays for.
                formula::spend(64 * defined.formula.len() as u64);
                let text = formula::shift_references_wrapping(
                    &defined.formula,
                    i64::from(at.row),
                    i64::from(at.col),
                );
                self.read_definition(&text).ok().map(Cow::Owned)
            }
            _ => Some(Cow::Borrowed(&defined.expr)),
        }
    }

    /// Everything a formula on `sheet` in cell `origin` reads, through
    /// references and through the names it uses, with unqualified
    /// references on `sheet`.
    pub(super) fn dependencies(
        &self,
        sheet: SheetId,
        origin: Option<CellRef>,
        expr: &Expr,
    ) -> Vec<(SheetId, CellRange)> {
        let mut out = Vec::new();
        // Each name is read once, and after what uses it rather than
        // inside it: names may stand for names thousands deep.
        let mut seen = HashSet::new();
        let mut waiting = vec![(sheet, Cow::Borrowed(expr))];
        while let Some((sheet, expr)) = waiting.pop() {
            self.collect_dependencies(sheet, origin, &expr, &mut out);
            expr.for_each_name(&mut |on, name| {
                let on = on.unwrap_or(sheet);
                let Some(i) = self.resolve_name(on, name) else {
                    out.extend(self.table_data(name));
                    return;
                };
                if seen.insert(i)
                    && let Some(definition) = self.name_expr_at(on, name, origin)
                {
                    waiting.push((on, definition));
                }
            });
        }
        out.sort_unstable_by_key(|(s, r)| (*s, r.start, r.end));
        out.dedup();
        out
    }

    /// Adds what the references written in `expr` read.
    fn collect_dependencies(
        &self,
        sheet: SheetId,
        origin: Option<CellRef>,
        expr: &Expr,
        out: &mut Vec<(SheetId, CellRange)>,
    ) {
        out.extend(
            expr.references()
                .into_iter()
                .map(|(s, range)| (s.unwrap_or(sheet), range)),
        );
        for (first, last, range) in expr.sheet_spans() {
            out.extend(
                self.sheets_between(first, last)
                    .into_iter()
                    .map(|s| (s, range)),
            );
        }
        // Structured references read the cells their tables cover now.
        expr.for_each_structured(&mut |s| {
            if let Ok((on, range)) = self.resolve_structured(s, sheet, origin) {
                out.push((on, range));
            }
        });
    }

    /// Relinks and recalculates every formula that uses a name, after names
    /// were defined, removed or moved, together with the cells in `also`.
    pub(super) fn names_changed(&mut self, mut also: Vec<Addr>) {
        also.extend(self.relink_name_users());
        self.recalculate(&also);
    }

    /// Recomputes the dependencies of every formula that uses a name, and
    /// returns those formulas. Rare edits, so it scans every formula rather
    /// than keeping an index of who uses which name.
    pub(super) fn relink_name_users(&mut self) -> Vec<Addr> {
        let users: Vec<Addr> = self
            .sheets
            .iter()
            .flat_map(|data| {
                data.grid.cells.iter().filter_map(move |(at, cell)| {
                    let uses = cell.formula()?.shape().uses_names();
                    uses.then_some(Addr { sheet: data.id, at })
                })
            })
            .collect();
        for &addr in &users {
            self.relink_formula(addr);
        }
        users
    }

    /// Reparses a definition after its text was rewritten. Text that no
    /// longer parses stands for `#REF!`.
    fn reparse_name(&mut self, i: usize) {
        if self.names[i].opaque {
            return;
        }
        let expr = self
            .read_definition(&self.names[i].formula)
            .unwrap_or(Expr::Error(CellError::Ref));
        self.names.at_mut(i).expr = expr;
    }

    /// Rewrites definitions for a renamed sheet (`Some(new)`) or a deleted
    /// one (`None`). Names that belong to a deleted sheet go with it.
    pub(super) fn rename_sheet_in_names(&mut self, sheet: SheetId, old: &str, new: Option<&str>) {
        if new.is_none() {
            let mut left = std::mem::take(&mut self.names).list;
            left.retain(|n| n.scope != Some(sheet));
            self.names = left.into();
        }
        for i in 0..self.names.len() {
            let text = formula::rename_sheet_references(&self.names[i].formula, old, new);
            if text != self.names[i].formula {
                self.names.at_mut(i).formula = text;
                // Renaming keeps sheet ids, so only a deletion changes meaning.
                if new.is_none() {
                    self.reparse_name(i);
                }
            }
        }
    }

    /// Rewrites the definitions zcel understands by `f`.
    pub(super) fn rewrite_definitions(&mut self, f: impl Fn(&str) -> String) {
        for i in 0..self.names.len() {
            let text = f(&self.names[i].formula);
            if !self.names[i].opaque && text != self.names[i].formula {
                self.names.at_mut(i).formula = text;
                self.reparse_name(i);
            }
        }
    }

    /// Moves references in definitions for rows or columns inserted or
    /// deleted on `sheet`. Unqualified references move only in names that
    /// belong to that sheet.
    pub(super) fn edit_lines_in_names(&mut self, sheet: SheetId, edit: &LineEdit) {
        for i in 0..self.names.len() {
            // Text kept from another file is not ours to rewrite.
            if self.names[i].opaque {
                continue;
            }
            let scope = self.names[i].scope;
            let on_edited_sheet = |name: Option<&str>| match name {
                None => scope == Some(sheet),
                Some(name) => self.sheet_by_name(name) == Some(sheet),
            };
            let text = formula::adjust_references(&self.names[i].formula, edit, &on_edited_sheet);
            if text != self.names[i].formula {
                let name = self.names.at_mut(i);
                name.relative = formula::has_relative_references(&text);
                name.formula = text;
                self.reparse_name(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Axis, CellRef};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn show(book: &Book, sheet: SheetId, cell: &str) -> String {
        book.display(sheet, at(cell)).unwrap_or_default()
    }

    /// A book with 1..=4 in Sheet1!A1:A4.
    fn numbers() -> (Book, SheetId) {
        let mut book = Book::new();
        let s = book.first_sheet();
        for (i, cell) in ["A1", "A2", "A3", "A4"].into_iter().enumerate() {
            book.set_input(s, at(cell), &(i + 1).to_string()).unwrap();
        }
        (book, s)
    }

    /// Excel 16.114's results for LAMBDAs held by names, recursion
    /// included, and for calling a name with a function argument.
    #[test]
    fn names_hold_lambdas() {
        let (mut book, s) = numbers();
        book.define_name("AddOne", None, "LAMBDA(x,x+1)").unwrap();
        book.define_name("Twice", None, "LAMBDA(f,v,f(f(v)))")
            .unwrap();
        book.define_name("Fct", None, "LAMBDA(n,IF(n<=1,1,n*Fct(n-1)))")
            .unwrap();
        book.define_name("Apply", None, "LAMBDA(f,v,f(v))").unwrap();
        for (cell, formula, shown) in [
            ("C1", "=AddOne(41)", "42"),
            ("C2", "=SUM(AddOne(A1:A4))", "14"),
            ("C3", "=Twice(AddOne,5)", "7"),
            ("C4", "=AddOne", "#CALC!"),
            ("C5", "=Fct(5)", "120"),
            ("C6", "=Fct(10)", "3628800"),
            ("C7", "=Apply(AddOne,3)", "4"),
            ("C8", "=Apply(LAMBDA(q,q*q),3)", "9"),
            ("C9", "=Apply(SQRT,16)", "4"),
            ("C10", "=SUM(MAP(A1:A3,AddOne))", "9"),
            ("C11", "=Nope(1)", "#NAME?"),
            ("C12", "=Loop(1)", "#NUM!"),
        ] {
            book.set_input(s, at(cell), formula).unwrap();
            if formula != "=Loop(1)" {
                assert_eq!(show(&book, s, cell), shown, "{formula}");
            }
        }
        // Runaway recursion stops with #NUM!.
        book.define_name("Loop", None, "LAMBDA(n,Loop(n+1))")
            .unwrap();
        assert_eq!(show(&book, s, "C12"), "#NUM!");
        // Redefining a name recalculates its callers.
        book.define_name("AddOne", None, "LAMBDA(x,x+10)").unwrap();
        assert_eq!(show(&book, s, "C1"), "51");
        // AddOne(A1:A4) spills.
        book.set_input(s, at("D1"), "=AddOne(A1:A4)").unwrap();
        assert_eq!(show(&book, s, "D4"), "14");
    }

    #[test]
    fn opaque_names_are_kept_as_text_and_stand_for_ref() {
        let (mut book, s) = numbers();
        book.define_opaque_name("Elsewhere", None, "[1]Sheet1!$A$1")
            .unwrap();
        book.set_name_details("Elsewhere", None, true, Some("from another file"));
        let name = book
            .names()
            .iter()
            .find(|n| n.name() == "Elsewhere")
            .unwrap();
        assert!(name.is_opaque() && name.hidden());
        assert_eq!(name.comment(), Some("from another file"));
        assert_eq!(name.formula(), "[1]Sheet1!$A$1");
        book.set_input(s, at("B1"), "=Elsewhere").unwrap();
        assert_eq!(show(&book, s, "B1"), "#REF!");
        assert_eq!(book.name_target(s, "Elsewhere"), None);
        // Row edits and renames leave the text alone.
        book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(book.name_formula("Elsewhere", None), Some("[1]Sheet1!$A$1"));
        // Redefining keeps the flag and comment; a readable definition
        // makes the name usable again.
        book.define_name("Elsewhere", None, "Sheet1!$A$2").unwrap();
        let name = book
            .names()
            .iter()
            .find(|n| n.name() == "Elsewhere")
            .unwrap();
        assert!(!name.is_opaque() && name.hidden());
        assert_eq!(show(&book, s, "B2"), "1");
        assert!(book.define_opaque_name("1bad", None, "x").is_err());
    }

    #[test]
    fn names_stand_for_ranges_cells_and_formulas() {
        let (mut book, s) = numbers();
        book.define_name("Sales", None, "=Sheet1!$A$1:$A$4")
            .unwrap();
        book.define_name("Rate", None, "Sheet1!$A$2").unwrap();
        book.define_name("Double", None, "Rate*2").unwrap();
        book.set_input(s, at("B1"), "=SUM(Sales)").unwrap();
        book.set_input(s, at("B2"), "=rate*10").unwrap();
        book.set_input(s, at("B3"), "=Double+1").unwrap();
        book.set_input(s, at("B4"), "=Sales").unwrap();
        book.set_input(s, at("B5"), "=Missing").unwrap();
        assert_eq!(show(&book, s, "B1"), "10");
        assert_eq!(show(&book, s, "B2"), "20");
        assert_eq!(show(&book, s, "B3"), "5");
        assert_eq!(
            show(&book, s, "B4"),
            "#SPILL!",
            "the range spills, but B5 is in the way"
        );
        assert_eq!(show(&book, s, "B5"), "#NAME?");
        // The definition keeps how it was written, without the `=`.
        assert_eq!(book.name_formula("SALES", None), Some("Sheet1!$A$1:$A$4"));
    }

    #[test]
    fn a_name_can_stand_for_several_areas() {
        let (mut book, s) = numbers();
        let areas = "Sheet1!$A$1:$A$2,Sheet1!$A$4";
        book.define_name("Some", None, areas).unwrap();
        book.set_input(s, at("B1"), "=SUM(Some)").unwrap();
        assert_eq!(show(&book, s, "B1"), "7");
        book.edit_lines(s, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(
            book.name_formula("Some", None),
            Some("Sheet1!$A$2:$A$3,Sheet1!$A$5")
        );
        assert_eq!(show(&book, s, "B2"), "7");
        assert!(book.define_name("Bad", None, "A1)+(B1").is_err());
        assert!(book.define_name("Bad", None, "A1,").is_err());
    }

    #[test]
    fn formulas_using_names_recalculate() {
        let (mut book, s) = numbers();
        book.set_input(s, at("B1"), "=SUM(Sales)+Two").unwrap();
        assert_eq!(show(&book, s, "B1"), "#NAME?");

        // Defining the names later links formulas that already use them.
        book.define_name("Sales", None, "Sheet1!$A$1:$A$4").unwrap();
        book.define_name("Two", None, "Sheet1!$A$2").unwrap();
        assert_eq!(show(&book, s, "B1"), "12");
        book.set_input(s, at("A3"), "30").unwrap();
        assert_eq!(show(&book, s, "B1"), "39");

        // Redefining moves what the formula reads.
        let previous = book.define_name("Sales", None, "Sheet1!$A$1:$A$2").unwrap();
        assert_eq!(previous.as_deref(), Some("Sheet1!$A$1:$A$4"));
        assert_eq!(show(&book, s, "B1"), "5");
        book.set_input(s, at("A4"), "100").unwrap();
        assert_eq!(show(&book, s, "B1"), "5", "A4 is no longer read");
        book.set_input(s, at("A1"), "10").unwrap();
        assert_eq!(show(&book, s, "B1"), "14");

        assert_eq!(
            book.remove_name("sales", None).as_deref(),
            Some("Sheet1!$A$1:$A$2")
        );
        assert_eq!(show(&book, s, "B1"), "#NAME?");
        assert_eq!(book.remove_name("Sales", None), None);
    }

    #[test]
    fn names_through_names_track_the_cells_at_the_end() {
        let (mut book, s) = numbers();
        book.define_name("Base", None, "Sheet1!$A$1").unwrap();
        book.define_name("Twice", None, "Base*2").unwrap();
        book.set_input(s, at("B1"), "=Twice").unwrap();
        assert_eq!(show(&book, s, "B1"), "2");
        book.set_input(s, at("A1"), "21").unwrap();
        assert_eq!(show(&book, s, "B1"), "42");
        book.define_name("Base", None, "Sheet1!$A$4").unwrap();
        assert_eq!(show(&book, s, "B1"), "8");
    }

    #[test]
    fn names_that_refer_to_themselves_are_circular() {
        let (mut book, s) = numbers();
        book.define_name("Ping", None, "Pong+1").unwrap();
        book.define_name("Pong", None, "Ping+1").unwrap();
        book.set_input(s, at("B1"), "=Ping").unwrap();
        assert_eq!(show(&book, s, "B1"), "#CIRC!");
        book.define_name("Pong", None, "1").unwrap();
        assert_eq!(show(&book, s, "B1"), "2");
    }

    #[test]
    fn sheet_names_win_over_book_names_on_their_sheet() {
        let (mut book, first) = numbers();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.set_input(other, at("A1"), "100").unwrap();
        book.define_name("Pick", None, "Sheet1!$A$1").unwrap();
        book.define_name("Pick", Some(other), "Other!$A$1").unwrap();
        // Unqualified references read from the sheet of the formula.
        book.define_name("Here", None, "$A$1").unwrap();
        for sheet in [first, other] {
            book.set_input(sheet, at("C1"), "=Pick").unwrap();
            book.set_input(sheet, at("C2"), "=Here").unwrap();
        }
        assert_eq!(show(&book, first, "C1"), "1");
        assert_eq!(show(&book, other, "C1"), "100");
        assert_eq!(show(&book, first, "C2"), "1");
        assert_eq!(show(&book, other, "C2"), "100");
        book.set_input(other, at("A1"), "7").unwrap();
        assert_eq!(show(&book, other, "C1"), "7");
        assert_eq!(show(&book, other, "C2"), "7");

        book.remove_name("Pick", Some(other));
        assert_eq!(
            show(&book, other, "C1"),
            "1",
            "falls back to the book's name"
        );
    }

    #[test]
    fn names_lead_to_the_cells_they_stand_for() {
        let (mut book, first) = numbers();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
        book.define_name("Sales", None, "Sheet1!$A$1:$A$4").unwrap();
        book.define_name("Alias", None, "Sales").unwrap();
        book.define_name("Here", None, "B2").unwrap();
        book.define_name("Rate", None, "0.2").unwrap();
        book.define_name("Mine", Some(other), "Other!$C$3").unwrap();
        assert_eq!(
            book.name_target(other, "sales"),
            Some((first, range("A1", "A4")))
        );
        assert_eq!(
            book.name_target(other, "Alias"),
            Some((first, range("A1", "A4")))
        );
        assert_eq!(
            book.name_target(other, "Here"),
            Some((other, range("B2", "B2")))
        );
        assert_eq!(book.name_target(other, "Rate"), None);
        assert_eq!(book.name_target(first, "Mine"), None, "belongs to Other");
        assert_eq!(
            book.name_target(other, "Mine"),
            Some((other, range("C3", "C3")))
        );

        assert_eq!(book.name_for_range(first, range("A1", "A4")), Some("Sales"));
        assert_eq!(book.name_for_range(first, range("A1", "A3")), None);
        assert_eq!(book.name_for_range(other, range("C3", "C3")), Some("Mine"));
        assert_eq!(book.name_for_range(first, range("C3", "C3")), None);
        // A sheet's own name hides the book's name of the same spelling.
        book.define_name("Sales", Some(other), "Other!$A$1")
            .unwrap();
        assert_eq!(book.name_for_range(other, range("A1", "A4")), None);
        assert_eq!(book.name_for_range(other, range("A1", "A1")), Some("Sales"));
    }

    #[test]
    fn names_are_checked() {
        let mut book = Book::new();
        let define = |book: &mut Book, name: &str| book.define_name(name, None, "1").map(|_| ());
        for name in ["Sales", "_tax", "Q1.Total", "Größe", "XFE1", "Rate"] {
            assert_eq!(define(&mut book, name), Ok(()), "{name}");
        }
        for (name, error) in [
            ("", NameError::EmptyName),
            ("1st", NameError::InvalidStart('1')),
            ("my name", NameError::InvalidCharacter(' ')),
            ("a-b", NameError::InvalidCharacter('-')),
            ("A1", NameError::Reserved("A1".into())),
            ("r2c3", NameError::Reserved("r2c3".into())),
            ("True", NameError::Reserved("True".into())),
        ] {
            assert_eq!(define(&mut book, name), Err(error), "{name:?}");
        }
        assert_eq!(
            define(&mut book, &"n".repeat(256)),
            Err(NameError::NameTooLong)
        );
        assert!(matches!(
            book.define_name("Bad", None, "=SUM(1"),
            Err(NameError::Formula(_))
        ));
        assert_eq!(
            book.define_name("Gone", Some(SheetId(99)), "1"),
            Err(NameError::NoSuchSheet)
        );
    }

    #[test]
    fn definitions_follow_renamed_deleted_and_shifted_sheets() {
        let (mut book, first) = numbers();
        let data = book.add_sheet(Some("Data"), None).unwrap();
        book.set_input(data, at("A1"), "5").unwrap();
        book.set_input(data, at("A2"), "6").unwrap();
        book.define_name("Total", None, "Data!$A$1:$A$2").unwrap();
        book.define_name("Local", Some(data), "A1*2").unwrap();
        book.set_input(first, at("B1"), "=SUM(Total)").unwrap();
        assert_eq!(show(&book, first, "B1"), "11");

        book.rename_sheet(data, "Q1 Data").unwrap();
        assert_eq!(
            book.name_formula("Total", None),
            Some("'Q1 Data'!$A$1:$A$2")
        );
        assert_eq!(show(&book, first, "B1"), "11");

        // Inserting a row inside the range grows it; the moved formula still
        // reads the name.
        let undo = book
            .edit_lines(data, LineEdit::insert(Axis::Rows, 1, 1))
            .unwrap();
        assert_eq!(
            book.name_formula("Total", None),
            Some("'Q1 Data'!$A$1:$A$3")
        );
        book.set_input(data, at("A2"), "100").unwrap();
        assert_eq!(show(&book, first, "B1"), "111");
        book.set_input(data, at("A2"), "").unwrap();
        book.undo_lines(undo);
        assert_eq!(
            book.name_formula("Total", None),
            Some("'Q1 Data'!$A$1:$A$2")
        );
        assert_eq!(show(&book, first, "B1"), "11");

        // Rows moving under a formula that uses a name keep it linked.
        book.edit_lines(first, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(show(&book, first, "B2"), "11");
        book.set_input(data, at("A1"), "50").unwrap();
        assert_eq!(show(&book, first, "B2"), "56");

        book.remove_sheet(data).unwrap();
        assert_eq!(book.name_formula("Total", None), Some("#REF!"));
        assert_eq!(book.name_formula("Local", Some(data)), None);
        assert_eq!(show(&book, first, "B2"), "#REF!");
    }
}
