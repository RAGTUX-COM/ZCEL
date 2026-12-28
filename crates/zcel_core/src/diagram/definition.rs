//! A layout definition (`dgm:layoutDef`): the tree of shapes a layout
//! makes, for which points it makes them, and the numbers that size and
//! place them. A definition is a file's own or one of zcel's.

use crate::shape::geometry::Geometry;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Definition {
    pub id: String,
    pub root: LayoutNode,
}

/// A shape, or a frame that holds others.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutNode {
    pub name: String,
    pub style: Option<String>,
    /// Children are drawn from the last to the first.
    pub backwards: bool,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Node(LayoutNode),
    ForEach(ForEach),
    /// The items of the first case that holds.
    Choose(Vec<(Option<Test>, Vec<Item>)>),
    Algorithm(Algorithm),
    Shape(ShapeRule),
    Shows(Select),
    Constraints(Vec<Constraint>),
    Rules(Vec<Rule>),
    /// `dgm:varLst`: `dir`, `hierBranch` and the like.
    Settings(Vec<(String, String)>),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ForEach {
    pub name: String,
    /// The name of another whose items it has.
    pub like: Option<String>,
    pub select: Select,
    pub items: Vec<Item>,
}

/// A way from one point to others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Axis {
    #[default]
    None,
    Itself,
    Child,
    Descendant,
    DescendantOrSelf,
    Parent,
    Ancestor,
    AncestorOrSelf,
    NextSiblings,
    PreviousSiblings,
    Following,
    Preceding,
    Root,
}

impl Axis {
    pub fn from_name(name: &str) -> Self {
        match name {
            "self" => Self::Itself,
            "ch" => Self::Child,
            "des" => Self::Descendant,
            "desOrSelf" => Self::DescendantOrSelf,
            "par" => Self::Parent,
            "ancst" => Self::Ancestor,
            "ancstOrSelf" => Self::AncestorOrSelf,
            "followSib" => Self::NextSiblings,
            "precedSib" => Self::PreviousSiblings,
            "follow" => Self::Following,
            "preced" => Self::Preceding,
            "root" => Self::Root,
            _ => Self::None,
        }
    }
}

/// Which points an axis lets through (`ST_ElementType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    All,
    Doc,
    /// A node, an assistant too.
    Node,
    /// A node that is no assistant.
    Normal,
    /// Whatever is no such node.
    NotNormal,
    Assistant,
    ParTrans,
    SibTrans,
    /// A shape, which no axis leads to.
    Pres,
}

impl Sort {
    pub fn from_name(name: &str) -> Self {
        match name {
            "doc" => Self::Doc,
            "node" => Self::Node,
            "norm" | "nonAsst" => Self::Normal,
            "nonNorm" => Self::NotNormal,
            "asst" => Self::Assistant,
            "parTrans" => Self::ParTrans,
            "sibTrans" => Self::SibTrans,
            "pres" => Self::Pres,
            _ => Self::All,
        }
    }
}

/// One step of a way through the points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub axis: Axis,
    pub sort: Sort,
    /// Which of them to begin with, 1 being the first and -1 the last.
    pub start: i32,
    /// How many, 0 for all.
    pub count: u32,
    pub every: i32,
    /// Whether what leads on from the last sibling is left out.
    pub hide_last: bool,
}

impl Default for Step {
    fn default() -> Self {
        Self {
            axis: Axis::None,
            sort: Sort::All,
            start: 1,
            count: 0,
            every: 1,
            hide_last: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Select(pub Vec<Step>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    Count,
    Position,
    PositionFromEnd,
    IsEven,
    IsOdd,
    Setting,
    Depth,
    MostDepth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    Equal,
    NotEqual,
    Greater,
    Less,
    AtLeast,
    AtMost,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Test {
    pub select: Select,
    pub function: Function,
    /// The setting [`Function::Setting`] reads.
    pub setting: String,
    pub compare: Compare,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Way {
    /// Each child where its own numbers have it.
    #[default]
    Composite,
    /// In a row or a column.
    Line,
    /// In rows, as many in each as fit.
    Snake,
    /// About a middle.
    Cycle,
    HierarchyRoot,
    HierarchyChildren,
    Pyramid,
    /// A line or an arrow between two others.
    Connector,
    Space,
    Text,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Algorithm {
    pub way: Way,
    pub params: Vec<(String, String)>,
}

impl Algorithm {
    pub fn param(&self, name: &str) -> Option<&str> {
        let found = self.params.iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value.as_str())
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        let value: f64 = self.param(name)?.parse().ok()?;
        value.is_finite().then_some(value)
    }
}

/// The form of a shape.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShapeRule {
    /// A preset, or `conn` for what the connector's way makes; none for a
    /// frame that is not drawn.
    pub form: Option<String>,
    pub adjusts: Vec<(u32, f64)>,
    /// In degrees clockwise.
    pub turn: f64,
    /// Drawn above (or below) its place among the others by so many.
    pub raise: i32,
    /// Not drawn, though its text is.
    pub hidden: bool,
}

impl ShapeRule {
    /// The preset in the size of the shape, unless it is a connector or
    /// none.
    pub fn geometry(&self) -> Option<Geometry> {
        let name = self.form.as_deref().filter(|f| *f != "conn")?;
        Some(geometry(name, &self.adjusts))
    }
}

/// A preset with adjustments by their number, 1 the first.
pub(crate) fn geometry(name: &str, adjusts: &[(u32, f64)]) -> Geometry {
    let angles = matches!(
        name,
        "arc" | "blockArc" | "chord" | "pie" | "circularArrow" | "leftCircularArrow"
    );
    let names = Geometry::preset(name).adjust_names();
    let named = adjusts.iter().filter_map(|(n, value)| {
        let key = names.get((*n as usize).checked_sub(1)?)?.clone();
        // Angles are in degrees, all else in shares.
        let is_angle = angles
            && match name {
                "blockArc" => *n < 3,
                "circularArrow" | "leftCircularArrow" => matches!(n, 2..=4),
                _ => true,
            };
        Some((key, value * if is_angle { 60_000. } else { 100_000. }))
    });
    Geometry::Preset {
        name: name.to_owned(),
        adjusts: named.collect(),
    }
}

/// Which shapes a constraint is about, or takes its number from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reach {
    #[default]
    Itself,
    Children,
    Descendants,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Target {
    pub reach: Reach,
    /// Empty for whatever name.
    pub name: String,
    pub sort: Sort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Relation {
    #[default]
    None,
    /// Of all the shapes it is about alike.
    Equal,
    AtLeast,
    AtMost,
}

/// What a constraint gives a number to (`ST_ConstraintType`). Lengths are
/// in millimetres, sizes of text and margins in points.
macro_rules! quantities {
    ($($name:ident $text:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Quantity { $($name,)* }

        impl Quantity {
            pub(crate) const ALL: &[Self] = &[$(Self::$name,)*];
            pub(crate) const COUNT: usize = Self::ALL.len();

            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($text => Some(Self::$name),)*
                    _ => None,
                }
            }
        }
    };
}

quantities! {
    Width "w", Height "h", Left "l", Top "t", Right "r", Bottom "b",
    CenterX "ctrX", CenterY "ctrY",
    WidthOff "wOff", HeightOff "hOff", LeftOff "lOff", TopOff "tOff",
    RightOff "rOff", BottomOff "bOff", CenterXOff "ctrXOff", CenterYOff "ctrYOff",
    LeftMargin "lMarg", TopMargin "tMarg", RightMargin "rMarg", BottomMargin "bMarg",
    BeginMargin "begMarg", EndMargin "endMarg",
    FirstSize "primFontSz", SecondSize "secFontSz",
    Space "sp", SiblingSpace "sibSp", SecondSiblingSpace "secSibSp",
    BeginPad "begPad", EndPad "endPad", Distance "connDist", BendDistance "bendDist",
    Diameter "diam", StemThickness "stemThick",
    ArrowWidth "wArH", ArrowHeight "hArH", AlignOff "alignOff",
    PyramidAccent "pyraAcctRatio",
    UserA "userA", UserB "userB", UserC "userC", UserD "userD", UserE "userE",
    UserF "userF", UserG "userG", UserH "userH", UserI "userI", UserJ "userJ",
    UserK "userK", UserL "userL", UserM "userM", UserN "userN", UserO "userO",
    UserP "userP", UserQ "userQ", UserR "userR", UserS "userS", UserT "userT",
    UserU "userU", UserV "userV", UserW "userW", UserX "userX", UserY "userY",
    UserZ "userZ",
}

impl Quantity {
    pub(crate) fn is_size_of_text(self) -> bool {
        matches!(self, Self::FirstSize | Self::SecondSize)
    }

    pub(crate) fn is_margin(self) -> bool {
        matches!(
            self,
            Self::LeftMargin | Self::TopMargin | Self::RightMargin | Self::BottomMargin
        )
    }

    /// Whether it grows and shrinks with the shapes.
    pub(crate) fn is_length(self) -> bool {
        !self.is_size_of_text() && !self.is_margin() && self != Self::PyramidAccent
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Constraint {
    pub what: Quantity,
    pub of: Target,
    pub relation: Relation,
    /// The number itself, or what it is a share of.
    pub from: Option<(Quantity, Target)>,
    pub value: f64,
    pub factor: f64,
}

/// What may give way, in turn, when text does not fit its shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub what: Quantity,
    pub of: Target,
    /// How far it may go; infinite for as far as it takes.
    pub value: Option<f64>,
    /// The constraint's factor may become this instead.
    pub factor: Option<f64>,
}
