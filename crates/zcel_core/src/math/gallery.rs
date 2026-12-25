//! What the galleries of the Equation tab hold: the built-in equations,
//! the entries of each Structures gallery and the sets of symbols, by
//! the names Excel gives them and in its order. Read from Excel by the
//! scripts of `tools/excel_equation/`, which wrote `gallery.txt`; every
//! equation there is its tree as zcel read what Excel inserted, spelled
//! on a line ([`edit::spelled`]). No picture is Excel's: an entry is
//! shown as zcel lays its equation out.

use std::sync::OnceLock;

use super::{Row, edit};

/// An equation of a gallery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The heading it is under in its gallery; empty for a built-in
    /// equation.
    pub heading: &'static str,
    pub name: &'static str,
    /// How many tiles wide it is shown: 1 or 2.
    pub wide: u8,
    line: &'static str,
}

impl Entry {
    /// What it puts in: its rows left empty are the placeholders.
    pub fn row(&self) -> Row {
        edit::decode(&edit::unspelled(self.line))
    }
}

/// A gallery of structures: Fraction, Script and the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gallery {
    pub name: &'static str,
    pub entries: Vec<Entry>,
}

impl Gallery {
    /// Its headings in order, each with its entries.
    pub fn sections(&self) -> Vec<(&'static str, Vec<&Entry>)> {
        sections(&self.entries, |e| e.heading)
    }
}

/// A symbol of the Symbols gallery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// The heading it is under in its set.
    pub subset: &'static str,
    pub name: &'static str,
    pub text: &'static str,
}

/// A set of symbols: Basic Math, Greek Letters and the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolSet {
    pub name: &'static str,
    pub symbols: Vec<Symbol>,
}

impl SymbolSet {
    pub fn sections(&self) -> Vec<(&'static str, Vec<&Symbol>)> {
        sections(&self.symbols, |s| s.subset)
    }
}

fn sections<T>(all: &[T], heading: impl Fn(&T) -> &'static str) -> Vec<(&'static str, Vec<&T>)> {
    let mut out: Vec<(&'static str, Vec<&T>)> = Vec::new();
    for one in all {
        match out.last_mut() {
            Some((last, held)) if *last == heading(one) => held.push(one),
            _ => out.push((heading(one), vec![one])),
        }
    }
    out
}

#[derive(Default)]
struct All {
    built_in: Vec<Entry>,
    structures: Vec<Gallery>,
    symbols: Vec<SymbolSet>,
}

fn all() -> &'static All {
    static ALL: OnceLock<All> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = All::default();
        for line in include_str!("gallery.txt").lines() {
            let fields: Vec<&'static str> = line.split('\t').collect();
            match fields[..] {
                ["S", gallery, heading, name, wide, line] => {
                    if all.structures.last().is_none_or(|g| g.name != gallery) {
                        all.structures.push(Gallery {
                            name: gallery,
                            entries: Vec::new(),
                        });
                    }
                    let entry = Entry {
                        heading,
                        name,
                        wide: if wide == "2" { 2 } else { 1 },
                        line,
                    };
                    if let Some(gallery) = all.structures.last_mut() {
                        gallery.entries.push(entry);
                    }
                }
                ["B", name, line] => all.built_in.push(Entry {
                    heading: "",
                    name,
                    wide: 2,
                    line,
                }),
                ["Y", set, subset, name, text] => {
                    if all.symbols.last().is_none_or(|s| s.name != set) {
                        all.symbols.push(SymbolSet {
                            name: set,
                            symbols: Vec::new(),
                        });
                    }
                    let symbol = Symbol { subset, name, text };
                    if let Some(set) = all.symbols.last_mut() {
                        set.symbols.push(symbol);
                    }
                }
                _ => {}
            }
        }
        all
    })
}

/// The equations of the Equation gallery.
pub fn built_in() -> &'static [Entry] {
    &all().built_in
}

/// The galleries of the Structures group, in its order.
pub fn structures() -> &'static [Gallery] {
    &all().structures
}

/// The sets of the Symbols gallery, in the order of its list.
pub fn symbols() -> &'static [SymbolSet] {
    &all().symbols
}

#[cfg(test)]
mod tests {
    use super::super::Element;
    use super::*;

    #[test]
    fn the_galleries_are_those_of_the_equation_tab() {
        let names: Vec<_> = structures().iter().map(|g| g.name).collect();
        assert_eq!(
            names,
            [
                "Fraction",
                "Script",
                "Radical",
                "Integral",
                "Large Operator",
                "Bracket",
                "Function",
                "Accent",
                "Limit and Log",
                "Operator",
                "Matrix"
            ]
        );
        let counts: Vec<_> = structures().iter().map(|g| g.entries.len()).collect();
        assert_eq!(counts, [9, 8, 6, 21, 40, 41, 27, 27, 8, 21, 22]);
        let sets: Vec<_> = symbols()
            .iter()
            .map(|s| (s.name, s.symbols.len()))
            .collect();
        assert_eq!(
            sets,
            [
                ("Basic Math", 71),
                ("Greek Letters", 54),
                ("Letter-Like Symbols", 41),
                ("Operators", 174),
                ("Arrows", 74),
                ("Negated Relations", 42),
                ("Scripts", 156),
                ("Geometry", 16)
            ]
        );
        assert_eq!(built_in().len(), 9);
        assert_eq!(built_in()[5].name, "Quadratic Formula");
        let greek = symbols()[1].sections();
        let heads: Vec<_> = greek.iter().map(|(h, s)| (*h, s.len())).collect();
        assert_eq!(heads, [("Lowercase", 30), ("Uppercase", 24)]);
        // Every symbol is one character.
        let symbols = symbols().iter().flat_map(|s| &s.symbols);
        assert!(symbols.into_iter().all(|s| s.text.chars().count() == 1));
    }

    #[test]
    fn an_entry_is_the_structure_with_its_placeholders() {
        let fraction = &structures()[0];
        assert_eq!(fraction.sections()[0].0, "Fraction");
        assert_eq!(fraction.entries[0].name, "Stacked Fraction");
        let [Element::Fraction { num, den, .. }] = &fraction.entries[0].row()[..] else {
            panic!("{:?}", fraction.entries[0].row());
        };
        assert!(num.is_empty() && den.is_empty());
        // None is read as nothing, and each says again what it was read
        // from.
        let entries = structures().iter().flat_map(|g| &g.entries);
        for entry in entries.chain(built_in()) {
            let row = entry.row();
            assert!(!row.is_empty(), "{}", entry.name);
            assert_eq!(
                edit::spelled(&edit::encode(&row)),
                entry.line,
                "{}",
                entry.name
            );
        }
    }
}
