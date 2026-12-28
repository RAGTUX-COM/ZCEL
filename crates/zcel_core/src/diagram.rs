//! SmartArt diagrams: the points and connections a diagram's data part
//! holds ([`Model`]), the outline they make for a person ([`Outline`]), and
//! the engine that lays shapes out for them as a layout definition says
//! ([`lay_out`]), after ECMA-376 Part 1, 21.4.
//!
//! What a file says of a diagram comes from anybody. Connections may go in
//! circles, a definition may repeat itself without end and a diagram may
//! hold any number of points, so everything that walks one is bounded: a
//! point has one place in the tree, and [`lay_out`] gives up with
//! [`LayoutError`] once it has done more than any real diagram needs.

pub mod definition;
mod nodes;
mod place;
mod route;
#[cfg(test)]
mod tests;
mod text;
mod walk;

use std::collections::{HashMap, HashSet};

use crate::shape::text::TextBody;

pub use nodes::{NodeEdit, added_to, edited};
pub use place::{
    Form, LaidParagraph, LaidShape, LaidText, Layout, LayoutError, MOST_POINTS, lay_out,
};

/// What a point of a diagram is (`ST_PtType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointKind {
    #[default]
    Node,
    /// The diagram itself, which the first nodes are under.
    Doc,
    /// An assistant in an organisation chart.
    Assistant,
    /// What leads from a node to one under it.
    ParTrans,
    /// What leads from a node to the next beside it.
    SibTrans,
    /// A shape the layout made.
    Pres,
}

impl PointKind {
    pub fn from_name(name: Option<&str>) -> Self {
        match name {
            Some("doc") => Self::Doc,
            Some("asst") => Self::Assistant,
            Some("parTrans") => Self::ParTrans,
            Some("sibTrans") => Self::SibTrans,
            Some("pres") => Self::Pres,
            _ => Self::Node,
        }
    }

    pub fn is_node(self) -> bool {
        matches!(self, Self::Node | Self::Assistant)
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Point {
    pub id: String,
    pub kind: PointKind,
    pub text: TextBody,
}

/// What a connection says (`ST_CxnType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkKind {
    /// One point is under another.
    #[default]
    ParOf,
    /// A shape shows a point.
    PresOf,
    /// One shape of the layout is in another.
    PresParOf,
    Unknown,
}

impl LinkKind {
    pub fn from_name(name: Option<&str>) -> Self {
        match name {
            None | Some("parOf") => Self::ParOf,
            Some("presOf") => Self::PresOf,
            Some("presParOf") => Self::PresParOf,
            Some(_) => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Link {
    pub kind: LinkKind,
    pub from: String,
    pub to: String,
    /// The place of `to` among what is under `from`.
    pub order: u32,
    /// The place of `from` among what `to` shows.
    pub dest_order: u32,
    /// The points that stand for the way down to `to` and on from it.
    pub par: Option<String>,
    pub sib: Option<String>,
}

/// What a person did by hand to a shape the layout makes, as its point
/// says (`cust*` of `dgm:prSet`): shares of what the layout gave it.
#[derive(Debug, Clone, PartialEq)]
pub struct Custom {
    pub scale: (f64, f64),
    /// How far it was moved, as shares of its own width and height.
    pub moved: (f64, f64),
    /// In degrees clockwise.
    pub turn: f64,
    pub flips: (bool, bool),
    /// Whether the sizes of its text are those the text says.
    pub own_sizes: bool,
}

impl Default for Custom {
    fn default() -> Self {
        Self {
            scale: (1., 1.),
            moved: (0., 0.),
            turn: 0.,
            flips: (false, false),
            own_sizes: false,
        }
    }
}

/// The name a layout gives a shape, and the point it is made for: what
/// tells one shape from another when the diagram is laid out again.
pub type PresKey = (String, String);

/// The data of a diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    pub points: Vec<Point>,
    pub links: Vec<Link>,
    /// Settings of the shapes other than those of the definition, by
    /// name (`dir`, `hierBranch`).
    pub settings: HashMap<PresKey, Vec<(String, String)>>,
    pub customs: HashMap<PresKey, Custom>,
}

/// A line of a diagram's outline, as its text pane shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Entry {
    /// The point it is, unless it is new.
    pub id: Option<String>,
    /// How deep it is, 0 for the first level.
    pub level: usize,
    pub text: String,
    pub assistant: bool,
}

/// The nodes of a diagram as a person sees them, in order.
pub type Outline = Vec<Entry>;

/// A node in its place in the diagram.
#[derive(Debug, Clone, Default)]
pub(crate) struct Branch {
    /// Its point in [`Model::points`].
    pub point: usize,
    pub parent: usize,
    pub children: Vec<usize>,
    pub par: Option<usize>,
    pub sib: Option<usize>,
    /// How far it is from the diagram's own point.
    pub depth: usize,
    /// Its place among its parent's children.
    pub index: usize,
}

/// The nodes of a model from the diagram's own point down, that being the
/// first. A node several connections lead to is where the first has it, so
/// that connections in a circle end.
#[derive(Debug, Clone, Default)]
pub(crate) struct Tree {
    pub branches: Vec<Branch>,
}

impl Model {
    pub(crate) fn tree(&self) -> Option<Tree> {
        let ids: HashMap<&str, usize> = self
            .points
            .iter()
            .enumerate()
            .rev()
            .map(|(n, p)| (p.id.as_str(), n))
            .collect();
        let mut under: HashMap<usize, Vec<(u32, &Link, usize)>> = HashMap::new();
        for link in self.links.iter().filter(|l| l.kind == LinkKind::ParOf) {
            if let (Some(&from), Some(&to)) = (ids.get(&*link.from), ids.get(&*link.to))
                && self.points[to].kind.is_node()
            {
                under.entry(from).or_default().push((link.order, link, to));
            }
        }
        let doc = self.points.iter().position(|p| p.kind == PointKind::Doc)?;
        let mut branches = vec![Branch {
            point: doc,
            ..Branch::default()
        }];
        let mut seen = HashSet::from([doc]);
        let mut at = 0;
        while at < branches.len() {
            let mut links = under.remove(&branches[at].point).unwrap_or_default();
            links.sort_by_key(|(order, ..)| *order);
            for (_, link, to) in links {
                if !seen.insert(to) {
                    continue;
                }
                let of = |id: &Option<String>| id.as_deref().and_then(|id| ids.get(id)).copied();
                let branch = Branch {
                    point: to,
                    parent: at,
                    children: Vec::new(),
                    par: of(&link.par),
                    sib: of(&link.sib),
                    depth: branches[at].depth + 1,
                    index: branches[at].children.len(),
                };
                let new = branches.len();
                branches[at].children.push(new);
                branches.push(branch);
            }
            at += 1;
        }
        Some(Tree { branches })
    }

    /// The nodes in the order a person reads them.
    pub fn outline(&self) -> Outline {
        let Some(tree) = self.tree() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for at in tree.down(0) {
            let branch = &tree.branches[at];
            let point = &self.points[branch.point];
            out.push(Entry {
                id: Some(point.id.clone()),
                level: branch.depth - 1,
                text: point.text.plain(),
                assistant: point.kind == PointKind::Assistant,
            });
        }
        out
    }
}

impl Tree {
    /// All that is under `from`, each before what is under it.
    pub(crate) fn down(&self, from: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut open: Vec<usize> = self.branches[from].children.iter().rev().copied().collect();
        while let Some(at) = open.pop() {
            out.push(at);
            open.extend(self.branches[at].children.iter().rev());
        }
        out
    }
}

/// `outline` with levels that can be: the first line is at the first level
/// and none is more than one deeper than the line before it.
pub fn levelled(mut outline: Outline) -> Outline {
    let mut most = 0;
    for entry in &mut outline {
        entry.level = entry.level.min(most);
        most = entry.level + 1;
    }
    outline
}

/// How many ways of pairing lines are looked at: past it, lines are paired
/// by their places alone.
const MOST_PAIRS: usize = 4_000_000;

/// The outline `lines`, levels and texts as a person has just typed them
/// over `old`, say: a line that says what one of `old` said is that one,
/// and what is between two such lines is paired in order, so that a line
/// retyped stays the point it was, with its look and all it has.
pub fn matched(old: &Outline, lines: &[(usize, String)]) -> Outline {
    let same = |a: usize, b: usize| old[a].text == lines[b].1;
    let shortest = old.len().min(lines.len());
    let start = (0..shortest).take_while(|n| same(*n, *n)).count();
    let end = (0..shortest - start)
        .take_while(|n| same(old.len() - 1 - n, lines.len() - 1 - n))
        .count();
    let (rows, columns) = (old.len() - start - end, lines.len() - start - end);

    // The longest run of lines that are in both, in order.
    let mut pairs: Vec<(usize, usize)> = (0..start).map(|n| (n, n)).collect();
    if rows > 0 && columns > 0 && rows.saturating_mul(columns) <= MOST_PAIRS {
        let wide = columns + 1;
        let mut best = vec![0u32; (rows + 1) * wide];
        for a in (0..rows).rev() {
            for b in (0..columns).rev() {
                best[a * wide + b] = match same(start + a, start + b) {
                    true => best[(a + 1) * wide + b + 1] + 1,
                    false => best[(a + 1) * wide + b].max(best[a * wide + b + 1]),
                };
            }
        }
        let (mut a, mut b) = (0, 0);
        while a < rows && b < columns {
            if same(start + a, start + b) {
                pairs.push((start + a, start + b));
                (a, b) = (a + 1, b + 1);
            } else if best[(a + 1) * wide + b] >= best[a * wide + b + 1] {
                a += 1;
            } else {
                b += 1;
            }
        }
    }
    pairs.extend(
        (0..end)
            .rev()
            .map(|n| (old.len() - 1 - n, lines.len() - 1 - n)),
    );
    pairs.push((old.len(), lines.len()));

    let mut of: Vec<Option<usize>> = vec![None; lines.len()];
    let (mut a, mut b) = (0, 0);
    for (to_a, to_b) in pairs {
        for (n, line) in (a..to_a).zip(b..to_b) {
            of[line] = Some(n);
        }
        if to_b < lines.len() {
            of[to_b] = Some(to_a);
        }
        (a, b) = (to_a + 1, to_b + 1);
    }
    let made = lines.iter().zip(of).map(|((level, text), was)| {
        let was = was.map(|n| &old[n]);
        Entry {
            id: was.and_then(|e| e.id.clone()),
            level: *level,
            text: text.clone(),
            assistant: was.is_some_and(|e| e.assistant),
        }
    });
    levelled(made.collect())
}
