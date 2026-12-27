//! The text of a shape: its paragraphs and runs, broken into lines in the
//! shape's text rectangle and set the way Excel sets them. What Excel does
//! was measured on the PDF it makes of `shapes.xlsx`
//! (`tools/oracle/windows/make-shapes.ps1`).

use super::color::{Rgba, ShapeColor};
use super::effect::Effects;
use super::letters::{self, Budget, Set, Strip};
use super::mark::{Affine, Mark, Point};
use super::warp::Warp;
use super::{EMU, Look};
use crate::math::layout::{self, Laid};
use crate::math::{Equation, Justify};
use crate::print::Font;
use std::sync::Arc;

/// Pixels at 96 dpi to the point.
const POINT: f64 = 4. / 3.;
/// Where tabs stop when a paragraph sets none, in pixels (an inch).
const TAB: f64 = 96.;
/// The most lines a text is set in: beyond any text a shape holds, and
/// within what there is memory for.
const MOST_LINES: usize = 100_000;
/// Raised and lowered text is set at this share of its size.
const SCRIPT: f64 = 2. / 3.;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    /// To both sides, but for the last line.
    Justify,
    /// To both sides, the last line too.
    Distribute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAnchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Which way lines run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextWay {
    #[default]
    Across,
    /// Turned a quarter clockwise, the first line at the right.
    Down,
    /// Turned a quarter the other way, the first line at the left.
    Up,
    /// Upright letters one under another.
    Stacked,
}

/// A distance between lines: a share of the line, or points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spacing {
    Share(f64),
    Points(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Bullet {
    Char(String),
    /// The numbering DrawingML names (`arabicPeriod`), and where it
    /// starts.
    Number(String, u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
}

/// How a run of text looks.
#[derive(Debug, Clone, PartialEq)]
pub struct RunLook {
    /// A font's name, or `+mj-lt` or `+mn-lt` for the theme's heading or
    /// body font; the shape's style decides when there is none.
    pub family: Option<String>,
    /// In points.
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    pub strike: bool,
    /// The shape's style decides when there is none.
    pub color: Option<ShapeColor>,
    /// What the file says the letters are painted with. `color` is one
    /// colour of it, for where letters are drawn in one.
    /// Shared, as all the runs a list style speaks for have it.
    pub fill: Option<Arc<super::Fill>>,
    /// The line around the letters.
    pub outline: Option<Arc<super::LineLook>>,
    /// Shadows, glows and reflections of the letters themselves.
    pub effects: Effects,
    /// How far it is raised, as a share of its size; lowered when below
    /// zero.
    pub raised: f64,
    /// Extra space between characters, in points.
    pub spacing: f64,
    pub capitals: bool,
}

impl Default for RunLook {
    fn default() -> Self {
        Self {
            family: None,
            size: 18.,
            bold: false,
            italic: false,
            underline: Underline::None,
            strike: false,
            color: None,
            fill: None,
            outline: None,
            effects: Effects::default(),
            raised: 0.,
            spacing: 0.,
            capitals: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    /// A line break is `\n`, and a tab `\t`. For an equation, its linear
    /// form between the marks of [`crate::math::linear`].
    pub text: String,
    pub look: RunLook,
    /// The equation the run is, in the size and colour of `look`.
    pub math: Option<Arc<Equation>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    pub align: TextAlign,
    /// Indents in EMU: of the whole paragraph from the left and right, and
    /// of its first line from there.
    pub left: i64,
    pub right: i64,
    pub first: i64,
    pub before: Spacing,
    pub after: Spacing,
    pub line: Spacing,
    pub bullet: Option<Bullet>,
    pub bullet_font: Option<String>,
    pub runs: Vec<TextRun>,
    /// The look of what would be typed at its end, which an empty
    /// paragraph's height is of.
    pub end: RunLook,
}

impl Default for Paragraph {
    fn default() -> Self {
        Self {
            align: TextAlign::Left,
            left: 0,
            right: 0,
            first: 0,
            before: Spacing::Points(0.),
            after: Spacing::Points(0.),
            line: Spacing::Share(1.),
            bullet: None,
            bullet_font: None,
            runs: Vec::new(),
            end: RunLook::default(),
        }
    }
}

/// What is done when the text and its shape are not of a size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextFit {
    #[default]
    None,
    /// The text is made smaller.
    Shrink,
    /// The shape is made as high as the text (Resize shape to fit text).
    Grow,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextBody {
    pub paragraphs: Vec<Paragraph>,
    /// Left, top, right and bottom, in EMU.
    pub insets: [i64; 4],
    pub anchor: TextAnchor,
    /// Whether the lines are centred as one block, whatever their own
    /// alignment.
    pub centered: bool,
    pub way: TextWay,
    pub wrap: bool,
    pub fit: TextFit,
    /// What fitting the text to the shape made its size and its line
    /// spacing: shares of what the runs say.
    pub font_scale: f64,
    pub line_scale: f64,
    pub columns: u32,
    /// Between columns, in EMU.
    pub column_gap: i64,
    /// Whether lines that do not fit are left out, and what sticks out at
    /// the sides cut off.
    pub clip_down: bool,
    pub clip_across: bool,
    /// Degrees clockwise the text is turned besides the shape.
    pub turned: f64,
    /// Whether the text stays level when the shape is turned.
    pub upright: bool,
    /// The transform its lines are put through, unless it is none.
    pub warp: Option<Warp>,
}

impl Default for TextBody {
    fn default() -> Self {
        Self {
            paragraphs: Vec::new(),
            insets: [91_440, 45_720, 91_440, 45_720],
            anchor: TextAnchor::Top,
            centered: false,
            way: TextWay::Across,
            wrap: true,
            fit: TextFit::None,
            font_scale: 1.,
            line_scale: 1.,
            columns: 1,
            column_gap: 0,
            clip_down: false,
            clip_across: false,
            turned: 0.,
            upright: false,
            warp: None,
        }
    }
}

/// An equation of a shape's text as it was drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedEquation {
    /// Which of the text's equations, counted from none.
    pub index: usize,
    /// The way from the left end of its baseline to where the shape is
    /// drawn.
    pub to: Affine,
    pub laid: Laid,
    pub color: Rgba,
    /// What was drawn of it, to tell it from the letters about it.
    pub marks: Vec<Mark>,
}

impl TextBody {
    /// The text as it is typed in, a line to a paragraph: each equation
    /// as its tree between the marks of [`crate::math::edit`], where
    /// [`Self::plain`] has its linear form.
    pub fn typed(&self) -> String {
        let line = |p: &Paragraph| -> String {
            let runs = p.runs.iter().map(|r| match &r.math {
                Some(equation) => crate::math::edit::zone(equation),
                None => r.text.clone(),
            });
            runs.collect()
        };
        let lines: Vec<String> = self.paragraphs.iter().map(line).collect();
        lines.join("\n")
    }

    /// The text, a line to a paragraph.
    pub fn plain(&self) -> String {
        self.paragraphs
            .iter()
            .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.paragraphs
            .iter()
            .all(|p| p.runs.iter().all(|r| r.text.is_empty()))
    }

    /// The same text box showing `text`, in the look its first run has.
    #[must_use]
    pub fn with_text(&self, text: &str) -> Self {
        let mut out = self.clone();
        let first = out.paragraphs.first().cloned().unwrap_or_default();
        let look = first
            .runs
            .first()
            .map_or_else(|| first.end.clone(), |r| r.look.clone());
        out.paragraphs = vec![Paragraph {
            runs: vec![TextRun {
                text: text.to_owned(),
                look,
                math: None,
            }],
            ..first
        }];
        out
    }
}

/// A run's look with everything decided.
#[derive(Clone)]
pub(super) struct Face {
    pub font: Font,
    pub color: Rgba,
    pub spacing: f64,
    /// What else there is to its letters.
    pub style: letters::Style,
    /// How far the font reaches above its baseline.
    pub reach: f64,
    /// How far above the baseline it is set, in pixels.
    rise: f64,
    underline: Underline,
    strike: bool,
    /// Of the font at its full size, raised text taking the line its own
    /// size would.
    ascent: f64,
    height: f64,
}

/// A stretch of one run between places a line can break.
#[derive(Clone)]
struct Piece {
    face: usize,
    text: String,
    width: f64,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Letters, which stay with the letters next to them.
    Word,
    /// A character a line can break on either side of.
    Loose,
    Space,
    Tab,
    Break,
    /// An equation, by its place among those laid out.
    Math(usize),
}

/// A line set: its pieces with where each starts, and how tall it is.
#[derive(Default)]
struct Line {
    pieces: Vec<(f64, Piece)>,
    /// From the column's top to the line's, set as lines are put down.
    top: f64,
    height: f64,
    ascent: f64,
    align: TextAlign,
    /// Where it may start and how wide it may be.
    left: f64,
    room: f64,
    width: f64,
    /// The last of its paragraph, or before a break.
    last: bool,
    before: f64,
    after: f64,
}

/// Draws `body` in the rectangle `rect` (left, top, right, bottom) of a
/// shape, `place` taking the shape's own plane to where it shows.
pub(super) fn draw(body: &TextBody, rect: [f64; 4], place: Affine, look: &Look<'_>) -> Vec<Mark> {
    if body.is_empty() {
        return Vec::new();
    }
    let [l, t, r, b] = body.insets.map(|v| v as f64 / EMU);
    let (width, height) = (rect[2] - rect[0], rect[3] - rect[1]);
    let center = Affine::translate(rect[0] + width / 2., rect[1] + height / 2.);
    // The plane the lines are level in: its size, its insets, and how it
    // is turned about the rectangle's middle.
    let (w, h, insets, turn) = match body.way {
        TextWay::Across | TextWay::Stacked => (width, height, [l, t, r, b], 0.),
        TextWay::Down => (height, width, [t, r, b, l], 90.),
        TextWay::Up => (height, width, [b, l, t, r], -90.),
    };
    let warp = body.warp.as_ref().filter(|w| w.is_known());
    // What is stretched over the shape has no room left at its sides.
    let insets = match warp {
        Some(_) => [0., insets[1], 0., insets[3]],
        None => insets,
    };
    let plane = Affine::translate(-w / 2., -h / 2.)
        .then(Affine::rotate(turn + body.turned))
        .then(center)
        .then(place);
    let room = (
        (w - insets[0] - insets[2]).max(1.),
        (h - insets[1] - insets[3]).max(1.),
    );
    // A line that follows a path is as long as it is.
    let single = warp.is_some_and(Warp::follows);
    let columns = if single { 1 } else { body.columns.max(1) };
    let gap = if columns > 1 {
        body.column_gap as f64 / EMU
    } else {
        0.
    };
    let column = ((room.0 - gap * f64::from(columns - 1)) / f64::from(columns)).max(1.);

    let mut faces = Vec::new();
    let mut maths = Vec::new();
    let mut lines = Vec::new();
    let mut numbers: Vec<(String, u32)> = Vec::new();
    for paragraph in &body.paragraphs {
        lay_out_paragraph(
            body,
            paragraph,
            if single { f64::MAX } else { column },
            look,
            (&mut faces, &mut maths),
            &mut numbers,
            &mut lines,
        );
    }
    // Down the first column, then the next.
    let tolerance = 0.5;
    let mut placed: Vec<(u32, Line)> = Vec::new();
    let (mut at, mut y, mut tallest) = (0, 0., 0f64);
    for mut line in lines {
        let top = if y == 0. { 0. } else { y + line.before };
        if top + line.height > room.1 + tolerance && y > 0. {
            if at + 1 < columns {
                at += 1;
                y = 0.;
            } else if body.clip_down {
                break;
            } else {
                y = top;
            }
        } else {
            y = top;
        }
        line.top = y;
        y += line.height;
        tallest = tallest.max(y);
        y += line.after;
        placed.push((at, line));
    }
    let down = match body.anchor {
        TextAnchor::Top => 0.,
        TextAnchor::Middle => (room.1 - tallest) / 2.,
        TextAnchor::Bottom => room.1 - tallest,
    };
    // Lines too tall for the shape stay in view from the first one on.
    let down = if body.clip_down { down.max(0.) } else { down };
    // Lines of text that does not wrap are placed about the whole text.
    let widest = placed
        .iter()
        .map(|(_, l)| l.left + l.width)
        .fold(0f64, f64::max);
    let block = if body.centered {
        (column - widest) / 2.
    } else {
        0.
    };
    let clip = body
        .clip_across
        .then(|| [(0., 0.), (w, 0.), (w, h), (0., h)].map(|p| plane.apply(p)));
    let mut out = Vec::new();
    let sets: Vec<Set> = placed
        .iter()
        .map(|(at, line)| {
            let origin = (
                insets[0] + f64::from(*at) * (column + gap) + block,
                insets[1] + down + line.top + line.ascent,
            );
            let line_room = if body.centered {
                widest - line.left
            } else if single {
                line.width
            } else {
                line.room
            };
            set_line(
                line,
                line_room,
                origin,
                (&faces, &maths),
                (plane, clip),
                look.equations,
                &mut out,
            )
        })
        .collect();
    if let Some(warp) = warp
        && out.is_empty()
        && let Some(warped) = letters::draw_warped(&sets, &faces, warp, (w, h), plane, look)
    {
        return warped;
    }
    let mut budget = Budget::default();
    for set in &sets {
        letters::draw(set, &faces, (plane, clip), look, &mut budget, &mut out);
    }
    out
}

/// The width and the height that hold all of `body`, in the plane its
/// lines are level in, with its margins, when that is `width` wide (which
/// text that does not wrap does not mind). Empty text is a line high.
pub(super) fn needed(body: &TextBody, width: f64, look: &Look<'_>) -> (f64, f64) {
    let [l, t, r, b] = body.insets.map(|v| v as f64 / EMU);
    let [l, t, r, b] = match body.way {
        TextWay::Across | TextWay::Stacked => [l, t, r, b],
        TextWay::Down => [t, r, b, l],
        TextWay::Up => [b, l, t, r],
    };
    let columns = f64::from(body.columns.max(1));
    let gap = body.column_gap as f64 / EMU * (columns - 1.);
    let column = ((width - l - r - gap) / columns).max(1.);
    let empty = [Paragraph {
        end: RunLook {
            size: 11.,
            ..RunLook::default()
        },
        ..Paragraph::default()
    }];
    let paragraphs = match body.paragraphs.is_empty() {
        true => &empty[..],
        false => &body.paragraphs[..],
    };
    let (mut faces, mut maths) = (Vec::new(), Vec::new());
    let (mut numbers, mut lines) = (Vec::new(), Vec::new());
    for paragraph in paragraphs {
        lay_out_paragraph(
            body,
            paragraph,
            column,
            look,
            (&mut faces, &mut maths),
            &mut numbers,
            &mut lines,
        );
    }
    let widest = lines.iter().map(|l| l.left + l.width).fold(0f64, f64::max);
    let (mut y, mut tallest) = (0., 0f64);
    for (n, line) in lines.iter().enumerate() {
        y += if n == 0 { 0. } else { line.before } + line.height;
        tallest = tallest.max(y);
        y += line.after;
    }
    // Columns share the lines as evenly as they go.
    (widest + l + r, tallest / columns + t + b)
}

/// Breaks a paragraph into lines `column` wide.
fn lay_out_paragraph(
    body: &TextBody,
    paragraph: &Paragraph,
    column: f64,
    look: &Look<'_>,
    (faces, maths): (&mut Vec<Face>, &mut Vec<Laid>),
    numbers: &mut Vec<(String, u32)>,
    out: &mut Vec<Line>,
) {
    let mut pieces: Vec<Piece> = Vec::new();
    let measure = |text: &str, face: &Face| {
        f64::from(look.measure.width(text, &face.font)) + face.spacing * text.chars().count() as f64
    };
    // An equation alone in its paragraph lies where it says, whatever the
    // paragraph does.
    let mut align = paragraph.align;
    for run in &paragraph.runs {
        if let Some(equation) = &run.math {
            let (face, laid) = set_equation(equation, &run.look, body.font_scale, look);
            if equation.display && paragraph.runs.len() == 1 {
                align = match equation.justify {
                    Justify::CenterGroup | Justify::Center => TextAlign::Center,
                    Justify::Left => TextAlign::Left,
                    Justify::Right => TextAlign::Right,
                };
            }
            pieces.push(Piece {
                face: faces.len(),
                text: String::new(),
                width: laid.width,
                kind: Kind::Math(maths.len()),
            });
            faces.push(face);
            maths.push(laid);
            continue;
        }
        let face = decide(&run.look, body.font_scale, look);
        let text = if run.look.capitals {
            run.text.to_uppercase()
        } else {
            run.text.clone()
        };
        for (text, kind) in cut(&text) {
            pieces.push(Piece {
                face: faces.len(),
                width: match kind {
                    Kind::Tab | Kind::Break => 0.,
                    _ => measure(&text, &face),
                },
                text,
                kind,
            });
        }
        faces.push(face);
    }
    let end = faces.len();
    faces.push(decide(&paragraph.end, body.font_scale, look));
    if body.way == TextWay::Stacked {
        // A line to a letter.
        pieces = pieces
            .iter()
            .filter(|p| matches!(p.kind, Kind::Word | Kind::Loose))
            .flat_map(|p| {
                p.text.chars().flat_map(|c| {
                    let text = c.to_string();
                    let width = measure(&text, &faces[p.face]);
                    let letter = Piece {
                        face: p.face,
                        text,
                        width,
                        kind: Kind::Word,
                    };
                    let next = Piece {
                        face: p.face,
                        text: String::new(),
                        width: 0.,
                        kind: Kind::Break,
                    };
                    [letter, next]
                })
            })
            .take(2 * MOST_LINES)
            .collect();
        pieces.pop();
    }

    let emu = |v: i64| v as f64 / EMU;
    let (left, first) = (emu(paragraph.left), emu(paragraph.first));
    let indent = |is_first: bool| (left + if is_first { first } else { 0. }).max(0.);
    let room = |is_first: bool| (column - indent(is_first) - emu(paragraph.right)).max(1.);
    let start = out.len();
    let new = |is_first: bool| Line {
        left: indent(is_first),
        room: room(is_first),
        align,
        ..Line::default()
    };
    let mut line = new(true);
    let mut x = 0.;

    // The bullet hangs in front of the text, which starts at the indent.
    match &paragraph.bullet {
        Some(bullet) if !paragraph.runs.is_empty() => {
            let text = match bullet {
                Bullet::Char(c) => {
                    numbers.clear();
                    c.clone()
                }
                Bullet::Number(kind, from) => {
                    let number = match numbers.iter_mut().find(|(k, _)| k == kind) {
                        Some((_, n)) => {
                            *n = n.saturating_add(1);
                            *n
                        }
                        None => {
                            numbers.push((kind.clone(), *from));
                            *from
                        }
                    };
                    numbered(kind, number)
                }
            };
            let first_look = &paragraph.runs[0].look;
            let mut face = decide(first_look, body.font_scale, look);
            // Numbers are in the text's own font, as Excel draws them.
            if let (Bullet::Char(_), Some(family)) = (bullet, &paragraph.bullet_font) {
                face.font.family = look.family(Some(family));
            }
            face.underline = Underline::None;
            face.strike = false;
            let width = measure(&text, &face);
            line.pieces.push((
                0.,
                Piece {
                    face: faces.len(),
                    text,
                    width,
                    kind: Kind::Word,
                },
            ));
            faces.push(face);
            x = if first < 0. && width <= -first {
                -first
            } else {
                width
            };
        }
        _ => numbers.clear(),
    }

    // Puts what is on the line down and starts the next.
    let finish = |line: &mut Line, last: bool, is_first: bool, out: &mut Vec<Line>| {
        line.last = last;
        let mut done = std::mem::replace(line, new(false));
        // Spaces at the end take no room.
        let solid = done
            .pieces
            .iter()
            .rposition(|(_, p)| p.kind != Kind::Space)
            .map_or(0, |i| i + 1);
        done.width = done.pieces[..solid].last().map_or(0., |(x, p)| x + p.width);
        done.pieces.truncate(solid);
        let (mut ascent, mut height) = (0f64, 0f64);
        for (_, piece) in &done.pieces {
            let face = &faces[piece.face];
            ascent = ascent.max(face.ascent);
            height = height.max(face.height - face.ascent);
        }
        if done.pieces.is_empty() {
            ascent = faces[end].ascent;
            height = faces[end].height - ascent;
        }
        height += ascent;
        let line_height = match paragraph.line {
            Spacing::Share(share) => height * share * body.line_scale,
            Spacing::Points(points) => points * POINT,
        };
        // A line of any height but its own has its baseline three
        // quarters down, whatever the font.
        done.ascent = if (line_height - height).abs() < 0.01 {
            ascent
        } else {
            line_height * 0.75
        };
        done.height = line_height;
        let gap = |s: Spacing| match s {
            Spacing::Share(share) => height * share,
            Spacing::Points(points) => points * POINT,
        };
        if is_first {
            done.before = gap(paragraph.before);
        }
        if last {
            done.after = gap(paragraph.after);
        }
        out.push(done);
    };

    let mut i = 0;
    // How much of the piece at `i` went onto lines before this one, in
    // bytes, and where the word that piece is in ends: neither is worked
    // out again for each line, since a file may hold one word of a
    // million letters in a shape one letter wide.
    let mut gone = 0;
    let mut word_end = 0;
    while i < pieces.len() && out.len() < MOST_LINES {
        let is_first = out.len() == start;
        let piece = &pieces[i];
        match piece.kind {
            Kind::Break => {
                finish(&mut line, true, is_first, out);
                // What follows is still the same paragraph.
                if let Some(done) = out.last_mut() {
                    done.after = 0.;
                }
                x = 0.;
                i += 1;
                continue;
            }
            Kind::Tab => {
                let from = line.left + x;
                x = ((from / TAB).floor() + 1.) * TAB - line.left;
                i += 1;
                continue;
            }
            Kind::Space => {
                line.pieces.push((x, piece.clone()));
                x += piece.width;
                i += 1;
                continue;
            }
            Kind::Word | Kind::Loose | Kind::Math(_) => {}
        }
        // A word goes on over runs.
        let mut to = i + 1;
        if piece.kind == Kind::Word {
            if word_end > i {
                to = word_end;
            }
            while pieces.get(to).is_some_and(|p| p.kind == Kind::Word)
                && !pieces[to - 1].text.ends_with('-')
            {
                to += 1;
            }
            word_end = to;
        }
        // As much of it as shows whether it is too wide.
        let mut wide = 0.;
        for piece in &pieces[i..to] {
            wide += piece.width;
            if x + wide > line.room + 0.01 {
                break;
            }
        }
        let empty = !line.pieces.iter().any(|(_, p)| p.kind != Kind::Space);
        if body.wrap && x + wide > line.room + 0.01 {
            if !empty {
                finish(&mut line, false, is_first, out);
                x = 0.;
                continue;
            }
            let left = &pieces[i].text[gone..];
            if x + pieces[i].width > line.room + 0.01 && left.chars().nth(1).is_some() {
                // A word wider than the line is cut where it must be.
                let mut fits = 0;
                let mut width = 0.;
                for (at, c) in left.char_indices() {
                    let next = measure(&c.to_string(), &faces[pieces[i].face]);
                    if x + width + next > line.room && at > 0 {
                        break;
                    }
                    width += next;
                    fits = at + c.len_utf8();
                }
                let cut = Piece {
                    width,
                    text: left[..fits].to_owned(),
                    ..pieces[i]
                };
                let is_whole = fits == left.len();
                line.pieces.push((x, cut));
                x += width;
                if is_whole {
                    i += 1;
                    gone = 0;
                } else {
                    // The rest of it is the piece from here on.
                    pieces[i].width -= width;
                    gone += fits;
                    finish(&mut line, false, is_first, out);
                    x = 0.;
                }
                continue;
            }
        }
        for piece in &pieces[i..to] {
            let mut piece = piece.clone();
            if gone > 0 {
                piece.text.drain(..gone);
                gone = 0;
            }
            let at = x;
            x += piece.width;
            line.pieces.push((at, piece));
        }
        i = to;
    }
    let is_first = out.len() == start;
    finish(&mut line, true, is_first, out);
}

/// Where the stretches of a line go. The equations in it are drawn right
/// away.
fn set_line(
    line: &Line,
    room: f64,
    (x, y): Point,
    (faces, maths): (&[Face], &[Laid]),
    (plane, clip): (Affine, Option<[Point; 4]>),
    noted: Option<&std::cell::RefCell<Vec<PlacedEquation>>>,
    out: &mut Vec<Mark>,
) -> Set {
    let slack = room - line.width;
    let spaces = line
        .pieces
        .iter()
        .filter(|(_, p)| p.kind == Kind::Space)
        .map(|(_, p)| p.text.chars().count())
        .sum::<usize>();
    let stretched = match line.align {
        TextAlign::Justify => !line.last,
        TextAlign::Distribute => true,
        _ => false,
    } && spaces > 0
        && slack > 0.;
    let shift = match line.align {
        TextAlign::Center => slack / 2.,
        TextAlign::Right => slack,
        _ => 0.,
    };
    let each = if stretched { slack / spaces as f64 } else { 0. };
    let mut added = 0.;
    // Pieces of one run side by side are drawn as one.
    let mut runs: Vec<(f64, f64, usize, String)> = Vec::new();
    let left = x + line.left + shift;
    for (at, piece) in &line.pieces {
        let at = at + added;
        if piece.kind == Kind::Space {
            added += each * piece.text.chars().count() as f64;
        }
        if let Kind::Math(n) = piece.kind {
            let to = Affine::translate(left + at, y).then(plane);
            let marks = maths[n].placed(to, clip);
            if let Some(noted) = noted {
                noted.borrow_mut().push(PlacedEquation {
                    index: n,
                    to,
                    laid: maths[n].clone(),
                    color: faces[piece.face].color,
                    marks: marks.clone(),
                });
            }
            out.extend(marks);
            continue;
        }
        let end = at + piece.width + if piece.kind == Kind::Space { each } else { 0. };
        match runs.last_mut() {
            Some((_, to, face, text))
                if *face == piece.face && !stretched && (*to - at).abs() < 0.01 =>
            {
                text.push_str(&piece.text);
                *to = end;
            }
            _ => runs.push((at, end, piece.face, piece.text.clone())),
        }
    }
    let strip = |(from, to, face, text): (f64, f64, usize, String)| {
        let look = &faces[face];
        let baseline = y - look.rise;
        let size = f64::from(look.font.size);
        let rule = |up: f64| (baseline - up, (size * 0.065).max(0.6));
        let mut rules = match look.underline {
            Underline::None => Vec::new(),
            Underline::Single => vec![rule(-size * 0.108)],
            Underline::Double => vec![rule(-size * 0.07), rule(-size * 0.19)],
        };
        if look.strike {
            rules.push(rule(size * 0.28));
        }
        Strip {
            face,
            text,
            from: left + from,
            to: left + to,
            baseline,
            rules,
        }
    };
    Set {
        left,
        top: y - line.ascent,
        width: line.width + if stretched { slack } else { 0. },
        height: line.height,
        ascent: line.ascent,
        lean: match line.align {
            TextAlign::Center => 0.5,
            TextAlign::Right => 1.,
            _ => 0.,
        },
        strips: runs.into_iter().map(strip).collect(),
    }
}

fn decide(run: &RunLook, scale: f64, look: &Look<'_>) -> Face {
    let full = run.size * scale * POINT;
    let mut font = Font {
        family: look.family(run.family.as_deref()),
        size: full as f32,
        bold: run.bold,
        italic: run.italic,
    };
    let (ascent, height) = (
        f64::from(look.measure.line_ascent(&font)),
        f64::from(look.measure.line_height(&font)),
    );
    let reach = f64::from(look.measure.ascent(&font));
    if run.raised != 0. {
        font.size = (full * SCRIPT) as f32;
    }
    Face {
        font,
        color: run
            .color
            .as_ref()
            .map_or(look.text, |c| c.resolve(look.colors, look.text)),
        spacing: run.spacing * scale * POINT,
        style: letters::style(run),
        reach,
        rise: run.raised * full,
        underline: run.underline,
        strike: run.strike,
        ascent,
        height,
    }
}

/// An equation set in a run's size and colour, and the room it takes on a
/// line: as much as text of that size at least.
fn set_equation(equation: &Equation, run: &RunLook, scale: f64, look: &Look<'_>) -> (Face, Laid) {
    // The line is measured in the shape's own font: a font of mathematics
    // says of its lines only how tall its tallest signs are.
    let text = RunLook {
        family: None,
        raised: 0.,
        ..run.clone()
    };
    let mut face = decide(&text, scale, look);
    let text_font = face.font.family.clone();
    let laid = layout::lay_out(
        equation,
        &layout::Setting {
            measure: look.measure,
            size: f64::from(face.font.size),
            color: face.color,
            math_font: layout::math_font(look.measure),
            text_font: &text_font,
        },
    );
    let below = (face.height - face.ascent).max(laid.descent);
    face.ascent = face.ascent.max(laid.ascent);
    face.height = face.ascent + below;
    face.underline = Underline::None;
    face.strike = false;
    (face, laid)
}

/// How wide `word` is in one look, in pixels.
pub(super) fn word_width(word: &str, run: &RunLook, scale: f64, look: &Look<'_>) -> f64 {
    let face = decide(run, scale, look);
    let loose = face.spacing * word.chars().count() as f64;
    f64::from(look.measure.width(word, &face.font)) + loose
}

/// Whether a line can break before and after `c` without a space, as
/// among Chinese and Japanese characters.
fn is_loose(c: char) -> bool {
    matches!(u32::from(c),
        0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFF60 | 0x20000..=0x3FFFF)
}

/// `text` in the pieces lines are made of. A hyphen ends a piece.
fn cut(text: &str) -> Vec<(String, Kind)> {
    let mut out: Vec<(String, Kind)> = Vec::new();
    for c in text.chars() {
        let kind = match c {
            '\n' | '\u{b}' | '\r' => Kind::Break,
            '\t' => Kind::Tab,
            ' ' => Kind::Space,
            c if is_loose(c) => Kind::Loose,
            _ => Kind::Word,
        };
        match out.last_mut() {
            Some((last, was))
                if *was == kind
                    && (kind == Kind::Space || (kind == Kind::Word && !last.ends_with('-'))) =>
            {
                last.push(c);
            }
            _ => out.push((c.to_string(), kind)),
        }
    }
    out
}

/// `n` as the numbering DrawingML calls `kind` writes it.
fn numbered(kind: &str, n: u32) -> String {
    let (digits, around) = ["alphaLc", "alphaUc", "romanLc", "romanUc", "arabic"]
        .iter()
        .find_map(|d| Some((*d, kind.strip_prefix(d)?)))
        .unwrap_or(("arabic", "Period"));
    let text = match digits {
        "alphaLc" => letters(n).to_lowercase(),
        "alphaUc" => letters(n),
        "romanLc" => roman(n).to_lowercase(),
        "romanUc" => roman(n),
        _ => n.to_string(),
    };
    match around {
        "ParenBoth" => format!("({text})"),
        "ParenR" => format!("{text})"),
        "Plain" => text,
        _ => format!("{text}."),
    }
}

fn letters(n: u32) -> String {
    // A to Z, then AA to ZZ, each letter twice.
    let n = n.max(1) - 1;
    let letter = char::from(b'A' + (n % 26) as u8);
    std::iter::repeat_n(letter, (n / 26 + 1).min(10) as usize).collect()
}

fn roman(mut n: u32) -> String {
    let mut out = String::new();
    for (value, word) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= value && out.len() < 40 {
            out.push_str(word);
            n -= value;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::print::ApproxMeasure;

    /// Every character of `ApproxMeasure` is half its size wide, so at 12
    /// points one is 8 pixels.
    fn set(body: &TextBody, w: f64, h: f64) -> Vec<(String, i64, i64)> {
        let look = Look {
            measure: &ApproxMeasure,
            colors: &[],
            major: "Head",
            minor: "Body",
            family: None,
            text: Rgba::BLACK,
            equations: None,
        };
        draw(body, [0., 0., w, h], Affine::IDENTITY, &look)
            .into_iter()
            .filter_map(|m| match m {
                Mark::Text { text, place, .. } => {
                    Some((text, place.e.round() as i64, place.f.round() as i64))
                }
                _ => None,
            })
            .collect()
    }

    fn body(text: &str) -> TextBody {
        let look = RunLook {
            size: 12.,
            ..RunLook::default()
        };
        TextBody {
            paragraphs: text
                .split('|')
                .map(|t| Paragraph {
                    runs: vec![TextRun {
                        text: t.to_owned(),
                        look: look.clone(),
                        math: None,
                    }],
                    end: look.clone(),
                    ..Paragraph::default()
                })
                .collect(),
            insets: [0; 4],
            ..TextBody::default()
        }
    }

    fn words(of: &[(String, i64, i64)]) -> Vec<&str> {
        of.iter().map(|(t, _, _)| t.trim_end()).collect()
    }

    #[test]
    fn lines_break_between_words_and_long_words_where_they_must() {
        let lines = set(&body("one two three"), 64., 200.);
        assert_eq!(words(&lines), ["one two", "three"]);
        // A line is 1.22 of its size, its baseline 0.8 down.
        assert_eq!((lines[0].2, lines[1].2), (13, 32));
        assert_eq!(
            words(&set(&body("abcdefghij kl"), 64., 200.)),
            ["abcdefgh", "ij kl"]
        );
        assert_eq!(words(&set(&body("ab-cd-ef"), 48., 200.)), ["ab-cd-", "ef"]);
        let wide = TextBody {
            wrap: false,
            ..body("one two three")
        };
        assert_eq!(words(&set(&wide, 64., 200.)), ["one two three"]);
    }

    /// One word of hundreds of thousands of letters in a shape a letter
    /// wide is cut letter by letter without being copied whole each
    /// time, and is set in no more lines than a text has.
    #[test]
    fn a_word_of_any_length_is_cut_in_reasonable_time() {
        assert_eq!(
            words(&set(&body("abcdefg hi"), 24., 200.)),
            ["abc", "def", "g", "hi"]
        );
        let started = std::time::Instant::now();
        let long = body(&"a".repeat(400_000));
        assert_eq!(set(&long, 8., 200.).len(), MOST_LINES);
        // In many runs, which are one word too.
        let mut runs = body("ab");
        let run = runs.paragraphs[0].runs[0].clone();
        runs.paragraphs[0].runs = vec![run; 100_000];
        assert!(set(&runs, 8., 200.).len() >= 2);
        let stacked = TextBody {
            way: TextWay::Stacked,
            ..body(&"a".repeat(400_000))
        };
        assert!(set(&stacked, 8., 200.).len() <= MOST_LINES + 1);
        assert!(started.elapsed() < std::time::Duration::from_secs(60));
    }

    #[test]
    fn a_word_in_two_looks_is_not_broken_between_them() {
        let mut text = body("aa bb");
        text.paragraphs[0].runs.push(TextRun {
            text: "cc dd".into(),
            look: RunLook {
                size: 12.,
                bold: true,
                ..RunLook::default()
            },
            math: None,
        });
        assert_eq!(words(&set(&text, 50., 200.)), ["aa", "bb", "cc", "dd"]);
        let lines = set(&text, 50., 200.);
        assert_eq!(lines[1].2, lines[2].2, "bbcc is one word");
    }

    #[test]
    fn lines_are_aligned_and_anchored() {
        let mut text = body("ab cd ef");
        text.paragraphs[0].align = TextAlign::Center;
        text.anchor = TextAnchor::Bottom;
        let lines = set(&text, 48., 100.);
        assert_eq!(lines[0].1, 4);
        assert_eq!(lines[1].1, 16);
        assert_eq!(
            lines[1].2,
            (100. - 16. * 1.22 + 16. * 0.8f64).round() as i64
        );
        text.paragraphs[0].align = TextAlign::Justify;
        let lines = set(&text, 48., 100.);
        assert_eq!(words(&lines), ["ab", "cd", "ef"]);
        assert_eq!((lines[1].1, lines[2].1), (32, 0), "but for the last line");
    }

    #[test]
    fn text_turned_down_starts_at_the_top_right() {
        let mut text = body("ab");
        text.way = TextWay::Down;
        let lines = set(&text, 100., 60.);
        assert_eq!((lines[0].1, lines[0].2), (100 - 13, 0));
        text.way = TextWay::Up;
        let lines = set(&text, 100., 60.);
        assert_eq!((lines[0].1, lines[0].2), (13, 60));
    }

    #[test]
    fn lines_that_do_not_fit_are_left_out_or_go_to_the_next_column() {
        let mut text = body("one|two|three");
        text.clip_down = true;
        assert_eq!(words(&set(&text, 100., 45.)), ["one", "two"]);
        text.columns = 2;
        let lines = set(&text, 100., 45.);
        assert_eq!(words(&lines), ["one", "two", "three"]);
        assert_eq!((lines[2].1, lines[2].2), (50, 13));
        assert_eq!(words(&set(&text, 100., 5.)).len(), 2, "a line a column");
    }

    #[test]
    fn numbers_count_on_and_their_text_hangs() {
        let mut text = body("one|two");
        for p in &mut text.paragraphs {
            p.bullet = Some(Bullet::Number("alphaLcParenR".into(), 3));
            p.left = 32 * 9525;
            p.first = -32 * 9525;
        }
        let lines = set(&text, 200., 100.);
        assert_eq!(words(&lines), ["c)", "one", "d)", "two"]);
        assert_eq!((lines[0].1, lines[1].1), (0, 32));
        assert_eq!(numbered("romanUcPeriod", 14), "XIV.");
        assert_eq!(numbered("arabicParenBoth", 2), "(2)");
        assert_eq!(numbered("alphaUcPlain", 28), "BB");
    }

    #[test]
    fn numbers_stop_at_the_greatest() {
        let mut text = body("one|two");
        for p in &mut text.paragraphs {
            p.bullet = Some(Bullet::Number("arabicPlain".into(), u32::MAX));
        }
        let lines = set(&text, 400., 100.);
        assert_eq!(words(&lines), ["4294967295", "one", "4294967295", "two"]);
    }

    #[test]
    fn an_equation_stands_in_its_line_and_alone_in_the_middle() {
        use crate::math::{Element, FractionKind, Run};
        let run = |text: &str| Element::Run(Run::new(text));
        let equation = |display: bool| {
            Arc::new(Equation {
                display,
                row: vec![Element::Fraction {
                    kind: FractionKind::Bar,
                    num: vec![run("a")],
                    den: vec![run("b")],
                }],
                ..Equation::default()
            })
        };
        // Between two words, in a line that is tall enough for it.
        let mut text = body("in  it|next");
        let look = text.paragraphs[0].runs[0].look.clone();
        text.paragraphs[0].runs[0].text = "in ".into();
        text.paragraphs[0].runs.push(TextRun {
            text: crate::math::linear::zone(&equation(false)),
            look: look.clone(),
            math: Some(equation(false)),
        });
        text.paragraphs[0].runs.push(TextRun {
            text: " it".into(),
            look: look.clone(),
            math: None,
        });
        let drawn = set(&text, 400., 200.);
        let at = |text: &str| drawn.iter().find(|t| t.0.trim() == text).unwrap().clone();
        // The fraction's parts are script size: 16 * 0.73 / 2 wide, in a
        // box with a little air; the line's baseline is under the
        // numerator and the next line under the denominator.
        let (num, den) = (at("a"), at("b"));
        assert!(num.1 > 24 && num.1 < 32 && num.1 == den.1);
        assert!(num.2 < at("in").2 && den.2 > at("in").2);
        assert!(at("it").1 > num.1 + 6);
        assert_eq!(at("in").2, at("it").2);
        assert!(at("next").2 > den.2);
        // Alone in its paragraph a display equation is in the middle,
        // though the paragraph starts at the left.
        let mut alone = body("x");
        alone.paragraphs[0].runs[0] = TextRun {
            text: crate::math::linear::zone(&equation(true)),
            look,
            math: Some(equation(true)),
        };
        let drawn = set(&alone, 400., 200.);
        assert_eq!(drawn.len(), 2);
        assert!(drawn.iter().all(|t| t.1 == 196), "{drawn:?}");
    }
}
