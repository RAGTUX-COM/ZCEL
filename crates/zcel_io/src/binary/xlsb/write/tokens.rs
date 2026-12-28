//! Formulas as the tokens .xlsb has for them ([MS-XLSB] 2.5.97), from the
//! text an .xlsx file has: the way back from `formula.rs`.
//!
//! The tokens stand in reverse Polish order, and each that gives a value
//! says which kind is wanted there: a reference, one value or many
//! (`classes.rs`). Excel works with what they say, so an area where one
//! value is wanted gives the cell beside the formula, and the same area
//! as an array gives all its cells.

use std::collections::HashMap;

use zcel_core::formula::StructuredRef;
use zcel_core::{MAX_COLS, MAX_ROWS};

use super::super::super::functions::function_number;
use super::classes::{Class, Takes};

/// The tokens of a formula, and the arrays in it, which follow them.
#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::binary) struct Tokens {
    pub tokens: Vec<u8>,
    pub arrays: Vec<u8>,
}

impl Tokens {
    /// Both after their sizes, as every record has them.
    pub(in crate::binary) fn put(&self, out: &mut Vec<u8>) {
        for part in [&self.tokens, &self.arrays] {
            out.extend((part.len() as u32).to_le_bytes());
            out.extend(part);
        }
    }
}

/// Another workbook formulas refer to.
#[derive(Debug, Default)]
pub(in crate::binary) struct OtherBook {
    pub sheets: Vec<String>,
    pub names: Vec<String>,
    /// It is no workbook, and formulas that refer to it are left out.
    pub gone: bool,
}

#[derive(Debug)]
pub(in crate::binary) struct Table {
    pub id: u32,
    /// The place of its sheet.
    pub sheet: usize,
    pub columns: Vec<String>,
}

/// A name formulas refer to by its number.
#[derive(Debug)]
pub(in crate::binary) struct Known {
    pub name: String,
    /// The place of the sheet it belongs to.
    pub sheet: Option<usize>,
    /// Not in the workbook's list: what a formula uses that has no number
    /// of its own.
    pub added: bool,
}

/// What the formulas of a PivotTable name: the fields of its cache, or the
/// items of them.
#[derive(Debug, Default)]
pub(in crate::binary) struct PivotNames {
    /// The fields' names.
    pub fields: Vec<String>,
    /// For the formula of an item, what the items of each field are called
    /// and the field it is an item of.
    pub items: Option<(Vec<Vec<Option<String>>>, usize)>,
    /// What the formula at hand names, in the order of its tokens.
    pub found: Vec<PivotName>,
    /// How many bytes of names were gone through to find those named.
    pub looked: usize,
}

/// Most bytes of names gone through for the formulas of one cache: a file
/// can have thousands of names in a formula and of fields to find them
/// among.
const MAX_LOOKED: usize = 64 << 20;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::binary) enum PivotName {
    Field(usize),
    Item {
        field: usize,
        /// 0 for its place in the cache, 1 for that among the items shown,
        /// 3 for how far it is from the item with the formula.
        kind: u8,
        place: i32,
    },
}

impl PivotNames {
    /// Counts what one more name is looked for among; `None` when that is
    /// more than any workbook asks for.
    fn look(&mut self) -> Option<()> {
        let items = self.items.iter().flat_map(|(lists, _)| lists.iter());
        let items: usize = items
            .flatten()
            .map(|item| 1 + item.as_ref().map_or(0, String::len))
            .sum();
        let fields: usize = self.fields.iter().map(|name| 1 + name.len()).sum();
        self.looked = self.looked.saturating_add(items).saturating_add(fields);
        (self.looked <= MAX_LOOKED).then_some(())
    }

    fn field(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        self.fields.iter().position(|f| f.to_lowercase() == name)
    }

    fn item(&self, field: usize, name: &str) -> Option<PivotName> {
        let name = name.to_lowercase();
        let items = self.items.as_ref()?.0.get(field)?;
        let same = |item: &Option<String>| item.as_ref().is_some_and(|i| i.to_lowercase() == name);
        Some(PivotName::Item {
            field,
            kind: 0,
            place: i32::try_from(items.iter().position(same)?).ok()?,
        })
    }
}

/// What formulas refer to by number, some of it only known from them.
#[derive(Debug, Default)]
pub(in crate::binary) struct Links {
    pub sheets: Vec<String>,
    pub books: Vec<OtherBook>,
    /// By name in lower case.
    pub tables: HashMap<String, Table>,
    pub names: Vec<Known>,
    /// Places in `names`, by sheet and name in lower case.
    places: HashMap<(Option<usize>, String), usize>,
    /// The runs of sheets references go to: the book, 0 for this one, and
    /// its first and last sheet.
    pub runs: Vec<(u32, i32, i32)>,
    /// Formulas are a PivotTable's, which name its fields and items and
    /// refer to nothing else.
    pub pivot: Option<PivotNames>,
    classes: HashMap<String, (Option<u16>, Class)>,
}

/// Where a formula is.
#[derive(Debug, Clone, Copy)]
pub(in crate::binary) enum Place {
    /// In a cell.
    Cell { sheet: usize, at: (u32, u32) },
    /// In a cell or cells, as an array formula.
    Array { sheet: usize, at: (u32, u32) },
    /// In a conditional format of cells, the first of them at `at`.
    Look { sheet: usize, at: (u32, u32) },
    /// In a rule for what cells may hold, the first of them at `at`.
    Rule { sheet: usize, at: (u32, u32) },
    /// Cells a rule or a sparkline takes its values from.
    List { sheet: usize, at: (u32, u32) },
    /// The formula of a name, of a sheet or the whole book.
    Name { sheet: Option<usize> },
}

/// The kind of value a token gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Reference,
    Value,
    Array,
}

/// What is wanted of an operand: a reference as it is, if it is one, and
/// the kind of value otherwise.
#[derive(Debug, Clone, Copy)]
struct Wanted {
    reference: bool,
    value: Kind,
    /// The kind of an array written out.
    written: Kind,
}

impl Wanted {
    fn of_reference(self) -> Kind {
        if self.reference {
            Kind::Reference
        } else {
            self.value
        }
    }
}

/// Spaces and line breaks: whether they are breaks, and how many.
type Spaces = Vec<(bool, u8)>;

#[derive(Debug)]
struct Node {
    /// What stands before its first token.
    before: Spaces,
    what: What,
}

#[derive(Debug)]
enum What {
    /// A token that is the same wherever it stands.
    Constant(Vec<u8>),
    /// One that refers to cells, or to a name of them, with what follows
    /// it.
    Reference(u8, Vec<u8>),
    /// Cells of a table: which, and the rest of the token.
    Table(u16, Vec<u8>),
    /// An array constant.
    Array(Vec<u8>),
    /// Values joined by operators of one rank, from left to right.
    Joined(Box<Node>, Vec<(u8, Spaces, Node)>),
    /// The same of references: `:`, a space and `,`.
    Range(Box<Node>, Vec<(u8, Spaces, Node)>),
    Sign(u8, Box<Node>),
    Percent(Box<Node>, Spaces),
    Group(Box<Node>, Spaces),
    /// A function with a number of its own.
    Function(u16, Class, String, Vec<Node>, Spaces),
    /// What the first argument names or gives, called with the others.
    Call(Class, Gives, Vec<Node>, Spaces),
}

/// How deep a formula may nest; Excel's own limit is 64 functions.
const MOST_DEPTH: usize = 200;

/// The functions Excel works out again each time.
const VOLATILE: [&str; 12] = [
    "CELL",
    "FORMULATEXT",
    "INDIRECT",
    "INFO",
    "NOW",
    "OFFSET",
    "RAND",
    "RANDARRAY",
    "RANDBETWEEN",
    "SHEET",
    "SHEETS",
    "TODAY",
];

/// What a function gives.
#[derive(Debug, Clone, Copy)]
enum Gives {
    /// A reference, when it can.
    Reference,
    /// The same, and many values otherwise.
    ReferenceOrArray,
    Value,
    /// Many values, as an array written out.
    Array,
    /// A function: one, whatever is wanted.
    Function,
}

impl Gives {
    fn of(name: &str) -> Self {
        match name {
            "IF" | "CHOOSE" | "INDEX" | "OFFSET" | "INDIRECT" | "LET" | "SINGLE" => Self::Reference,
            "XLOOKUP" | "IFS" | "SWITCH" | "TAKE" | "DROP" | "ANCHORARRAY" | "TRIMRANGE" => {
                Self::ReferenceOrArray
            }
            "BYCOL" | "BYROW" | "CHOOSECOLS" | "CHOOSEROWS" | "EXPAND" | "FILTER" | "FREQUENCY"
            | "GROUPBY" | "GROWTH" | "HSTACK" | "LINEST" | "LOGEST" | "MAKEARRAY" | "MAP"
            | "MINVERSE" | "MMULT" | "MODE.MULT" | "MUNIT" | "PIVOTBY" | "RANDARRAY"
            | "REGEXEXTRACT" | "SCAN" | "SEQUENCE" | "SORT" | "SORTBY" | "STOCKHISTORY"
            | "TEXTSPLIT" | "TOCOL" | "TOROW" | "TRANSPOSE" | "TREND" | "UNIQUE" | "VSTACK"
            | "WRAPCOLS" | "WRAPROWS" => Self::Array,
            "LAMBDA" => Self::Function,
            _ => Self::Value,
        }
    }

    fn kind(self, wanted: Wanted) -> Kind {
        match self {
            Self::ReferenceOrArray if !wanted.reference => wanted.written,
            Self::Reference | Self::ReferenceOrArray => wanted.of_reference(),
            Self::Value => wanted.value,
            Self::Array => wanted.written,
            Self::Function => Kind::Value,
        }
    }
}

impl Links {
    /// Adds a name of the workbook's own list.
    pub(in crate::binary) fn add_name(&mut self, name: &str, sheet: Option<usize>) {
        self.put_name(name, sheet, false);
    }

    fn put_name(&mut self, name: &str, sheet: Option<usize>, added: bool) -> usize {
        self.names.push(Known {
            name: name.to_owned(),
            sheet,
            added,
        });
        let place = self.names.len() - 1;
        self.places
            .entry((sheet, name.to_lowercase()))
            .or_insert(place);
        place
    }

    /// The place of the name a formula on `sheet` says as `name`. One the
    /// workbook does not have is added to be there, as Excel does.
    pub(in crate::binary) fn name(&mut self, name: &str, sheet: Option<usize>) -> usize {
        let lower = name.to_lowercase();
        let own = sheet.and_then(|s| self.places.get(&(Some(s), lower.clone())));
        match own.or_else(|| self.places.get(&(None, lower))) {
            Some(place) => *place,
            None => self.put_name(name, None, true),
        }
    }

    /// The number of a run of sheets.
    pub(in crate::binary) fn run(&mut self, run: (u32, i32, i32)) -> u16 {
        let place = self.runs.iter().position(|r| *r == run);
        let place = place.unwrap_or_else(|| {
            self.runs.push(run);
            self.runs.len() - 1
        });
        u16::try_from(place).unwrap_or(u16::MAX)
    }

    fn sheet(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        self.sheets.iter().position(|s| s.to_lowercase() == name)
    }

    fn class(&mut self, name: &str) -> (Option<u16>, Class) {
        if let Some(found) = self.classes.get(name) {
            return *found;
        }
        let own = name.strip_prefix("_xlfn.").unwrap_or(name);
        let own = own.strip_prefix("_xlws.").unwrap_or(own);
        let number = function_number(name);
        let found = (number, Class::of(own));
        self.classes.insert(name.to_owned(), found);
        found
    }

    /// The tokens of the formula `text`, without its `=`; `None` for one
    /// the format has no tokens for.
    pub(in crate::binary) fn compile(&mut self, text: &str, place: Place) -> Option<Tokens> {
        let (sheet, at) = match place {
            Place::Cell { sheet, at }
            | Place::Array { sheet, at }
            | Place::Look { sheet, at }
            | Place::Rule { sheet, at }
            | Place::List { sheet, at } => (Some(sheet), at),
            Place::Name { sheet } => (sheet, (0, 0)),
        };
        let mut parser = Parser {
            links: self,
            rest: text.trim_end(),
            sheet,
            at,
            relative: matches!(
                place,
                Place::Look { .. } | Place::Rule { .. } | Place::List { .. }
            ),
            depth: 0,
            volatile: false,
        };
        // Several areas of a name need no parentheses around them.
        let areas = matches!(place, Place::Name { .. } | Place::List { .. });
        let node = parser.expression(areas)?;
        parser.spaces();
        if !parser.rest.is_empty() {
            return None;
        }
        let volatile = parser.volatile;
        let named = matches!(place, Place::Name { .. });
        // Conditional formats are worked out as array formulas, and refused
        // with the tokens of others.
        let many = named || matches!(place, Place::Array { .. } | Place::Look { .. });
        let function = matches!(node.what, What::Function(..) | What::Call(..));
        let mut writer = Writer {
            many,
            arrays: Vec::new(),
        };
        let wanted = Wanted {
            reference: named || matches!(place, Place::List { .. }),
            value: if named && !function {
                Kind::Array
            } else {
                Kind::Value
            },
            written: Kind::Value,
        };
        let mut tokens = Vec::new();
        if volatile {
            tokens.extend([0x19, 0x01, 0, 0]);
        }
        writer.node(&node, wanted, false, &mut tokens);
        Some(Tokens {
            tokens,
            arrays: writer.arrays,
        })
    }
}

struct Parser<'a> {
    links: &'a mut Links,
    rest: &'a str,
    sheet: Option<usize>,
    at: (u32, u32),
    /// References that move are said by how far they are from `at`.
    relative: bool,
    depth: usize,
    volatile: bool,
}

/// The operators on values, those that bind least first.
const RANKS: [&[(&str, u8)]; 5] = [
    &[
        ("<=", 0x0A),
        ("<>", 0x0E),
        (">=", 0x0C),
        ("<", 0x09),
        ("=", 0x0B),
        (">", 0x0D),
    ],
    &[("&", 0x08)],
    &[("+", 0x03), ("-", 0x04)],
    &[("*", 0x05), ("/", 0x06)],
    &[("^", 0x07)],
];

impl<'a> Parser<'a> {
    fn eat(&mut self, text: &str) -> bool {
        match self.rest.strip_prefix(text) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn spaces(&mut self) -> Spaces {
        let mut out: Spaces = Vec::new();
        while let Some(c) = self.rest.chars().next().filter(|c| c.is_whitespace()) {
            self.rest = &self.rest[c.len_utf8()..];
            let line = c == '\n';
            if c == '\r' {
                continue;
            }
            match out.last_mut() {
                Some((kind, count)) if *kind == line && *count < u8::MAX => *count += 1,
                _ => out.push((line, 1)),
            }
        }
        out
    }

    /// An expression; in parentheses of its own (`group`) commas join
    /// references.
    fn expression(&mut self, group: bool) -> Option<Node> {
        self.depth += 1;
        let node = (self.depth < MOST_DEPTH)
            .then(|| self.joined(0, group))
            .flatten();
        self.depth -= 1;
        node
    }

    fn joined(&mut self, rank: usize, group: bool) -> Option<Node> {
        let Some(operators) = RANKS.get(rank) else {
            return self.signed(group);
        };
        let first = self.joined(rank + 1, group)?;
        let mut more = Vec::new();
        loop {
            let start = self.rest;
            let spaces = self.spaces();
            let Some((_, token)) = operators.iter().find(|(o, _)| self.rest.starts_with(o)) else {
                self.rest = start;
                break;
            };
            self.rest = &self.rest[operators.iter().find(|(_, t)| t == token)?.0.len()..];
            more.push((*token, spaces, self.joined(rank + 1, group)?));
        }
        Some(if more.is_empty() {
            first
        } else {
            Node {
                before: Vec::new(),
                what: What::Joined(Box::new(first), more),
            }
        })
    }

    fn signed(&mut self, group: bool) -> Option<Node> {
        let start = self.rest;
        let before = self.spaces();
        // A number that is less than nothing is one, unless it is a power's.
        if self.rest.starts_with('-')
            && self.rest[1..].starts_with(|c: char| c.is_ascii_digit() || c == '.')
        {
            let size = 1 + number_size(&self.rest[1..]);
            if let Ok(value) = self.rest[..size].parse::<f64>() {
                self.rest = &self.rest[size..];
                let mut out = vec![0x1F];
                out.extend(value.to_le_bytes());
                let node = Node {
                    before,
                    what: What::Constant(out),
                };
                return self.percent(node);
            }
        }
        for (sign, token) in [("-", 0x13), ("+", 0x12)] {
            if self.eat(sign) {
                self.depth += 1;
                let node = (self.depth < MOST_DEPTH)
                    .then(|| self.signed(group))
                    .flatten();
                self.depth -= 1;
                return Some(Node {
                    before,
                    what: What::Sign(token, Box::new(node?)),
                });
            }
        }
        self.rest = start;
        let node = self.range(group)?;
        self.percent(node)
    }

    /// `node` with the percent signs after it.
    fn percent(&mut self, mut node: Node) -> Option<Node> {
        // Each is a level, as signs before it are.
        for _ in self.depth..MOST_DEPTH {
            let start = self.rest;
            let spaces = self.spaces();
            if !self.eat("%") {
                self.rest = start;
                return Some(node);
            }
            node = Node {
                before: Vec::new(),
                what: What::Percent(Box::new(node), spaces),
            };
        }
        None
    }

    /// References joined, `:` first, then what two share, then `,`.
    fn range(&mut self, group: bool) -> Option<Node> {
        let first = self.shared()?;
        let mut more = Vec::new();
        loop {
            let start = self.rest;
            let spaces = self.spaces();
            if !group || self.links.pivot.is_some() || !self.eat(",") {
                self.rest = start;
                break;
            }
            more.push((0x10, spaces, self.shared()?));
        }
        Some(range(first, more))
    }

    fn shared(&mut self) -> Option<Node> {
        let first = self.run()?;
        let mut more = Vec::new();
        loop {
            let start = self.rest;
            let mut spaces = self.spaces();
            let joins = !spaces.is_empty()
                && self.links.pivot.is_none()
                && self.rest.starts_with(|c: char| {
                    c.is_alphanumeric() || matches!(c, '$' | '\'' | '(' | '_' | '\\' | '[' | '#')
                });
            if !joins {
                self.rest = start;
                break;
            }
            // One of them is the operator.
            if let Some(at) = spaces.iter().position(|(line, _)| !line) {
                spaces[at].1 -= 1;
                if spaces[at].1 == 0 {
                    spaces.remove(at);
                }
            }
            more.push((0x0F, spaces, self.run()?));
        }
        Some(range(first, more))
    }

    fn run(&mut self) -> Option<Node> {
        let first = self.operand()?;
        let mut more = Vec::new();
        loop {
            let start = self.rest;
            let spaces = self.spaces();
            if self.links.pivot.is_some() || !self.eat(":") {
                self.rest = start;
                break;
            }
            more.push((0x11, spaces, self.operand()?));
        }
        Some(range(first, more))
    }

    fn operand(&mut self) -> Option<Node> {
        let before = self.spaces();
        let mut what = self.one()?;
        // What a call gives, called again.
        while matches!(what, What::Call(..)) && self.rest.starts_with('(') {
            self.rest = &self.rest[1..];
            let callee = Node {
                before: Vec::new(),
                what,
            };
            let (mut arguments, closing) = self.arguments()?;
            arguments.insert(0, callee);
            what = What::Call(Class::of(""), Gives::Reference, arguments, closing);
        }
        Some(Node { before, what })
    }

    fn one(&mut self) -> Option<What> {
        let c = self.rest.chars().next()?;
        if self.eat("(") {
            let inside = self.expression(true)?;
            let closing = self.spaces();
            return self
                .eat(")")
                .then(|| What::Group(Box::new(inside), closing));
        }
        let pivot = self.links.pivot.is_some();
        if !pivot && self.eat("{") {
            return self.array();
        }
        if c == '"' {
            let text = self.text()?;
            let units: Vec<u16> = text.encode_utf16().collect();
            let mut out = vec![0x17];
            out.extend(u16::try_from(units.len()).ok()?.to_le_bytes());
            out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
            return Some(What::Constant(out));
        }
        if !pivot && let Some(reference) = self.reference()? {
            return Some(reference);
        }
        if c == '#' {
            return Some(What::Constant(vec![0x1C, self.error()?]));
        }
        if c.is_ascii_digit() || c == '.' {
            let size = number_size(self.rest);
            let (text, rest) = self.rest.split_at(size);
            self.rest = rest;
            if text.bytes().all(|b| b.is_ascii_digit())
                && let Ok(n) = text.parse::<u16>()
            {
                let [a, b] = n.to_le_bytes();
                return Some(What::Constant(vec![0x1E, a, b]));
            }
            let value: f64 = text.parse().ok()?;
            let mut out = vec![0x1F];
            out.extend(value.to_le_bytes());
            return Some(What::Constant(out));
        }
        if pivot {
            return self.pivot_name();
        }
        let size = word_size(self.rest);
        if size == 0 {
            return None;
        }
        let (word, rest) = self.rest.split_at(size);
        self.rest = rest;
        if self.eat("(") {
            return self.function(word);
        }
        if self.rest.starts_with('[') {
            return self.table(word);
        }
        for (name, value) in [("TRUE", 1), ("FALSE", 0)] {
            if word.eq_ignore_ascii_case(name) {
                return Some(What::Constant(vec![0x1D, value]));
            }
        }
        Some(self.named(word))
    }

    /// A function, `TRUE` or `FALSE`, or a field or an item of a PivotTable,
    /// in quotes unless its name is plain.
    fn pivot_name(&mut self) -> Option<What> {
        self.links.pivot.as_mut()?.look()?;
        let word = if self.rest.starts_with('\'') {
            self.quoted()?
        } else {
            let size = word_size(self.rest);
            let (word, rest) = self.rest.split_at(size);
            if let Some(rest) = rest.strip_prefix('(') {
                self.rest = rest;
                return self.function(word);
            }
            // A field zcel was given may have spaces in it without quotes.
            let longer = self.links.pivot.as_ref()?.fields.iter().filter(|name| {
                let next = self.rest.get(name.len()..);
                let begins = |c: char| c.is_alphanumeric() || c == '_';
                self.rest
                    .get(..name.len())
                    .is_some_and(|text| text.to_lowercase() == name.to_lowercase())
                    && next.is_some_and(|next| !next.starts_with(begins))
            });
            let size = longer.map(String::len).max().unwrap_or(0).max(size);
            let (word, rest) = self.rest.split_at(size);
            self.rest = rest;
            for (name, value) in [("TRUE", 1), ("FALSE", 0)] {
                if word.eq_ignore_ascii_case(name) && !rest.starts_with('[') {
                    return Some(What::Constant(vec![0x1D, value]));
                }
            }
            word.to_owned()
        };
        let names = self.links.pivot.as_ref()?;
        let found = if self.rest.starts_with('[') {
            let field = names.field(&word)?;
            self.pivot_item(field)?
        } else if let Some((_, own)) = names.items {
            names.item(own, &word)?
        } else {
            PivotName::Field(names.field(&word)?)
        };
        let all = &mut self.links.pivot.as_mut()?.found;
        let place = all.iter().position(|f| *f == found).unwrap_or(all.len());
        if place == all.len() {
            all.push(found);
        }
        let mut out = vec![0x18, 0x1D];
        out.extend(u32::try_from(place).ok()?.to_le_bytes());
        Some(What::Constant(out))
    }

    /// The item of `field` in the brackets that are next: a name, or its
    /// place, with a sign when it counts from the item with the formula.
    fn pivot_item(&mut self, field: usize) -> Option<PivotName> {
        self.rest = &self.rest[1..];
        let names = self.links.pivot.as_ref()?;
        names.items.as_ref()?;
        if self.rest.starts_with('\'') {
            let name = self.quoted()?;
            let found = self.links.pivot.as_ref()?.item(field, &name)?;
            return self.eat("]").then_some(found);
        }
        let end = self.rest.find(']')?;
        let text = &self.rest[..end];
        let found = match text.parse::<i32>() {
            Ok(place) if text.starts_with(['+', '-']) => PivotName::Item {
                field,
                kind: 3,
                place,
            },
            Ok(place) => PivotName::Item {
                field,
                kind: 1,
                place: place.checked_sub(1).filter(|p| *p >= 0)?,
            },
            Err(_) => names.item(field, text)?,
        };
        self.rest = &self.rest[end + 1..];
        Some(found)
    }

    /// The name in the quotes that are next, which are doubled in it.
    fn quoted(&mut self) -> Option<String> {
        let mut end = 1;
        loop {
            end += self.rest[end..].find('\'')? + 1;
            if !self.rest[end..].starts_with('\'') {
                break;
            }
            end += 1;
        }
        let name = self.rest[1..end - 1].replace("''", "'");
        self.rest = &self.rest[end..];
        Some(name)
    }

    fn named(&mut self, word: &str) -> What {
        let place = self.links.name(word, self.sheet) as u32 + 1;
        What::Reference(0x23, place.to_le_bytes().to_vec())
    }

    /// The arguments up to the closing parenthesis, and what is before it.
    fn arguments(&mut self) -> Option<(Vec<Node>, Spaces)> {
        let mut out = Vec::new();
        let start = self.rest;
        let spaces = self.spaces();
        if self.eat(")") {
            return Some((out, spaces));
        }
        self.rest = start;
        loop {
            let start = self.rest;
            let before = self.spaces();
            if self.rest.starts_with([',', ')']) {
                out.push(Node {
                    before,
                    what: What::Constant(vec![0x16]),
                });
            } else {
                self.rest = start;
                out.push(self.expression(false)?);
            }
            let spaces = self.spaces();
            if self.eat(")") {
                return (out.len() <= 255).then_some((out, spaces));
            }
            if !self.eat(",") {
                return None;
            }
        }
    }

    fn function(&mut self, word: &str) -> Option<What> {
        let upper = word.to_ascii_uppercase();
        // Prefixes are in small letters.
        let name = match upper.rfind("_XLFN.").or_else(|| upper.rfind("_XLWS.")) {
            Some(_) => {
                let own = upper.trim_start_matches("_XLFN.");
                match own.strip_prefix("_XLWS.") {
                    Some(own) => format!("_xlfn._xlws.{own}"),
                    None => format!("_xlfn.{own}"),
                }
            }
            None => upper,
        };
        // These have no prefix in an .xlsx file, and one here.
        let name = match name.as_str() {
            "ECMA.CEILING" | "ISO.CEILING" | "NETWORKDAYS.INTL" | "WORKDAY.INTL" => {
                format!("_xlfn.{name}")
            }
            _ => name,
        };
        let (number, class) = self.links.class(&name);
        let bare = name.rsplit("._xlws.").next().unwrap_or(&name);
        let bare = bare.strip_prefix("_xlfn.").unwrap_or(bare);
        self.volatile |= VOLATILE.contains(&bare);
        let (mut arguments, closing) = self.arguments()?;
        if let Some(number) = number {
            return Some(What::Function(number, class, name, arguments, closing));
        }
        if self.links.pivot.is_some() {
            return None;
        }
        let callee = if name.starts_with("_xlfn.") {
            self.named(&name)
        } else {
            self.named(word)
        };
        arguments.insert(
            0,
            Node {
                before: Vec::new(),
                what: callee,
            },
        );
        // What a macro or a name of the workbook gives may be a reference,
        // and so may be many values.
        let gives = if name.starts_with("_xlfn.") {
            Gives::of(bare)
        } else {
            Gives::Reference
        };
        (arguments.len() <= 255).then_some(What::Call(class, gives, arguments, closing))
    }

    /// Text in quotes, which are doubled in it.
    fn text(&mut self) -> Option<String> {
        let mut out = String::new();
        self.rest = &self.rest[1..];
        loop {
            let end = self.rest.find('"')?;
            out += &self.rest[..end];
            self.rest = &self.rest[end + 1..];
            if !self.eat("\"") {
                return Some(out);
            }
            out.push('"');
        }
    }

    fn error(&mut self) -> Option<u8> {
        let (name, code) = ERRORS.iter().find(|(name, _)| {
            self.rest
                .get(..name.len())
                .is_some_and(|t| t.eq_ignore_ascii_case(name))
        })?;
        self.rest = &self.rest[name.len()..];
        Some(*code)
    }

    fn array(&mut self) -> Option<What> {
        let (mut rows, mut cols) = (0_u32, None);
        let mut values = Vec::new();
        loop {
            let mut count = 0_u32;
            let last = loop {
                self.spaces();
                self.element(&mut values)?;
                count += 1;
                self.spaces();
                if self.eat(",") {
                    continue;
                }
                break if self.eat(";") {
                    false
                } else if self.eat("}") {
                    true
                } else {
                    return None;
                };
            };
            rows += 1;
            if *cols.get_or_insert(count) != count {
                return None;
            }
            if last {
                break;
            }
        }
        let mut out = rows.to_le_bytes().to_vec();
        out.extend(cols?.to_le_bytes());
        out.extend(values);
        Some(What::Array(out))
    }

    fn element(&mut self, out: &mut Vec<u8>) -> Option<()> {
        let c = self.rest.chars().next()?;
        if c == '"' {
            let units: Vec<u16> = self.text()?.encode_utf16().collect();
            out.push(1);
            out.extend(u16::try_from(units.len()).ok()?.to_le_bytes());
            out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        } else if c == '#' {
            out.extend([4, self.error()?, 0, 0, 0]);
        } else if c.is_ascii_alphabetic() {
            let (word, rest) = self.rest.split_at(word_size(self.rest));
            let value = [("FALSE", 0), ("TRUE", 1)]
                .into_iter()
                .find(|(name, _)| word.eq_ignore_ascii_case(name))?;
            self.rest = rest;
            out.extend([2, value.1]);
        } else {
            let minus = self.eat("-");
            if !minus {
                self.eat("+");
            }
            let (text, rest) = self.rest.split_at(number_size(self.rest));
            let value: f64 = text.parse().ok()?;
            self.rest = rest;
            out.push(0);
            out.extend(if minus { -value } else { value }.to_le_bytes());
        }
        Some(())
    }

    /// Cells of the table `name`, whose brackets are next.
    fn table(&mut self, name: &str) -> Option<What> {
        let inside = brackets(self.rest)?;
        let sref = StructuredRef::parse(Some(name.to_owned()), &self.rest[1..inside - 1])?;
        self.rest = &self.rest[inside..];
        let table = self.links.tables.get(&name.to_lowercase())?;
        let place = |name: &str| {
            let name = name.to_lowercase();
            let at = table
                .columns
                .iter()
                .position(|c| c.to_lowercase() == name)?;
            u16::try_from(at).ok()
        };
        let items = sref.items;
        let rows = if items.this_row {
            0x10
        } else if items.all {
            0x01
        } else {
            match (items.headers, items.data, items.totals) {
                (false, false, false) => 0,
                (true, false, false) => 0x02,
                (false, true, false) => 0x04,
                (true, true, false) => 0x06,
                (false, false, true) => 0x08,
                (false, true, true) => 0x0C,
                _ => return None,
            }
        };
        let (some, first, last) = match &sref.columns {
            None => (0, 0, 0),
            Some((one, None)) => {
                let one = place(one)?;
                (1, one, one)
            }
            Some((one, Some(other))) => {
                let (one, other) = (place(one)?, place(other)?);
                (2, one.min(other), one.max(other))
            }
        };
        let id = table.id;
        let sheet = i32::try_from(table.sheet).ok()?;
        let run = self.links.run((0, sheet, sheet));
        let mut out = run.to_le_bytes().to_vec();
        let flags = some | rows << 2 | if items.this_row { 0x0200 } else { 0 };
        for half in [id as u16, (id >> 16) as u16, first, last] {
            out.extend(half.to_le_bytes());
        }
        Some(What::Table(flags, out))
    }

    /// The reference to cells, or to a name of a sheet, that comes next,
    /// if one does; `None` for one that cannot be said.
    #[allow(clippy::option_option)]
    fn reference(&mut self) -> Option<Option<What>> {
        let Some((run, start)) = self.sheets()? else {
            // Without a sheet.
            let Some((cells, size)) = area(self.rest) else {
                return Some(None);
            };
            self.rest = &self.rest[size..];
            let (token, data) = self.cells(&cells, self.relative);
            // What does not move with the rule has the token it has in cells.
            let moves = cells.iter().any(|end| end.row_moves || end.col_moves);
            let token = if self.relative && moves {
                token + 8
            } else {
                token
            };
            return Some(Some(What::Reference(token, data)));
        };
        self.rest = &self.rest[start..];
        let (book, first, last) = run;
        if self
            .rest
            .get(..5)
            .is_some_and(|t| t.eq_ignore_ascii_case("#REF!"))
        {
            self.rest = &self.rest[5..];
            let mut data = self.links.run(run).to_le_bytes().to_vec();
            data.extend([0; 6]);
            return Some(Some(What::Reference(0x3C, data)));
        }
        if let Some((cells, size)) = area(self.rest) {
            self.rest = &self.rest[size..];
            // Rules count from their cell on another sheet too, but in the
            // tokens of cells.
            let (token, data) = self.cells(&cells, false);
            let mut out = self.links.run(run).to_le_bytes().to_vec();
            out.extend(data);
            return Some(Some(What::Reference(token + 0x16, out)));
        }
        // A name, of this book's sheet or of another book.
        let size = word_size(self.rest);
        let (word, rest) = self.rest.split_at(size);
        if size == 0 || rest.starts_with(['(', '[']) || first != last {
            return None;
        }
        self.rest = rest;
        let place = if book == 0 {
            self.links.name(word, usize::try_from(first).ok())
        } else {
            let names = &mut self.links.books.get_mut(book as usize - 1)?.names;
            let known = names.iter().position(|n| n.eq_ignore_ascii_case(word));
            known.unwrap_or_else(|| {
                names.push(word.to_owned());
                names.len() - 1
            })
        };
        let mut data = self.links.run(run).to_le_bytes().to_vec();
        data.extend((place as u32 + 1).to_le_bytes());
        Some(Some(What::Reference(0x39, data)))
    }

    /// The sheets a reference starts with, and how long they are with the
    /// `!`.
    #[allow(clippy::option_option, clippy::type_complexity)]
    fn sheets(&self) -> Option<Option<((u32, i32, i32), usize)>> {
        let text = self.rest;
        if text
            .get(..6)
            .is_some_and(|t| t.eq_ignore_ascii_case("#REF!$"))
            || text
                .get(..5)
                .is_some_and(|t| t.eq_ignore_ascii_case("#REF!"))
                && area(&text[5..]).is_some()
        {
            // The sheet is gone.
            return Some(Some(((0, -1, -1), 5)));
        }
        let (names, end) = if text.starts_with('\'') {
            let mut end = 1;
            loop {
                end += text[end..].find('\'')? + 1;
                if !text[end..].starts_with('\'') {
                    break;
                }
                end += 1;
            }
            (text[1..end - 1].replace("''", "'"), end)
        } else {
            let mut end = 0;
            if text.starts_with('[') {
                end = text.find(']')? + 1;
            }
            end += word_size(&text[end..]);
            if text[end..].starts_with(':') {
                let second = word_size(&text[end + 1..]);
                if text[end + 1 + second..].starts_with('!') {
                    end += 1 + second;
                }
            }
            (text[..end].to_owned(), end)
        };
        if end == 0 || !text[end..].starts_with('!') {
            return Some(None);
        }
        let (book, names) = match names.strip_prefix('[').and_then(|n| n.split_once(']')) {
            Some((number, names)) => (number.parse::<u32>().ok()?, names.to_owned()),
            None => (0, names),
        };
        if book > 0 && self.links.books.get(book as usize - 1)?.gone {
            return None;
        }
        if names.contains(['[', ']']) {
            return None;
        }
        if names.is_empty() {
            // The other book itself.
            return Some(Some(((book, -2, -2), end + 1)));
        }
        let find = |name: &str| -> i32 {
            let place = if book == 0 {
                self.links.sheet(name)
            } else {
                let name = name.to_lowercase();
                self.links
                    .books
                    .get(book as usize - 1)
                    .and_then(|b| b.sheets.iter().position(|s| s.to_lowercase() == name))
            };
            place.and_then(|p| i32::try_from(p).ok()).unwrap_or(-1)
        };
        let (first, last) = match names.split_once(':') {
            Some((first, last)) => (find(first), find(last)),
            None => (find(&names), find(&names)),
        };
        Some(Some(((book, first.min(last), first.max(last)), end + 1)))
    }

    /// The token for a cell or an area and what follows it.
    fn cells(&self, cells: &[End; 2], relative: bool) -> (u8, Vec<u8>) {
        let row = |end: &End| {
            let row = end.row.unwrap_or(0);
            if relative && end.row_moves {
                row.wrapping_sub(self.at.0) & (MAX_ROWS - 1)
            } else {
                row
            }
        };
        let col = |end: &End| {
            let col = end.col.unwrap_or(0);
            let col = if relative && end.col_moves {
                col.wrapping_sub(self.at.1) & (MAX_COLS - 1)
            } else {
                col
            };
            col as u16 | u16::from(end.row_moves) << 15 | u16::from(end.col_moves) << 14
        };
        let [a, b] = cells;
        if b.row.is_none() && b.col.is_none() {
            let mut out = row(a).to_le_bytes().to_vec();
            out.extend(col(a).to_le_bytes());
            return (0x24, out);
        }
        let [mut a, mut b] = [*a, *b];
        if a.row.is_none() {
            (a.row, b.row) = (Some(0), Some(MAX_ROWS - 1));
        }
        if a.col.is_none() {
            (a.col, b.col) = (Some(0), Some(MAX_COLS - 1));
        }
        // The first corner is the upper left one, whichever way it was
        // said.
        if a.row > b.row {
            std::mem::swap(&mut a.row, &mut b.row);
            std::mem::swap(&mut a.row_moves, &mut b.row_moves);
        }
        if a.col > b.col {
            std::mem::swap(&mut a.col, &mut b.col);
            std::mem::swap(&mut a.col_moves, &mut b.col_moves);
        }
        let mut out = row(&a).to_le_bytes().to_vec();
        out.extend(row(&b).to_le_bytes());
        out.extend(col(&a).to_le_bytes());
        out.extend(col(&b).to_le_bytes());
        (0x25, out)
    }
}

/// References joined, or the first of them alone.
fn range(first: Node, more: Vec<(u8, Spaces, Node)>) -> Node {
    if more.is_empty() {
        return first;
    }
    Node {
        before: Vec::new(),
        what: What::Range(Box::new(first), more),
    }
}

pub(in crate::binary) const ERRORS: [(&str, u8); 8] = [
    ("#NULL!", 0x00),
    ("#DIV/0!", 0x07),
    ("#VALUE!", 0x0F),
    ("#REF!", 0x17),
    ("#NAME?", 0x1D),
    ("#NUM!", 0x24),
    ("#N/A", 0x2A),
    ("#GETTING_DATA", 0x2B),
];

/// How long the name at the start of `text` is.
fn word_size(text: &str) -> usize {
    text.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?')))
        .unwrap_or(text.len())
}

/// How long the number at the start of `text` is, its power with it.
fn number_size(text: &str) -> usize {
    let digits = |from: usize| {
        text[from..]
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .map_or(text.len(), |n| from + n)
    };
    let end = digits(0);
    let Some(power) = text[end..].strip_prefix(['E', 'e']) else {
        return end;
    };
    let sign = usize::from(power.starts_with(['+', '-']));
    if power[sign..].starts_with(|c: char| c.is_ascii_digit()) {
        digits(end + 1 + sign)
    } else {
        end
    }
}

/// How long the brackets at the start of `text` are, those in them
/// included; one after `'` is a letter of a name.
fn brackets(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut letter = false;
    for (i, c) in text.char_indices() {
        match c {
            _ if std::mem::take(&mut letter) => {}
            '\'' => letter = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// The tokens of what a name of another book refers to, which are those of
/// Excel 97: `text` is cells of the book's `sheets`. Anything else, and
/// cells its 65,536 rows and 256 columns do not have, is `#REF!`, as Excel
/// writes it; nothing said is nothing.
pub(in crate::binary) fn older_reference(text: &str, sheets: &[String]) -> Vec<u8> {
    let text = text.trim().trim_start_matches('=');
    if text.is_empty() {
        return Vec::new();
    }
    let found = || {
        let (name, cells) = text.rsplit_once('!')?;
        let name = match name.strip_prefix('\'') {
            Some(quoted) => quoted.strip_suffix('\'')?.replace("''", "'"),
            None => name.to_owned(),
        };
        let place = |name: &str| sheets.iter().position(|s| s.eq_ignore_ascii_case(name));
        let run = match place(&name) {
            Some(at) => [at, at],
            None => {
                let (first, last) = name.split_once(':')?;
                [place(first)?, place(last)?]
            }
        };
        let ([a, mut b], size) = area(cells)?;
        if size != cells.len() {
            return None;
        }
        let one = b == End::default();
        if one {
            b = a;
        }
        let rows = [a.row.unwrap_or(0), b.row.unwrap_or(0xFFFF)];
        let cols = [a.col.unwrap_or(0), b.col.unwrap_or(0xFF)];
        let mut out = vec![if one { 0x3A } else { 0x3B }];
        for sheet in run {
            out.extend(u16::try_from(sheet).ok()?.to_le_bytes());
        }
        let ends = if one { 1 } else { 2 };
        for row in &rows[..ends] {
            out.extend(u16::try_from(*row).ok()?.to_le_bytes());
        }
        for (col, end) in cols.iter().zip([a, b]).take(ends) {
            let col = u16::from(u8::try_from(*col).ok()?);
            let moves = u16::from(end.row_moves) << 15 | u16::from(end.col_moves) << 14;
            out.extend((col | moves).to_le_bytes());
        }
        Some(out)
    };
    found().unwrap_or_else(|| vec![0x1C, 0x17])
}

/// One end of a reference; a row or a column that is not said is `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct End {
    row: Option<u32>,
    col: Option<u32>,
    row_moves: bool,
    col_moves: bool,
}

/// A cell, an area, whole columns or whole rows at the start of `text`:
/// their ends and how long they are. The second end is empty for a cell.
fn area(text: &str) -> Option<([End; 2], usize)> {
    // A longer word that only starts like a cell is a name or a function.
    let ends = |size: usize| {
        !text[size..].starts_with(|c: char| {
            c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?' | '(' | '!' | '[')
        })
    };
    let (first, size) = end(text)?;
    if let Some((second, more)) = text[size..].strip_prefix(':').and_then(end)
        && first.row.is_some() == second.row.is_some()
        && first.col.is_some() == second.col.is_some()
        && ends(size + 1 + more)
    {
        return Some(([first, second], size + 1 + more));
    }
    (first.row.is_some() && first.col.is_some() && ends(size))
        .then_some(([first, End::default()], size))
}

fn end(text: &str) -> Option<(End, usize)> {
    let bytes = text.as_bytes();
    let dollar = |i: usize| usize::from(bytes.get(i) == Some(&b'$'));
    let mut out = End::default();
    let letters = dollar(0);
    let mut i = letters;
    let mut col = 0_u32;
    while let Some(c) = bytes.get(i).filter(|c| c.is_ascii_alphabetic()) {
        col = col * 26 + u32::from(c.to_ascii_uppercase() - b'A') + 1;
        i += 1;
        if i - letters > 3 {
            return None;
        }
    }
    let mut locked = letters > 0;
    let mut digits = i;
    if i > letters {
        if col > MAX_COLS {
            return None;
        }
        out.col = Some(col - 1);
        out.col_moves = letters == 0;
        digits += dollar(i);
        locked = digits > i;
    }
    let mut row = 0_u32;
    let mut j = digits;
    while let Some(c) = bytes.get(j).filter(|c| c.is_ascii_digit()) {
        row = row * 10 + u32::from(c - b'0');
        j += 1;
        if row > MAX_ROWS {
            return None;
        }
    }
    if j > digits {
        if row == 0 {
            return None;
        }
        out.row = Some(row - 1);
        out.row_moves = !locked;
        return Some((out, j));
    }
    out.col.is_some().then_some((out, i))
}

/// Writes a formula's parts as tokens.
struct Writer {
    /// Values worked out are many where one is not asked for: in an array
    /// formula.
    many: bool,
    arrays: Vec<u8>,
}

/// `token` for the kind of value it gives.
fn of_kind(token: u8, kind: Kind) -> u8 {
    match kind {
        Kind::Reference => token,
        Kind::Value => token + 0x20,
        Kind::Array => token + 0x40,
    }
}

/// The spaces before a token (`place` 0), before a parenthesis is opened
/// (2) or closed (4).
fn put_spaces(spaces: &Spaces, place: u8, out: &mut Vec<u8>) {
    for (line, count) in spaces {
        out.extend([0x19, 0x40, place + u8::from(*line), *count]);
    }
}

/// The mark of a jump over `size` bytes.
fn put_jump(what: u8, size: usize, out: &mut Vec<u8>) {
    out.extend([0x19, what]);
    out.extend(u16::try_from(size).unwrap_or(u16::MAX).to_le_bytes());
}

impl Writer {
    /// `inside` is whether the node is part of joined references, which
    /// are said once to be some.
    fn node(&mut self, node: &Node, wanted: Wanted, inside: bool, out: &mut Vec<u8>) {
        let before = &node.before;
        match &node.what {
            What::Constant(token) => {
                put_spaces(before, 0, out);
                out.extend(token);
            }
            What::Reference(token, data) => {
                put_spaces(before, 0, out);
                out.push(of_kind(*token, wanted.of_reference()));
                out.extend(data);
            }
            What::Table(flags, data) => {
                put_spaces(before, 0, out);
                out.extend([0x18, 0x19]);
                out.extend(&data[..2]);
                let kind = match wanted.of_reference() {
                    Kind::Reference => 0,
                    Kind::Value => 0x0400,
                    Kind::Array => 0x0800,
                };
                out.extend((flags | kind).to_le_bytes());
                out.extend(&data[2..]);
            }
            What::Array(values) => {
                put_spaces(before, 0, out);
                out.push(of_kind(0x20, wanted.written));
                out.extend([0; 14]);
                self.arrays.extend(values);
            }
            What::Joined(first, more) => {
                let wanted = Wanted {
                    reference: false,
                    ..wanted
                };
                self.node(first, wanted, false, out);
                for (token, spaces, node) in more {
                    self.node(node, wanted, false, out);
                    put_spaces(spaces, 0, out);
                    out.push(*token);
                }
            }
            What::Range(first, more) => {
                let start = out.len();
                if !inside {
                    out.push(of_kind(0x29, wanted.of_reference()));
                    out.extend([0; 2]);
                }
                let every = Wanted {
                    reference: true,
                    ..wanted
                };
                self.node(first, every, true, out);
                for (token, spaces, node) in more {
                    self.node(node, every, true, out);
                    put_spaces(spaces, 0, out);
                    out.push(*token);
                }
                if !inside {
                    let size = out.len() - start - 3;
                    let size = u16::try_from(size).unwrap_or(u16::MAX).to_le_bytes();
                    out[start + 1..start + 3].copy_from_slice(&size);
                }
            }
            What::Sign(token, node) => {
                let wanted = Wanted {
                    reference: false,
                    ..wanted
                };
                self.node(node, wanted, false, out);
                put_spaces(before, 0, out);
                out.push(*token);
            }
            What::Percent(node, spaces) => {
                let wanted = Wanted {
                    reference: false,
                    ..wanted
                };
                self.node(node, wanted, false, out);
                put_spaces(spaces, 0, out);
                out.push(0x14);
            }
            What::Group(node, closing) => {
                self.node(node, wanted, inside, out);
                put_spaces(before, 2, out);
                put_spaces(closing, 4, out);
                out.push(0x15);
            }
            What::Function(number, class, name, arguments, closing) => {
                // Where a jump goes over them the last spaces are the first.
                let mut gap = [Vec::new(), Vec::new()];
                put_spaces(before, 0, &mut gap[0]);
                put_spaces(closing, 4, &mut gap[1]);
                if matches!(name.as_str(), "IF" | "IFERROR" | "CHOOSE") {
                    gap.swap(0, 1);
                }
                self.function(*number, *class, name, arguments, wanted, out, &gap.concat());
            }
            What::Call(class, gives, arguments, closing) => {
                let kind = gives.kind(wanted);
                for (i, argument) in arguments.iter().enumerate() {
                    let wanted = match i.checked_sub(1) {
                        None => Wanted {
                            reference: true,
                            value: Kind::Value,
                            written: Kind::Value,
                        },
                        Some(i) => {
                            let takes = class.argument(i, arguments.len() - 1);
                            self.argument(takes, kind, wanted)
                        }
                    };
                    self.node(argument, wanted, false, out);
                }
                put_spaces(before, 0, out);
                put_spaces(closing, 4, out);
                out.extend([of_kind(0x22, kind), arguments.len() as u8, 0xFF, 0]);
            }
        }
    }

    /// What is wanted of an argument of a function that gives `kind`.
    fn argument(&self, takes: Takes, kind: Kind, outer: Wanted) -> Wanted {
        let forced = kind == Kind::Array && takes != Takes::Named;
        let one_if = |one: bool| if one { Kind::Value } else { Kind::Array };
        let (reference, value) = match takes {
            Takes::Reference | Takes::Named => (true, one_if(!self.many && !forced)),
            Takes::Value => (false, one_if(!forced)),
            Takes::One => (false, Kind::Value),
            Takes::Array => (false, Kind::Array),
            Takes::PlainReference => (true, one_if(!forced)),
            Takes::ReferenceOrArray => (true, Kind::Array),
            Takes::Either => (false, one_if(!self.many)),
        };
        let written = match takes {
            Takes::One => Kind::Value,
            Takes::Value | Takes::PlainReference if !forced => outer.written,
            _ => Kind::Array,
        };
        Wanted {
            reference,
            value,
            written,
        }
    }

    /// `gap` is the spaces before the function and its last parenthesis,
    /// which come before the last jump.
    #[allow(clippy::too_many_arguments)]
    fn function(
        &mut self,
        number: u16,
        class: Class,
        name: &str,
        arguments: &[Node],
        wanted: Wanted,
        out: &mut Vec<u8>,
        gap: &[u8],
    ) {
        let kind = Gives::of(name).kind(wanted);
        let count = arguments.len();
        let parts: Vec<Vec<u8>> = arguments
            .iter()
            .enumerate()
            .map(|(i, argument)| {
                let mut part = Vec::new();
                let wanted = self.argument(class.argument(i, count), kind, wanted);
                self.node(argument, wanted, false, &mut part);
                part
            })
            .collect();
        let mut end = Vec::new();
        if name == "SUM" && count == 1 {
            end.extend([0x19, 0x10, 0, 0]);
        } else {
            if class.fixed {
                end.push(of_kind(0x21, kind));
            } else {
                end.extend([of_kind(0x22, kind), count as u8]);
            }
            end.extend(number.to_le_bytes());
        }
        match name {
            // Only the argument that is asked for is worked out.
            "IF" if (2..=3).contains(&count) => {
                out.extend(&parts[0]);
                put_jump(0x02, parts[1].len() + 4, out);
                out.extend(&parts[1]);
                if let Some(other) = parts.get(2) {
                    put_jump(0x08, other.len() + gap.len() + 4 + end.len() - 1, out);
                    out.extend(other);
                }
                out.extend(gap);
                put_jump(0x08, end.len() - 1, out);
            }
            "IFERROR" if count == 2 => {
                out.extend(&parts[0]);
                put_jump(0x80, parts[1].len() + gap.len(), out);
                out.extend(&parts[1]);
                out.extend(gap);
                put_jump(0x08, end.len() - 1, out);
            }
            "CHOOSE" if count > 1 => {
                out.extend(&parts[0]);
                let choices = &parts[1..];
                put_jump(0x04, choices.len(), out);
                let mut place = 2 * (choices.len() + 1);
                let all: usize = choices.iter().map(|p| p.len() + 4).sum();
                let mut left = all + gap.len();
                for choice in choices {
                    out.extend(u16::try_from(place).unwrap_or(u16::MAX).to_le_bytes());
                    place += choice.len() + 4;
                }
                place += gap.len();
                out.extend(u16::try_from(place).unwrap_or(u16::MAX).to_le_bytes());
                for (i, choice) in choices.iter().enumerate() {
                    out.extend(choice);
                    left -= choice.len() + 4;
                    if i + 1 == choices.len() {
                        out.extend(gap);
                        left = 0;
                    }
                    put_jump(0x08, left + end.len() - 1, out);
                }
            }
            _ => {
                out.extend(parts.iter().flatten());
                out.extend(gap);
            }
        }
        out.extend(end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Formulas with the tokens Excel 365 saved for them: `N` a name and
    /// `R` a run of sheets, in the order of their numbers; `C` a cell's
    /// formula, `A` an array formula, `L` a conditional format's, `V` a
    /// validation rule's and `I` a list's, with the sheet, row and column,
    /// the text, the tokens and the arrays. The two bytes after the mark of
    /// a volatile formula mean nothing and are 0. Where Excel keeps the
    /// cells of joined references beside them, the lines have the token
    /// that says they are to be worked out, which is what is written here.
    fn check(all: &str) {
        let mut links = Links {
            sheets: (1..5).map(|n| format!("Sheet{n}")).collect(),
            ..Links::default()
        };
        let (mut count, mut wrong) = (0, Vec::new());
        for line in all.lines() {
            if let Some(name) = line.strip_prefix("N ") {
                links.add_name(name, None);
                continue;
            }
            if let Some(run) = line.strip_prefix("R ") {
                let n: Vec<i32> = run.split(' ').map(|n| n.parse().unwrap()).collect();
                links.runs.push((n[0] as u32, n[1], n[2]));
                continue;
            }
            let parts: Vec<&str> = line.split('\t').collect();
            let place: Vec<&str> = parts[0].split(' ').collect();
            let n = |i: usize| place[i].parse::<u32>().unwrap();
            let (sheet, at) = (n(1) as usize, (n(2), n(3)));
            let place = match place[0] {
                "A" => Place::Array { sheet, at },
                "L" => Place::Look { sheet, at },
                "V" => Place::Rule { sheet, at },
                "I" => Place::List { sheet, at },
                _ => Place::Cell { sheet, at },
            };
            let hex =
                |bytes: &[u8]| -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() };
            let found = links.compile(parts[1], place).map_or_else(
                || "nothing".to_owned(),
                |t| format!("{} {}", hex(&t.tokens), hex(&t.arrays)),
            );
            let expected = format!("{} {}", parts[2], parts[3]);
            count += 1;
            if found != expected {
                wrong.push(format!(
                    "{} {}\n  {found}\n  {expected}",
                    &line[..1],
                    parts[1]
                ));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {count}\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    #[test]
    fn functions_take_what_excel_gives_them() {
        check(include_str!("../../../../tests/fixtures/tokens/forms.txt"));
    }

    /// What a LAMBDA with a name or a macro gives is taken whole where a
    /// range is: marked as one value, `=SUM(AddOne(A1:A5))` came back from
    /// Excel as `=SUM(@AddOne(A1:A5))`, another number.
    #[test]
    fn calls_of_names_have_excels_tokens() {
        check(include_str!("../../../../tests/fixtures/tokens/calls.txt"));
    }

    /// Excel refuses a file whose rules have other tokens than it gives
    /// them.
    #[test]
    fn rules_have_excels_tokens() {
        check(include_str!("../../../../tests/fixtures/tokens/rules.txt"));
    }

    #[test]
    fn a_name_of_another_book_has_older_tokens() {
        let sheets = ["Sheet1".to_owned(), "My Data's".to_owned()];
        for (text, expected) in [
            ("='Sheet1'!$A$1:$A$2", "3b000000000000010000000000"),
            ("='My Data''s'!$C$5", "3a0100010004000200"),
            ("='Sheet1:My Data''s'!$B$2", "3a0000010001000100"),
            ("=Sheet1!B2", "3a00000000010001c0"),
            ("=Sheet1!$B$70000", "1c17"),
            ("5", "1c17"),
            ("", ""),
        ] {
            let found = older_reference(text, &sheets);
            let found: String = found.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(found, expected, "{text}");
        }
    }

    #[test]
    fn formulas_made_at_random_are_excels_tokens() {
        check(include_str!("../../../../tests/fixtures/tokens/rand.txt"));
    }

    /// Each percent sign is a level: a chain of them is no way past the
    /// limit on those.
    #[test]
    fn a_long_chain_of_percent_signs_is_no_formula() {
        let mut links = Links::default();
        let place = Place::Name { sheet: None };
        let mut compile = |count: usize| {
            links
                .compile(&format!("1{}", "%".repeat(count)), place)
                .is_some()
        };
        assert!(compile(100));
        assert!(!compile(1_000_000));
    }
}
