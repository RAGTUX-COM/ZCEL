//! What a style has in each of its parts, in the words of Excel's Style
//! dialog.

use zcel_core::{
    CellStyle, Color, HAlign, NumberFormat, ReadingOrder, Rotation, Script, Side, StylePart,
    Underline, VAlign,
};

use crate::workbook::styling;

/// The part's name before what it has, `&` before its access key.
pub(super) fn label(part: StylePart) -> &'static str {
    match part {
        StylePart::Number => "&Number:",
        StylePart::Alignment => "A&lignment:",
        StylePart::Font => "&Font:",
        StylePart::Border => "&Border:",
        StylePart::Fill => "F&ill:",
        StylePart::Protection => "P&rotection:",
    }
}

pub(super) fn part(part: StylePart, look: &CellStyle, format: &NumberFormat) -> String {
    match part {
        StylePart::Number => match format.code() {
            "" => "General".to_owned(),
            code => code.to_owned(),
        },
        StylePart::Alignment => alignment(look),
        StylePart::Font => font(look),
        StylePart::Border => borders(look),
        StylePart::Fill if look.shown_fill().is_some() || look.gradient.is_some() => {
            "Shaded".to_owned()
        }
        StylePart::Fill => "No Shading".to_owned(),
        StylePart::Protection => match (!look.unlocked, look.formula_hidden) {
            (true, true) => "Locked, Hidden",
            (true, false) => "Locked",
            (false, true) => "Hidden",
            (false, false) => "No Protection",
        }
        .to_owned(),
    }
}

fn alignment(look: &CellStyle) -> String {
    let mut says = match look.h_align {
        HAlign::General => "General",
        HAlign::Left => "Left",
        HAlign::Center => "Horizontal Center",
        HAlign::Right => "Right",
        HAlign::Justify => "Horizontal Justify",
        HAlign::Distributed => "Horizontal Distributed",
        HAlign::CenterAcross => "Center Across",
        HAlign::Fill => "Fill",
    }
    .to_owned();
    match look.indent {
        0 => {}
        1 => says += " (1 Indent)",
        n => says += &format!(" ({n} Indents)"),
    }
    says += match look.v_align {
        VAlign::Top => ", Top Aligned",
        VAlign::Center => ", Vertical Center Aligned",
        VAlign::Bottom => ", Bottom Aligned",
    };
    if look.wrap {
        says += " (Wrap)";
    }
    if look.shrink {
        says += ", Shrink To Fit";
    }
    says += match look.reading_order {
        ReadingOrder::Context => "",
        ReadingOrder::LeftToRight => ", Left-to-Right Reading Order",
        ReadingOrder::RightToLeft => ", Right-to-Left Reading Order",
    };
    match look.rotation {
        Rotation::None => {}
        Rotation::Stacked => says += ", Rotated Vertical",
        Rotation::Degrees(n) if n < 0 => says += &format!(", Rotated Down {} Degrees", -n),
        Rotation::Degrees(n) => says += &format!(", Rotated Up {n} Degrees"),
    }
    says
}

fn font(look: &CellStyle) -> String {
    let points = look
        .font_size
        .map_or_else(styling::default_points, zcel_core::FontSize::points);
    let underline = match look.underline {
        Underline::None => "",
        Underline::Single => "Underline",
        Underline::Double => "Double Underline",
        Underline::SingleAccounting => "Single Accounting Underline",
        Underline::DoubleAccounting => "Double Accounting Underline",
    };
    let said = [
        (look.bold, "Bold"),
        (look.italic, "Italic"),
        (!underline.is_empty(), underline),
        (look.strikethrough, "Strikethrough"),
        (look.script == Script::Superscript, "Superscript"),
        (look.script == Script::Subscript, "Subscript"),
    ];
    let mut words: Vec<String> = said
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, word)| word.to_owned())
        .collect();
    words.push(look.font_color.map_or_else(|| "Text 1".to_owned(), color));
    // Its name, installed or not: what it is drawn in may be another.
    let family = styling::named_family(look).name();
    format!("{family} {points}, {}", words.join(" "))
}

fn color(color: Color) -> String {
    const SLOTS: [&str; 10] = [
        "Background 1",
        "Text 1",
        "Background 2",
        "Text 2",
        "Accent 1",
        "Accent 2",
        "Accent 3",
        "Accent 4",
        "Accent 5",
        "Accent 6",
    ];
    if let Some((slot, tint)) = color.theme()
        && let Some(name) = SLOTS.get(usize::from(slot))
    {
        let percent = (tint.abs() * 100.).round();
        return if tint > 0. {
            format!("{name}, Lighter {percent}%")
        } else if tint < 0. {
            format!("{name}, Darker {percent}%")
        } else {
            (*name).to_owned()
        };
    }
    let rgb = color.to_rgb();
    let [r, g, b] = [rgb >> 16, (rgb >> 8) & 0xff, rgb & 0xff];
    match rgb {
        0xFF0000 => "Red".to_owned(),
        _ => format!("RGB({r}, {g}, {b})"),
    }
}

fn borders(look: &CellStyle) -> String {
    let sides = [
        (Side::Left, "Left"),
        (Side::Right, "Right"),
        (Side::Top, "Top"),
        (Side::Bottom, "Bottom"),
    ];
    let mut names: Vec<&str> = sides
        .into_iter()
        .filter(|(side, _)| look.borders.get(*side).is_some())
        .map(|(_, name)| name)
        .collect();
    if let Some(d) = look.borders.diagonal {
        names.extend(d.down.then_some("DiagonalDown"));
        names.extend(d.up.then_some("DiagonalUp"));
    }
    match names.len() {
        0 => "No Borders".to_owned(),
        1 => format!("{} Border", names[0]),
        _ => format!("{} Borders", names.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Border, BorderStyle, Diagonal, FontFamily, FontSize};

    use super::*;

    fn says(of: StylePart, look: CellStyle) -> String {
        part(of, &look, &NumberFormat::general())
    }

    /// Read off Excel's Style dialog with a cell of each look.
    #[test]
    fn the_parts_read_as_excels() {
        let plain = CellStyle::default();
        let wants = [
            (StylePart::Number, "General"),
            (StylePart::Alignment, "General, Bottom Aligned"),
            (StylePart::Border, "No Borders"),
            (StylePart::Fill, "No Shading"),
            (StylePart::Protection, "Locked"),
        ];
        for (part, want) in wants {
            assert_eq!(says(part, plain), want);
        }
        let look = CellStyle {
            h_align: HAlign::Center,
            wrap: true,
            rotation: Rotation::Degrees(45),
            unlocked: true,
            formula_hidden: true,
            ..plain
        };
        assert_eq!(
            says(StylePart::Alignment, look),
            "Horizontal Center, Bottom Aligned (Wrap), Rotated Up 45 Degrees"
        );
        assert_eq!(says(StylePart::Protection, look), "Hidden");
        let look = CellStyle {
            h_align: HAlign::Right,
            v_align: VAlign::Top,
            indent: 2,
            shrink: true,
            font_family: Some(FontFamily::named("Arial")),
            font_size: Some(FontSize::from_points(14.5)),
            bold: true,
            underline: Underline::Double,
            font_color: Some(Color::themed(4, 0.4, 0x8EAADB)),
            ..plain
        };
        assert_eq!(
            says(StylePart::Alignment, look),
            "Right (2 Indents), Top Aligned, Shrink To Fit"
        );
        assert_eq!(
            says(StylePart::Font, look),
            "Arial 14.5, Bold Double Underline Accent 1, Lighter 40%"
        );
        let missing = CellStyle {
            font_family: Some(FontFamily::named("No Such Font")),
            ..plain
        };
        assert_eq!(says(StylePart::Font, missing), "No Such Font 11, Text 1");
        let line = Border {
            style: BorderStyle::Thin,
            color: None,
        };
        let mut look = plain;
        look.borders.set(Side::Left, Some(line));
        assert_eq!(says(StylePart::Border, look), "Left Border");
        look.borders.diagonal = Some(Diagonal {
            border: line,
            down: true,
            up: true,
        });
        assert_eq!(
            says(StylePart::Border, look),
            "Left, DiagonalDown, DiagonalUp Borders"
        );
        look.font_color = Some(Color::rgb(0x006100));
        assert!(says(StylePart::Font, look).ends_with("RGB(0, 97, 0)"));
    }
}
