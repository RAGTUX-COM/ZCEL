//! What loading a file could not keep or did not understand, so the user
//! hears about it once instead of finding out after saving.

use std::collections::HashSet;
use std::fmt;

use crate::package::mend::OF_THE_PACKAGE;

/// Content zcel does not model. Loading reads past it, and saving into the
/// file it came from carries it through as it was, though it does not
/// follow edits (a chart stays where it was when rows are inserted). It
/// is not shown, and a save as CSV leaves it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Unsupported {
    Charts,
    Pictures,
    Shapes,
    /// Slicers, timelines, diagrams and the like: frames of a kind zcel
    /// does not draw.
    Objects,
    PivotTables,
    Sparklines,
    ExternalLinks,
    EmbeddedObjects,
    FormControls,
}

impl Unsupported {
    /// Whether saving into the file carries this content through: all of
    /// it now lives in parts zcel leaves alone or writes back.
    pub fn kept_on_save(self) -> bool {
        let _ = self;
        true
    }

    /// `count` of these, as a noun phrase: "2 charts".
    fn describe(self, count: usize) -> String {
        let plural = count != 1;
        let noun = |one: &str, many: &str| format!("{count} {}", if plural { many } else { one });
        match self {
            Self::Charts => noun("chart", "charts"),
            Self::Pictures => noun("picture", "pictures"),
            Self::Shapes => noun("shape", "shapes"),
            Self::Objects => noun("drawing object", "drawing objects"),
            Self::PivotTables => noun("pivot table", "pivot tables"),
            Self::Sparklines => noun("sparkline group", "sparkline groups"),
            Self::ExternalLinks => noun("link to another program", "links to other programs"),
            Self::EmbeddedObjects => noun("embedded object", "embedded objects"),
            Self::FormControls => noun("form control", "form controls"),
        }
    }
}

/// Items a reader did not understand, which are left out of the book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NotUnderstood {
    ConditionalRules,
    Validations,
    /// Defined names, such as those referring to other workbooks.
    Names,
    /// Merged ranges that overlap or are too large.
    Merges,
    /// AutoFilter conditions other than a list of values. The rows they
    /// hid stay hidden.
    Filters,
}

impl NotUnderstood {
    fn describe(self, count: usize) -> String {
        let plural = count != 1;
        let noun = |one: &str, many: &str| format!("{count} {}", if plural { many } else { one });
        match self {
            Self::ConditionalRules => noun(
                "conditional formatting rule",
                "conditional formatting rules",
            ),
            Self::Validations => noun("data validation rule", "data validation rules"),
            Self::Names => noun("defined name", "defined names"),
            Self::Merges => noun("merged range", "merged ranges"),
            Self::Filters => noun("filter condition", "filter conditions"),
        }
    }
}

/// One thing worth telling the user about a loaded file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Warning {
    /// `count` items of a kind zcel does not keep.
    Unsupported { what: Unsupported, count: usize },
    /// `count` items on `sheet` (or in the workbook) a reader left out.
    NotUnderstood {
        what: NotUnderstood,
        sheet: Option<String>,
        count: usize,
    },
    /// Formulas zcel cannot evaluate, kept with the values the file holds.
    KeptFormulas { count: usize },
    /// A sheet the file names in a way zcel does not accept.
    SheetRenamed { from: String, to: String },
    /// A part of the file could not be read at all, so what it holds is
    /// missing.
    Unreadable(&'static str),
    /// A part of the package, by its name, that could not be read at
    /// all, so what it holds is missing.
    PartUnreadable(String),
    /// A part of the package, by its name, that is damaged: what comes
    /// after the damage is missing.
    PartDamaged(String),
    /// A part of the package, by its name, whose text was not valid
    /// throughout: it was read with the bad characters replaced, and
    /// stays as it was in the file until something in it is changed.
    PartRepaired(String),
    /// Sheets, by name, whose cells were found by their order alone, since
    /// the part that says which are whose is damaged.
    SheetsByOrder(Vec<String>),
    /// Sheets, by name, whose cells are not in the file: they are empty.
    SheetsMissing(Vec<String>),
    /// Parts of the package that hold a sheet the workbook has no name for.
    SheetsUnnamed(Vec<String>),
    /// The hash over an encrypted file's content is not the content's, or
    /// is not there.
    Changed,
    /// The file carries digital signatures, which a save leaves out.
    Signed,
    /// A format zcel reads but does not write, by extension.
    ReadOnly(String),
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported { what, count } if what.kept_on_save() => write!(
                f,
                "{} {} kept in the file but not shown",
                what.describe(*count),
                are(*count)
            ),
            Self::Unsupported { what, count } => write!(
                f,
                "{} {} not kept, so saving drops {}",
                what.describe(*count),
                are(*count),
                if are(*count) == "is" {
                    "it"
                } else {
                    "them"
                }
            ),
            Self::NotUnderstood { what, sheet, count } => {
                write!(f, "{}", what.describe(*count))?;
                if let Some(sheet) = sheet {
                    write!(f, " on \u{201c}{sheet}\u{201d}")?;
                }
                write!(
                    f,
                    " {} not understood and left out",
                    if *count == 1 { "was" } else { "were" }
                )
            }
            Self::KeptFormulas { count } => write!(
                f,
                "{count} {} zcel cannot calculate {} saved in the file",
                if *count == 1 { "formula" } else { "formulas" },
                if *count == 1 {
                    "shows the value"
                } else {
                    "show the values"
                }
            ),
            Self::SheetRenamed { from, to } => {
                write!(
                    f,
                    "the sheet \u{201c}{from}\u{201d} was renamed to \u{201c}{to}\u{201d}"
                )
            }
            Self::Unreadable(what) => write!(f, "{what} could not be read"),
            Self::PartUnreadable(part) | Self::PartDamaged(part)
                if OF_THE_PACKAGE.contains(&&**part) =>
            {
                write!(
                    f,
                    "the part {part} of the file is damaged or missing, so what it says was \
                     worked out from the other parts"
                )
            }
            Self::PartUnreadable(part) => write!(
                f,
                "the part {part} of the file could not be read, so what it holds is missing"
            ),
            Self::PartDamaged(part) => write!(
                f,
                "the part {part} of the file is damaged, so what it holds after the damage is \
                 missing"
            ),
            Self::PartRepaired(part) => write!(
                f,
                "the part {part} of the file holds text that is not valid; \
                 it was read with the bad characters replaced"
            ),
            Self::SheetsByOrder(names) => write!(
                f,
                "which cells belong to {} was told by the order of the sheets alone, so check \
                 that each name has its own cells",
                sheets(names)
            ),
            Self::SheetsMissing(names) => write!(
                f,
                "the cells of {} are not in the file, so {} empty",
                sheets(names),
                if names.len() == 1 { "it is" } else { "they are" }
            ),
            Self::SheetsUnnamed(parts) => write!(
                f,
                "the file does not say which sheet {} {}, so {} not shown",
                if parts.len() == 1 { "the part" } else { "the parts" },
                match parts.len() {
                    1 => format!("{} is", few(parts)),
                    _ => format!("{} are", few(parts)),
                },
                if parts.len() == 1 { "it is" } else { "they are" }
            ),
            Self::Changed => f.write_str(
                "the file was damaged or changed after it was encrypted, so what it holds may not be what was saved",
            ),
            Self::Signed => f.write_str(
                "the file is digitally signed; zcel does not check the signatures, and saving \
                 removes them",
            ),
            Self::ReadOnly(ext) => write!(
                f,
                "the .{ext} format is read only in zcel; save as .xlsx to keep changes"
            ),
        }
    }
}

/// Sheets by name, in quotes.
fn sheets(names: &[String]) -> String {
    let quoted = |n: &String| format!("\u{201c}{n}\u{201d}");
    let some: Vec<String> = names.iter().take(MOST_NAMED + 1).map(quoted).collect();
    let one = names.len() == 1;
    let more = names.len().saturating_sub(some.len());
    format!(
        "the {} {}",
        if one { "sheet" } else { "sheets" },
        few_of(&some, more)
    )
}

/// How many of a long list a warning names.
const MOST_NAMED: usize = 5;

/// `names` as a list, the first few where there are many.
fn few(names: &[String]) -> String {
    let some = &names[..names.len().min(MOST_NAMED + 1)];
    few_of(some, names.len() - some.len())
}

fn few_of(names: &[String], more: usize) -> String {
    match names {
        [first @ .., _] if more > 0 => format!("{} and {} more", first.join(", "), more + 1),
        _ => join(names),
    }
}

/// "is" or "are" for a count.
fn are(count: usize) -> &'static str {
    if count == 1 { "is" } else { "are" }
}

/// Everything loading a file had to leave out or could not understand.
/// Empty for a file zcel holds in full.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadReport {
    warnings: Vec<Warning>,
}

impl LoadReport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.warnings.is_empty()
    }

    /// The warnings, unsupported content first, in the order found.
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    /// Notes `count` items of unsupported content. Nothing is noted for a
    /// count of zero.
    pub(crate) fn unsupported(&mut self, what: Unsupported, count: usize) {
        if count == 0 {
            return;
        }
        let found = self.warnings.iter_mut().find_map(|w| match w {
            Warning::Unsupported { what: w, count } if *w == what => Some(count),
            _ => None,
        });
        match found {
            Some(c) => *c += count,
            None => self.warnings.push(Warning::Unsupported { what, count }),
        }
    }

    /// Notes `count` items on `sheet` a reader left out.
    pub(crate) fn not_understood(
        &mut self,
        what: NotUnderstood,
        sheet: Option<&str>,
        count: usize,
    ) {
        if count == 0 {
            return;
        }
        let found = self.warnings.iter_mut().find_map(|w| match w {
            Warning::NotUnderstood {
                what: w,
                sheet: s,
                count,
            } if *w == what && s.as_deref() == sheet => Some(count),
            _ => None,
        });
        match found {
            Some(c) => *c += count,
            None => self.warnings.push(Warning::NotUnderstood {
                what,
                sheet: sheet.map(str::to_owned),
                count,
            }),
        }
    }

    pub(crate) fn kept_formulas(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        let found = self.warnings.iter_mut().find_map(|w| match w {
            Warning::KeptFormulas { count } => Some(count),
            _ => None,
        });
        match found {
            Some(c) => *c += count,
            None => self.warnings.push(Warning::KeptFormulas { count }),
        }
    }

    pub(crate) fn sheet_renamed(&mut self, from: &str, to: &str) {
        self.warnings.push(Warning::SheetRenamed {
            from: from.to_owned(),
            to: to.to_owned(),
        });
    }

    pub(crate) fn read_only(&mut self, extension: &str) {
        self.warnings.push(Warning::ReadOnly(extension.to_owned()));
    }

    pub(crate) fn changed(&mut self) {
        self.warnings.push(Warning::Changed);
    }

    pub(crate) fn signed(&mut self) {
        self.warnings.push(Warning::Signed);
        self.finish();
    }

    pub(crate) fn unreadable(&mut self, what: &'static str) {
        let warning = Warning::Unreadable(what);
        if !self.warnings.contains(&warning) {
            self.warnings.push(warning);
        }
    }

    /// Notes each of `parts` as `kind`, once. A file can have very many.
    pub(crate) fn parts(&mut self, kind: fn(String) -> Warning, parts: Vec<String>) {
        let same = std::mem::discriminant(&kind(String::new()));
        let mut noted: HashSet<String> = (self.warnings.iter())
            .filter(|w| std::mem::discriminant(*w) == same)
            .filter_map(|w| w.part().map(str::to_owned))
            .collect();
        for part in parts {
            if noted.insert(part.clone()) {
                self.warnings.push(kind(part));
            }
        }
    }

    /// Notes what was found of the sheets of a file whose list of parts is
    /// damaged; nothing for an empty list.
    pub(crate) fn sheets(&mut self, what: fn(Vec<String>) -> Warning, names: Vec<String>) {
        if !names.is_empty() {
            self.warnings.push(what(names));
        }
    }

    /// Puts unsupported content first, then what was not understood, then
    /// the rest, each group in the order found.
    pub(crate) fn finish(&mut self) {
        self.warnings.sort_by_key(|w| match w {
            Warning::Unsupported { .. } => 0,
            Warning::NotUnderstood { .. } => 1,
            Warning::KeptFormulas { .. } => 2,
            Warning::SheetRenamed { .. } => 3,
            Warning::Unreadable(_)
            | Warning::PartUnreadable(_)
            | Warning::PartDamaged(_)
            | Warning::PartRepaired(_)
            | Warning::SheetsByOrder(_)
            | Warning::SheetsMissing(_)
            | Warning::SheetsUnnamed(_) => 4,
            Warning::Changed => 5,
            Warning::Signed => 6,
            Warning::ReadOnly(_) => 7,
        });
    }

    /// The report as a few sentences for a status line: unsupported
    /// content together, items not understood together (summed over
    /// sheets), then the rest. `None` when there is nothing to say.
    pub fn summary(&self) -> Option<String> {
        if self.warnings.is_empty() {
            return None;
        }
        let mut sentences = Vec::new();

        // Content zcel does not model: what a save carries through, then
        // what it drops.
        for kept in [true, false] {
            let unsupported: Vec<String> = self
                .warnings
                .iter()
                .filter_map(|w| match w {
                    Warning::Unsupported { what, count } if what.kept_on_save() == kept => {
                        Some(what.describe(*count))
                    }
                    _ => None,
                })
                .collect();
            if unsupported.is_empty() {
                continue;
            }
            let plural = unsupported.len() > 1
                || self.warnings.iter().any(|w| {
                    matches!(w, Warning::Unsupported { what, count }
                        if what.kept_on_save() == kept && are(*count) == "are")
                });
            let (verb, object) = if plural {
                ("are", "them")
            } else {
                ("is", "it")
            };
            sentences.push(if kept {
                format!(
                    "{} {verb} kept in the file but not shown.",
                    join(&unsupported)
                )
            } else {
                format!(
                    "{} {verb} not kept, so saving drops {object}.",
                    join(&unsupported)
                )
            });
        }

        // Summed over sheets, in the order kinds first appear.
        let mut kinds: Vec<(NotUnderstood, usize)> = Vec::new();
        for w in &self.warnings {
            if let Warning::NotUnderstood { what, count, .. } = w {
                match kinds.iter_mut().find(|(k, _)| k == what) {
                    Some((_, c)) => *c += count,
                    None => kinds.push((*what, *count)),
                }
            }
        }
        if !kinds.is_empty() {
            let total: usize = kinds.iter().map(|(_, c)| c).sum();
            let parts: Vec<String> = kinds.iter().map(|(k, c)| k.describe(*c)).collect();
            sentences.push(format!(
                "{} {} not understood and left out.",
                join(&parts),
                if total == 1 { "was" } else { "were" }
            ));
        }

        let mut named = 0;
        let mut more = 0;
        for w in &self.warnings {
            // Of many damaged parts some examples do.
            if w.part().is_some_and(|name| !OF_THE_PACKAGE.contains(&name)) {
                named += 1;
                if named > MOST_NAMED {
                    more += 1;
                    continue;
                }
            }
            match w {
                Warning::Unsupported { .. } | Warning::NotUnderstood { .. } => {}
                other => {
                    let mut text = other.to_string();
                    if let Some(first) = text.get(..1) {
                        let upper = first.to_uppercase();
                        text.replace_range(..1, &upper);
                    }
                    text.push('.');
                    sentences.push(text);
                }
            }
        }
        match more {
            0 => {}
            1 => sentences.push("1 more part of the file is damaged.".to_owned()),
            _ => sentences.push(format!("{more} more parts of the file are damaged.")),
        }
        Some(sentences.join(" "))
    }
}

impl Warning {
    /// The part of the file this says is damaged.
    fn part(&self) -> Option<&str> {
        match self {
            Self::PartUnreadable(name) | Self::PartDamaged(name) | Self::PartRepaired(name) => {
                Some(name)
            }
            _ => None,
        }
    }
}

/// "a", "a and b", "a, b and c".
fn join(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A notice names some of the parts of a file that is damaged all over,
    /// and always those the others were found without.
    #[test]
    fn of_many_damaged_parts_some_are_named() {
        let mut report = LoadReport::new();
        let part = |n: usize| format!("xl/worksheets/sheet{n}.xml");
        report.parts(Warning::PartDamaged, (0..50_000).map(part).collect());
        report.parts(Warning::PartDamaged, vec![part(7)]);
        report.parts(Warning::PartUnreadable, vec!["_rels/.rels".to_owned()]);
        assert_eq!(report.warnings().len(), 50_001);
        let said = report.summary().unwrap();
        assert_eq!(said.matches("is damaged, so what it holds").count(), 5);
        assert!(
            said.ends_with(
                " The part _rels/.rels of the file is damaged or missing, so what it says was \
                 worked out from the other parts. 49995 more parts of the file are damaged."
            ),
            "{said}"
        );
        let mut report = LoadReport::new();
        report.sheets(Warning::SheetsMissing, (0..9_000).map(part).collect());
        assert!(report.summary().unwrap().len() < 500);
    }

    #[test]
    fn warnings_read_as_sentences() {
        let mut report = LoadReport::new();
        assert_eq!(report.summary(), None);
        report.kept_formulas(12);
        report.not_understood(NotUnderstood::ConditionalRules, Some("Budget"), 3);
        report.not_understood(NotUnderstood::ConditionalRules, Some("Data"), 1);
        report.not_understood(NotUnderstood::Names, None, 1);
        report.unsupported(Unsupported::Charts, 2);
        report.unsupported(Unsupported::Shapes, 0);
        report.unsupported(Unsupported::Shapes, 1);
        report.unreadable("column widths and styles");
        report.unreadable("column widths and styles");
        report.finish();
        assert_eq!(
            report.summary().as_deref(),
            Some(
                "2 charts and 1 shape are kept in the file but not shown. \
                 4 conditional formatting rules and 1 defined name were not understood and left out. \
                 12 formulas zcel cannot calculate show the values saved in the file. \
                 Column widths and styles could not be read."
            )
        );
        let texts: Vec<String> = report.warnings().iter().map(ToString::to_string).collect();
        assert_eq!(
            texts,
            [
                "2 charts are kept in the file but not shown",
                "1 shape is kept in the file but not shown",
                "3 conditional formatting rules on \u{201c}Budget\u{201d} were not understood and left out",
                "1 conditional formatting rule on \u{201c}Data\u{201d} was not understood and left out",
                "1 defined name was not understood and left out",
                "12 formulas zcel cannot calculate show the values saved in the file",
                "column widths and styles could not be read",
            ]
        );

        let mut one = LoadReport::new();
        one.unsupported(Unsupported::PivotTables, 1);
        one.kept_formulas(1);
        one.sheet_renamed("Bad:Name", "Sheet3");
        assert_eq!(
            one.summary().as_deref(),
            Some(
                "1 pivot table is kept in the file but not shown. \
                 1 formula zcel cannot calculate shows the value saved in the file. \
                 The sheet \u{201c}Bad:Name\u{201d} was renamed to \u{201c}Sheet3\u{201d}."
            )
        );
    }
}
