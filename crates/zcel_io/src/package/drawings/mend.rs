//! An equation of a file changed where it was edited and nowhere else.
//! What was typed is a tree of `zcel_core::math`, which carries less than
//! the file says: the look of each run and sign, breaks and alignment
//! points, spacing, the justification of columns, what a newer Excel adds.
//! So the tree is laid beside the elements the old one was read from.
//! What is the same in both stays the element it was, a structure changed
//! inside is changed inside, and what is new looks as what is beside it.

use std::cell::Cell;

use zcel_core::math::edit::is_letter;
use zcel_core::math::{Element as Math, Equation, Row, Run, Style};

use super::super::{equations, escape};
use super::omml::{self, Writer};
use super::tree::{Element, Item};

/// How far ahead what is new is looked for among what was taken out.
const AHEAD: usize = 1000;

/// A letter or a structure of a row, with the element it was read from.
#[derive(Clone, Copy)]
enum Old<'a> {
    Letter {
        char: char,
        style: Style,
        run: &'a Element,
    },
    Structure {
        math: &'a Math,
        xml: &'a Element,
        depth: usize,
    },
}

/// A letter or a structure of the row to be.
#[derive(Clone, Copy)]
enum New<'a> {
    Letter(char, Style),
    Structure(&'a Math),
}

/// A run of the file whose letters, or whose look, others take.
#[derive(Clone, Copy)]
struct Source<'a> {
    run: &'a Element,
    style: Style,
}

/// What a row is put together from.
enum Piece<'a> {
    Letter {
        char: char,
        style: Style,
        from: Option<Source<'a>>,
        /// Whether it was a letter of that run, and does not only look so.
        own: bool,
    },
    Structure(Element),
}

fn new_of(row: &Row) -> Vec<New<'_>> {
    let mut out = Vec::new();
    for element in row {
        match element {
            Math::Run(run) => {
                let letters = run.text.chars().filter(|c| is_letter(*c));
                out.extend(letters.map(|c| New::Letter(c, run.style)));
            }
            other => out.push(New::Structure(other)),
        }
    }
    out
}

/// What the row `row`, `depth` structures deep, was read from: each letter
/// and structure with the place of its element in `holder`.
fn old_of<'a>(holder: &'a Element, row: &'a Row, depth: usize) -> Vec<(usize, Old<'a>)> {
    let children = holder.items.iter().enumerate();
    let children = children.filter_map(|(i, item)| Some((i, item.element()?)));
    let children = children.filter(|(_, e)| equations::is_element(e.name(), depth));
    let mut out = Vec::new();
    for ((i, xml), math) in children.zip(row) {
        match math {
            Math::Run(run) => {
                let letters = run.text.chars().filter(|c| is_letter(*c));
                out.extend(letters.map(|char| {
                    let style = run.style;
                    (
                        i,
                        Old::Letter {
                            char,
                            style,
                            run: xml,
                        },
                    )
                }));
            }
            math => out.push((i, Old::Structure { math, xml, depth })),
        }
    }
    out
}

fn is_same(old: Old<'_>, new: New<'_>) -> bool {
    match (old, new) {
        (Old::Letter { char, style, .. }, New::Letter(c, s)) => (char, style) == (c, s),
        (Old::Structure { math, .. }, New::Structure(new)) => same(math, new),
        _ => false,
    }
}

/// Whether two rows are the same but for how their letters are parted in
/// runs.
fn same_rows(a: &Row, b: &Row) -> bool {
    let (a, b) = (new_of(a), new_of(b));
    a.len() == b.len()
        && a.iter().zip(&b).all(|pair| match pair {
            (New::Letter(a, s), New::Letter(b, t)) => (a, s) == (b, t),
            (New::Structure(a), New::Structure(b)) => same(a, b),
            _ => false,
        })
}

/// The arguments a structure has a fixed number of, by their names, and
/// those it has any number of, a row of them after another.
fn args(math: &Math) -> (Vec<(&'static str, &Row)>, Vec<Vec<&Row>>) {
    let fixed = match math {
        Math::Run(_) => Vec::new(),
        Math::Fraction { num, den, .. } => vec![("num", num), ("den", den)],
        Math::Script { base, sub, sup, .. } => {
            let sub = sub.iter().map(|r| ("sub", r));
            let sup = sup.iter().map(|r| ("sup", r));
            [("e", base)].into_iter().chain(sub).chain(sup).collect()
        }
        Math::Radical { degree, body } => {
            let degree = degree.iter().map(|r| ("deg", r));
            degree.chain([("e", body)]).collect()
        }
        Math::Nary { sub, sup, body, .. } => {
            let sub = sub.iter().map(|r| ("sub", r));
            let sup = sup.iter().map(|r| ("sup", r));
            sub.chain(sup).chain([("e", body)]).collect()
        }
        Math::Accent { body, .. }
        | Math::Bar { body, .. }
        | Math::GroupChar { body, .. }
        | Math::Box(body)
        | Math::Border { body, .. }
        | Math::Phantom { body, .. } => vec![("e", body)],
        Math::Limit { base, limit, .. } => vec![("e", base), ("lim", limit)],
        Math::Function { name, body } => vec![("fName", name), ("e", body)],
        Math::Delimited { parts, .. } => return (Vec::new(), vec![parts.iter().collect()]),
        Math::Array { rows } => return (Vec::new(), vec![rows.iter().collect()]),
        Math::Matrix { rows, .. } => {
            let rows = rows.iter().map(|r| r.iter().collect());
            return (Vec::new(), rows.collect());
        }
    };
    (fixed, Vec::new())
}

/// Whether two structures are the same but for what is in their rows.
fn same_head(a: &Math, b: &Math) -> bool {
    match (a, b) {
        (Math::Fraction { kind: a, .. }, Math::Fraction { kind: b, .. }) => a == b,
        (
            Math::Script {
                sub: a,
                sup: b,
                before: c,
                ..
            },
            Math::Script {
                sub: x,
                sup: y,
                before: z,
                ..
            },
        ) => (a.is_some(), b.is_some(), c) == (x.is_some(), y.is_some(), z),
        (Math::Radical { degree: a, .. }, Math::Radical { degree: b, .. }) => {
            a.is_some() == b.is_some()
        }
        (
            Math::Nary {
                op: a,
                under_over: b,
                sub: c,
                sup: d,
                ..
            },
            Math::Nary {
                op: w,
                under_over: x,
                sub: y,
                sup: z,
                ..
            },
        ) => (a, b, c.is_some(), d.is_some()) == (w, x, y.is_some(), z.is_some()),
        (
            Math::Delimited {
                open: a,
                close: b,
                separator: c,
                ..
            },
            Math::Delimited {
                open: x,
                close: y,
                separator: z,
                ..
            },
        ) => (a, b, c) == (x, y, z),
        (Math::Matrix { places: a, .. }, Math::Matrix { places: b, .. }) => a == b,
        (Math::Accent { mark: a, .. }, Math::Accent { mark: b, .. }) => a == b,
        (Math::Bar { over: a, .. }, Math::Bar { over: b, .. }) => a == b,
        (
            Math::GroupChar {
                mark: a,
                over: b,
                on_line: c,
                ..
            },
            Math::GroupChar {
                mark: x,
                over: y,
                on_line: z,
                ..
            },
        ) => (a, b, c) == (x, y, z),
        (Math::Limit { over: a, .. }, Math::Limit { over: b, .. }) => a == b,
        (Math::Function { .. }, Math::Function { .. })
        | (Math::Array { .. }, Math::Array { .. })
        | (Math::Box(_), Math::Box(_)) => true,
        (
            Math::Border {
                hidden: a,
                strikes: b,
                ..
            },
            Math::Border {
                hidden: x,
                strikes: y,
                ..
            },
        ) => (a, b) == (x, y),
        (
            Math::Phantom {
                show: a, zero: b, ..
            },
            Math::Phantom {
                show: x, zero: y, ..
            },
        ) => (a, b) == (x, y),
        _ => false,
    }
}

/// Whether two rows of arguments are the same; one a file has fewer of is
/// one with nothing in it.
fn same_cells(a: &[&Row], b: &[&Row]) -> bool {
    let none = Row::new();
    (0..a.len().max(b.len())).all(|i| {
        let of = |rows: &[&Row]| new_of(rows.get(i).copied().unwrap_or(&none)).is_empty();
        match (a.get(i), b.get(i)) {
            (Some(a), Some(b)) => same_rows(a, b),
            _ => of(a) && of(b),
        }
    })
}

fn same(a: &Math, b: &Math) -> bool {
    if !same_head(a, b) {
        return false;
    }
    let ((fixed, many), (new_fixed, new_many)) = (args(a), args(b));
    fixed.len() == new_fixed.len()
        && fixed
            .iter()
            .zip(&new_fixed)
            .all(|(a, b)| same_rows(a.1, b.1))
        && many.len() == new_many.len()
        && many.iter().zip(&new_many).all(|(a, b)| same_cells(a, b))
}

/// Whether `inner` is somewhere in the rows of `outer`.
fn holds(outer: &Math, inner: &Math) -> bool {
    let mut found = false;
    outer.each_row(&mut |row| {
        found = found || row.iter().any(|e| same(e, inner) || holds(e, inner));
    });
    found
}

/// The children of `element` called `name`, by their places.
fn places(element: &Element, name: &str) -> Vec<usize> {
    let all = element.items.iter().enumerate();
    all.filter(|(_, i)| i.element().is_some_and(|e| e.name() == name))
        .map(|(i, _)| i)
        .collect()
}

/// What was taken out of a row, with all that was in it, for what is put
/// in to be made of.
pub(super) struct Pool<'a> {
    olds: Vec<Old<'a>>,
    /// Where each ends: after what is in it.
    ends: Vec<usize>,
    /// Up to where it is used.
    at: Cell<usize>,
}

impl<'a> Pool<'a> {
    fn of(taken: &[(usize, Old<'a>)]) -> Self {
        let mut pool = Self {
            olds: Vec::new(),
            ends: Vec::new(),
            at: Cell::new(0),
        };
        for (_, old) in taken {
            pool.add(*old);
        }
        pool
    }

    fn add(&mut self, old: Old<'a>) {
        let at = self.olds.len();
        self.olds.push(old);
        self.ends.push(at + 1);
        if let Old::Structure { math, xml, depth } = old {
            let (fixed, many) = args(math);
            for (name, row) in fixed {
                if let Some(holder) = xml.child(name) {
                    self.add_row(holder, row, depth + 1);
                }
            }
            let matrix = matches!(math, Math::Matrix { .. });
            let holders: Vec<&Element> = match matrix {
                true => xml.items.iter().filter_map(Item::element).collect(),
                false => vec![xml],
            };
            let holders = holders.into_iter().filter(|e| !matrix || e.name() == "mr");
            for (holder, rows) in holders.zip(many) {
                let cells = holder.items.iter().filter_map(Item::element);
                for (cell, row) in cells.filter(|e| e.name() == "e").zip(rows) {
                    self.add_row(cell, row, depth + 1);
                }
            }
            self.ends[at] = self.olds.len();
        }
    }

    fn add_row(&mut self, holder: &'a Element, row: &'a Row, depth: usize) {
        for (_, old) in old_of(holder, row, depth) {
            self.add(old);
        }
    }

    fn next(&self) -> impl Iterator<Item = (usize, Old<'a>)> + '_ {
        let all = self.olds.iter().copied().enumerate();
        all.skip(self.at.get()).take(AHEAD)
    }

    /// What `new` is put together from: what was taken out where that is
    /// the same, and what is made after `near` or in `look` otherwise.
    fn drawn(&self, new: &[New<'_>], near: Option<Source<'a>>, look: &Element) -> Vec<Piece<'a>> {
        let mut near = near;
        let mut out = Vec::new();
        for (n, new_one) in new.iter().enumerate() {
            match *new_one {
                New::Letter(char, style) => {
                    let found = self.next().find_map(|(i, old)| match old {
                        Old::Letter {
                            char: c,
                            style,
                            run,
                        } if c == char => Some((i, Source { run, style })),
                        _ => None,
                    });
                    if let Some((i, source)) = found {
                        self.at.set(i + 1);
                        near = Some(source);
                    }
                    out.push(Piece::Letter {
                        char,
                        style,
                        from: near,
                        own: found.is_some(),
                    });
                }
                New::Structure(math) => {
                    let equal = self.next().find_map(|(i, old)| match old {
                        Old::Structure { math: was, xml, .. } if same(was, math) => {
                            Some((i, xml.clone()))
                        }
                        _ => None,
                    });
                    let beside = near.and_then(|s| omml::first_look(s.run));
                    let beside = beside.map(upright_or_not).unwrap_or_else(|| look.clone());
                    // One changed inside, which is neither kept in another
                    // place nor in this one.
                    let changed = || {
                        self.next().find_map(|(i, old)| match old {
                            Old::Structure {
                                math: was,
                                xml,
                                depth,
                            } if same_head(was, math) => {
                                let kept = new[n + 1..].iter().any(
                                    |other| matches!(other, New::Structure(o) if same(was, o)),
                                );
                                let inside = kept || holds(math, was);
                                let xml = (!inside)
                                    .then(|| structure(xml, was, math, &beside, depth))??;
                                Some((i, xml))
                            }
                            _ => None,
                        })
                    };
                    let element = match equal.or_else(changed) {
                        Some((i, element)) => {
                            self.at.set(self.ends[i]);
                            element
                        }
                        None => {
                            let writer = Writer {
                                look: &beside,
                                pool: Some(self),
                            };
                            writer.structure(math)
                        }
                    };
                    out.push(Piece::Structure(element));
                }
            }
        }
        out
    }

    /// The elements of a row of something new.
    pub(super) fn row(&self, row: &Row, look: &Element) -> Vec<Item> {
        joined(&self.drawn(&new_of(row), None, look), look)
    }
}

/// The look of a run for the signs of a structure, which are upright or
/// not by what they are.
fn upright_or_not(look: &Element) -> Element {
    let mut look = look.clone();
    look.tag.set("i", "1");
    look
}

/// The elements `pieces` are, letters of one run and style together.
fn joined(pieces: &[Piece<'_>], look: &Element) -> Vec<Item> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < pieces.len() {
        let (style, from) = match &pieces[at] {
            Piece::Structure(element) => {
                out.push(Item::Element(element.clone()));
                at += 1;
                continue;
            }
            Piece::Letter { style, from, .. } => (*style, *from),
        };
        let address = |s: Option<Source<'_>>| s.map(|s| std::ptr::from_ref(s.run));
        let mut letters = Vec::new();
        for piece in &pieces[at..] {
            match piece {
                Piece::Letter {
                    char,
                    style: s,
                    from: f,
                    own,
                } if *s == style && address(*f) == address(from) => letters.push((*char, *own)),
                _ => break,
            }
        }
        at += letters.len();
        match from {
            Some(source) => out.extend(runs(source, style, &letters)),
            None => {
                let text = letters.iter().map(|(c, _)| *c).collect();
                let mut holder = Element::new("m:e");
                Writer { look, pool: None }.run(&Run { text, style }, &mut holder);
                out.append(&mut holder.items);
            }
        }
    }
    out
}

/// The run `source` with `letters` for its own, in as many runs as the
/// letters of mathematics are parted in.
fn runs(source: Source<'_>, style: Style, letters: &[(char, bool)]) -> Vec<Item> {
    let mut like = source.run.clone();
    let mut old = String::new();
    let text = places(&like, "t");
    for at in &text {
        let raw = like.items[*at].element();
        let raw = raw.into_iter().flat_map(|t| &t.items);
        for item in raw {
            match item {
                Item::Raw(raw) => old.push_str(&super::super::unescape(raw)),
                // A placeholder, which what is typed takes the place of.
                Item::Element(_) => old.push('\u{0}'),
            }
        }
    }
    let new: String = letters.iter().map(|(c, _)| *c).collect();
    if style == source.style && letters.iter().all(|(_, own)| *own) && old == new {
        return vec![Item::Element(like)];
    }
    // One text, where the first was.
    for at in text.iter().skip(1).rev() {
        like.items.remove(*at);
    }
    if text.is_empty() {
        like.items.push(Item::Element(Element::new("m:t")));
    }
    if style != source.style {
        restyle(&mut like, style);
    }
    let mut out = Vec::new();
    let mut rest = letters;
    // A break or an alignment point stands before the run's own letters.
    let mut marked = letters.iter().any(|(_, own)| *own);
    while let Some((first, _)) = rest.first() {
        let kind = omml::kind_of(*first);
        let long = rest.iter().take_while(|(c, _)| omml::kind_of(*c) == kind);
        let (piece, after) = rest.split_at(long.count());
        rest = after;
        let mut run = like.clone();
        let marks_here = marked && piece.iter().any(|(_, own)| *own);
        marked &= !marks_here;
        if !marks_here && let Some(props) = math_props(&mut run) {
            props.remove(&["brk", "aln"]);
            if props.items.is_empty() {
                run.items.retain(|i| {
                    (i.element()).is_none_or(|e| e.name() != "rPr" || e.tag.name == "a:rPr")
                });
            }
        }
        if let Some(t) = run.child_mut("t") {
            let text: String = piece.iter().map(|(c, _)| *c).collect();
            t.items = vec![Item::Raw(escape(&text))];
        }
        out.push(Item::Element(run));
    }
    out
}

/// The properties of mathematics of a run: those of DrawingML are `rPr`
/// too.
fn math_props(run: &mut Element) -> Option<&mut Element> {
    let mut all = run.items.iter_mut().filter_map(Item::element_mut);
    all.find(|e| e.name() == "rPr" && e.tag.name != "a:rPr")
}

/// Makes `run` one of letters in `style`, its break and alignment point
/// as they were.
fn restyle(run: &mut Element, style: Style) {
    let mut props = omml::props_of(style);
    if let Some(old) = math_props(run) {
        let marks = old.items.iter().filter_map(Item::element);
        let marks = marks.filter(|e| matches!(e.name(), "brk" | "aln"));
        props.items.extend(marks.cloned().map(Item::Element));
    }
    run.items.retain(|i| {
        i.element()
            .is_none_or(|e| e.name() != "rPr" || e.tag.name == "a:rPr")
    });
    if !props.items.is_empty() {
        run.items.insert(0, Item::Element(props));
    }
    let looks = run.items.iter_mut().filter_map(Item::element_mut);
    for look in looks.filter(|e| e.tag.name == "a:rPr") {
        look.tag.set("i", omml::slant(style));
    }
}

/// What was in a row, as it was.
fn kept<'a>(old: &(usize, Old<'a>)) -> Piece<'a> {
    match old.1 {
        Old::Letter { char, style, run } => Piece::Letter {
            char,
            style,
            from: Some(Source { run, style }),
            own: true,
        },
        Old::Structure { xml, .. } => Piece::Structure(xml.clone()),
    }
}

/// The run a letter was in; a structure's look is its own.
fn source<'a>(old: Option<&(usize, Old<'a>)>) -> Option<Source<'a>> {
    match old?.1 {
        Old::Letter { style, run, .. } => Some(Source { run, style }),
        Old::Structure { .. } => None,
    }
}

/// `holder`, which `was` was read from, holding `new`: every element that
/// is the same in both and all that is no element of the row as it was.
fn row(holder: &Element, was: &Row, new: &Row, look: &Element, depth: usize) -> Element {
    let old = old_of(holder, was, depth);
    let new = new_of(new);
    let head = old.iter().zip(&new);
    let head = head.take_while(|(o, n)| is_same(o.1, **n)).count();
    let room = old.len().min(new.len()) - head;
    let tail = old.iter().rev().zip(new.iter().rev()).take(room);
    let tail = tail.take_while(|(o, n)| is_same(o.1, **n)).count();
    let ends = old.len() - tail;

    let before = head.checked_sub(1).and_then(|i| old.get(i));
    // The letters taken out are what those typed over them look like.
    let near = source(old[head..ends].first())
        .or_else(|| source(before))
        .or_else(|| source(old.get(ends)));
    let pool = Pool::of(&old[head..ends]);
    let made = pool.drawn(&new[head..new.len() - tail], near, look);

    // Each piece with the place its element was at.
    let mut pieces: Vec<Piece<'_>> = Vec::new();
    // What is no element of the row stands before the piece it stood
    // before: its place among the pieces, by its place in the holder.
    let mut others: Vec<(usize, &Item)> = Vec::new();
    let mut seen = 0;
    // An element the row does not have (there were too many, or it is a
    // run of no letters) is kept as well.
    let mut upto = |to: usize| -> Vec<&Item> {
        let all = (seen.min(to)..to).filter(|at| old.binary_search_by_key(at, |o| o.0).is_err());
        let all = all.map(|at| &holder.items[at]).collect();
        seen = seen.max(to);
        all
    };
    for old in &old[..head] {
        others.extend(upto(old.0).into_iter().map(|i| (pieces.len(), i)));
        pieces.push(kept(old));
    }
    let next = old.get(head).map_or(holder.items.len(), |o| o.0);
    others.extend(upto(next).into_iter().map(|i| (pieces.len(), i)));
    pieces.extend(made);
    for old in &old[ends..] {
        others.extend(upto(old.0).into_iter().map(|i| (pieces.len(), i)));
        pieces.push(kept(old));
    }
    let rest = upto(holder.items.len());
    others.extend(rest.into_iter().map(|i| (pieces.len(), i)));

    let mut out = Element {
        tag: holder.tag.clone(),
        items: Vec::new(),
    };
    let mut at = 0;
    let mut last = Vec::new();
    for (place, item) in others {
        if item.element().is_some_and(|e| e.name() == "ctrlPr") {
            // It is the last there is.
            last.push(item.clone());
            continue;
        }
        out.items.extend(joined(&pieces[at..place], look));
        at = place;
        out.items.push(item.clone());
    }
    out.items.extend(joined(&pieces[at..], look));
    out.items.extend(last);
    out
}

/// `xml`, which `was` was read from, as `new`, which differs in what is in
/// its rows; `None` where it has no place for them.
fn structure(
    xml: &Element,
    was: &Math,
    new: &Math,
    look: &Element,
    depth: usize,
) -> Option<Element> {
    let mut out = xml.clone();
    let signs = xml.items.iter().filter_map(Item::element);
    let mut signs = signs.filter(|e| e.name().ends_with("Pr"));
    let look = &signs
        .find_map(|p| omml::first_look(p))
        .map_or_else(|| look.clone(), upright_or_not);
    let ((fixed, many), (new_fixed, new_many)) = (args(was), args(new));
    for ((name, was), (_, new)) in fixed.into_iter().zip(new_fixed) {
        let holder = out.child_mut(name)?;
        if !same_rows(was, new) {
            *holder = row(holder, was, new, look, depth + 1);
        }
    }
    if let Math::Matrix { .. } = was {
        let lines = places(xml, "mr");
        lay(
            &mut out,
            &lines,
            &many,
            &new_many,
            "m:mr",
            &|a, b| same_cells(a, b),
            &mut |holder, was, new| {
                cells(holder, was.map_or(&[][..], |w| &w[..]), new, look, depth)
            },
        );
        let wide = |rows: &[Vec<&Row>]| rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        if wide(&many) != wide(&new_many) {
            // As many columns as it says, all alike.
            let fresh = omml::columns(wide(&new_many));
            if let Some(mcs) = out.child_mut("mPr").and_then(|p| p.child_mut("mcs")) {
                *mcs = fresh;
            }
        }
    } else if let (Some(was), Some(new)) = (many.first(), new_many.first()) {
        out = cells(&out, was, new, look, depth);
    }
    Some(out)
}

/// `holder`, whose `e` were read as `was`, with those of `new`.
fn cells(holder: &Element, was: &[&Row], new: &[&Row], look: &Element, depth: usize) -> Element {
    let mut out = holder.clone();
    let all = places(holder, "e");
    lay(
        &mut out,
        &all,
        was,
        new,
        "m:e",
        &|a, b| same_rows(a, b),
        &mut |holder, was, new| {
            let none = Row::new();
            row(holder, was.copied().unwrap_or(&none), new, look, depth + 1)
        },
    );
    out
}

/// Puts `new` for the children of `out` at `places`, which were read as
/// `was`: what is the same from the start and from the end stays, what is
/// between is changed in turn, and what there is more of is made.
fn lay<T>(
    out: &mut Element,
    places: &[usize],
    was: &[T],
    new: &[T],
    name: &str,
    same: &dyn Fn(&T, &T) -> bool,
    change: &mut dyn FnMut(&Element, Option<&T>, &T) -> Element,
) {
    let long = places.len().min(was.len());
    let (places, was) = (&places[..long], &was[..long]);
    let head = was.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
    let room = was.len().min(new.len()) - head;
    let tail = was.iter().rev().zip(new.iter().rev()).take(room);
    let tail = tail.take_while(|(a, b)| same(a, b)).count();
    let (gone, put) = (head..was.len() - tail, &new[head..new.len() - tail]);
    let mut made: Vec<Item> = Vec::new();
    for (i, new) in put.iter().enumerate() {
        let at = gone.clone().nth(i);
        let holder = at.and_then(|at| out.items[places[at]].element());
        let element = match holder {
            Some(holder) => change(holder, was.get(head + i), new),
            None => change(&Element::new(name), None, new),
        };
        made.push(Item::Element(element));
    }
    // Where the first of them was, or after what is before them.
    let end = match (places.get(gone.start), gone.start.checked_sub(1)) {
        (Some(at), _) => *at,
        (None, Some(before)) => places[before] + 1,
        (None, None) => out.items.len(),
    };
    for at in gone.rev() {
        out.items.remove(places[at]);
    }
    let end = end.min(out.items.len());
    out.items.splice(end..end, made);
}

/// The element `holder` (`a14:m`), read as `was`, holding `new`. `look` is
/// for what has nothing beside it. `None` where it holds nothing to change.
pub(super) fn mended(
    holder: &Element,
    was: &Equation,
    new: &Equation,
    look: &Element,
) -> Option<Element> {
    let mut out = holder.clone();
    let inner = holder.items.iter().position(|i| {
        i.element()
            .is_some_and(|e| matches!(e.name(), "oMathPara" | "oMath"))
    })?;
    let first = holder.items[inner].element()?;
    // The names what is new in it is written by.
    let named = |mut element: Element| {
        element.tag.set("xmlns:m", omml::M);
        element
    };
    let made = if first.name() == "oMath" {
        let math = row(first, &was.row, &new.row, look, 0);
        if new.display {
            named(Element::new("m:oMathPara")).holding(math)
        } else {
            named(math)
        }
    } else {
        let lines = places(first, "oMath");
        let math = match (&lines[..], &was.row[..], &new.row[..]) {
            ([], ..) => return None,
            ([only], ..) => {
                let math = row(first.items[*only].element()?, &was.row, &new.row, look, 0);
                let mut paragraph = first.clone();
                paragraph.items[*only] = Item::Element(math);
                if new.display {
                    out.items[inner] = Item::Element(named(paragraph));
                    return Some(out);
                }
                let last = paragraph.items.swap_remove(*only);
                last.element()?.clone()
            }
            (_, [Math::Array { rows: was }], [Math::Array { rows: new_rows }]) if new.display => {
                let mut paragraph = first.clone();
                lay(
                    &mut paragraph,
                    &lines,
                    was,
                    new_rows,
                    "m:oMath",
                    &same_rows,
                    &mut |holder, was, new| row(holder, was.unwrap_or(&Row::new()), new, look, 0),
                );
                out.items[inner] = Item::Element(named(paragraph));
                return Some(out);
            }
            _ => {
                // Several equations that are now in one with something
                // else, or in a line of text: the rows of an array.
                let mut array = Element::new("m:eqArr");
                for at in &lines {
                    let mut line = first.items[*at].element()?.clone();
                    line.tag = Element::new("m:e").tag;
                    array.items.push(Item::Element(line));
                }
                let math = Element::new("m:oMath").holding(array);
                let math = row(&math, &was.row, &new.row, look, 0);
                if new.display {
                    let mut paragraph = first.clone();
                    paragraph.items[lines[0]] = Item::Element(math);
                    for at in lines[1..].iter().rev() {
                        paragraph.items.remove(*at);
                    }
                    out.items[inner] = Item::Element(named(paragraph));
                    return Some(out);
                }
                math
            }
        };
        // In a line of text it is no paragraph, and what the paragraph
        // declared is declared on it.
        let mut math = math;
        for (key, value) in &first.tag.attrs {
            if key.starts_with("xmlns") && !math.tag.has(key) {
                math.tag.set(key, value.clone());
            }
        }
        named(math)
    };
    out.items[inner] = Item::Element(made);
    Some(out)
}
