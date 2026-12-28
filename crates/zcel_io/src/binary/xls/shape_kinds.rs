//! The numbers of the preset shapes ([MS-ODRAW] MSOSPT), and what their
//! yellow handles say in each age: once 21600ths of the shape's own box,
//! now mostly shares of its shorter side.

/// The shapes of newer files by the numbers of the older ones. What is
/// between them has no form of its own in both.
const NAMES: [(u16, &str); 163] = [
    (1, "rect"),
    (2, "roundRect"),
    (3, "ellipse"),
    (4, "diamond"),
    (5, "triangle"),
    (6, "rtTriangle"),
    (7, "parallelogram"),
    (8, "trapezoid"),
    (9, "hexagon"),
    (10, "octagon"),
    (11, "plus"),
    (12, "star5"),
    (13, "rightArrow"),
    (15, "homePlate"),
    (16, "cube"),
    (19, "arc"),
    (20, "line"),
    (21, "plaque"),
    (22, "can"),
    (23, "donut"),
    (32, "straightConnector1"),
    (33, "bentConnector2"),
    (34, "bentConnector3"),
    (35, "bentConnector4"),
    (36, "bentConnector5"),
    (37, "curvedConnector2"),
    (38, "curvedConnector3"),
    (39, "curvedConnector4"),
    (40, "curvedConnector5"),
    (41, "callout1"),
    (42, "callout2"),
    (43, "callout3"),
    (44, "accentCallout1"),
    (45, "accentCallout2"),
    (46, "accentCallout3"),
    (47, "borderCallout1"),
    (48, "borderCallout2"),
    (49, "borderCallout3"),
    (50, "accentBorderCallout1"),
    (51, "accentBorderCallout2"),
    (52, "accentBorderCallout3"),
    (53, "ribbon"),
    (54, "ribbon2"),
    (55, "chevron"),
    (56, "pentagon"),
    (57, "noSmoking"),
    (58, "star8"),
    (59, "star16"),
    (60, "star32"),
    (61, "wedgeRectCallout"),
    (62, "wedgeRoundRectCallout"),
    (63, "wedgeEllipseCallout"),
    (64, "wave"),
    (65, "foldedCorner"),
    (66, "leftArrow"),
    (67, "downArrow"),
    (68, "upArrow"),
    (69, "leftRightArrow"),
    (70, "upDownArrow"),
    (71, "irregularSeal1"),
    (72, "irregularSeal2"),
    (73, "lightningBolt"),
    (74, "heart"),
    (76, "quadArrow"),
    (77, "leftArrowCallout"),
    (78, "rightArrowCallout"),
    (79, "upArrowCallout"),
    (80, "downArrowCallout"),
    (81, "leftRightArrowCallout"),
    (82, "upDownArrowCallout"),
    (83, "quadArrowCallout"),
    (84, "bevel"),
    (85, "leftBracket"),
    (86, "rightBracket"),
    (87, "leftBrace"),
    (88, "rightBrace"),
    (89, "leftUpArrow"),
    (90, "bentUpArrow"),
    (91, "bentArrow"),
    (92, "star24"),
    (93, "stripedRightArrow"),
    (94, "notchedRightArrow"),
    (95, "blockArc"),
    (96, "smileyFace"),
    (97, "verticalScroll"),
    (98, "horizontalScroll"),
    (99, "circularArrow"),
    (101, "uturnArrow"),
    (102, "curvedRightArrow"),
    (103, "curvedLeftArrow"),
    (104, "curvedUpArrow"),
    (105, "curvedDownArrow"),
    (106, "cloudCallout"),
    (107, "ellipseRibbon"),
    (108, "ellipseRibbon2"),
    (109, "flowChartProcess"),
    (110, "flowChartDecision"),
    (111, "flowChartInputOutput"),
    (112, "flowChartPredefinedProcess"),
    (113, "flowChartInternalStorage"),
    (114, "flowChartDocument"),
    (115, "flowChartMultidocument"),
    (116, "flowChartTerminator"),
    (117, "flowChartPreparation"),
    (118, "flowChartManualInput"),
    (119, "flowChartManualOperation"),
    (120, "flowChartConnector"),
    (121, "flowChartPunchedCard"),
    (122, "flowChartPunchedTape"),
    (123, "flowChartSummingJunction"),
    (124, "flowChartOr"),
    (125, "flowChartCollate"),
    (126, "flowChartSort"),
    (127, "flowChartExtract"),
    (128, "flowChartMerge"),
    (129, "flowChartOfflineStorage"),
    (130, "flowChartOnlineStorage"),
    (131, "flowChartMagneticTape"),
    (132, "flowChartMagneticDisk"),
    (133, "flowChartMagneticDrum"),
    (134, "flowChartDisplay"),
    (135, "flowChartDelay"),
    (176, "flowChartAlternateProcess"),
    (177, "flowChartOffpageConnector"),
    (178, "callout1"),
    (179, "accentCallout1"),
    (180, "borderCallout1"),
    (181, "accentBorderCallout1"),
    (182, "leftRightUpArrow"),
    (183, "sun"),
    (184, "moon"),
    (185, "bracketPair"),
    (186, "bracePair"),
    (187, "star4"),
    (188, "doubleWave"),
    (189, "actionButtonBlank"),
    (190, "actionButtonHome"),
    (191, "actionButtonHelp"),
    (192, "actionButtonInformation"),
    (193, "actionButtonForwardNext"),
    (194, "actionButtonBackPrevious"),
    (195, "actionButtonEnd"),
    (196, "actionButtonBeginning"),
    (197, "actionButtonReturn"),
    (198, "actionButtonDocument"),
    (199, "actionButtonSound"),
    (200, "actionButtonMovie"),
    // The older ones with another's form, last so that a name finds its
    // own number.
    (14, "rightArrow"),
    (17, "wedgeRoundRectCallout"),
    (18, "star16"),
    (75, "rect"),
    (100, "circularArrow"),
    (201, "rect"),
    (202, "rect"),
    // Words as pictures of themselves, whose box is a rectangle.
    (24, "rect"),
    (25, "rect"),
    (26, "rect"),
    (27, "rect"),
    (28, "rect"),
    (29, "rect"),
    (30, "rect"),
    (31, "rect"),
    (136, "rect"),
];

/// The preset shape an older file's number stands for.
pub(super) fn name(kind: u16) -> Option<&'static str> {
    if (137..=175).contains(&kind) {
        return Some("rect");
    }
    let found = NAMES.iter().find(|(number, _)| *number == kind)?;
    Some(found.1)
}

/// The number of a preset shape, if older files had it.
pub(super) fn number(name: &str) -> Option<u16> {
    let found = NAMES.iter().find(|(_, of)| *of == name)?;
    Some(found.0)
}

/// How a handle's number is had from the older one: `v * by / 21600`
/// after `from` is taken off it, in shares of the shorter side where the
/// older is one of the width or of the height.
#[derive(Clone, Copy)]
struct Rule {
    /// Which of the older numbers, and what it is when it is not said.
    old: usize,
    usual: i32,
    from: f64,
    by: f64,
    side: Side,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    /// Shares of the same length in both.
    Same,
    Width,
    Height,
}

const fn rule(old: usize, usual: i32, from: f64, by: f64, side: Side) -> Rule {
    Rule {
        old,
        usual,
        from,
        by,
        side,
    }
}

/// The handles of a shape by the older numbers; `None` for one whose
/// handles are not known in both ages.
fn rules(name: &str) -> Option<Vec<Rule>> {
    use Side::{Height, Same, Width};
    // The place itself, and that from the far end.
    let near = |old, usual, side| rule(old, usual, 0., 1., side);
    let far = |old, usual, side| rule(old, usual, 21_600., -1., side);
    // How thick the shaft of an arrow is, from where it starts.
    let shaft = |old, usual| rule(old, usual, 10_800., -2., Same);
    // From the middle out.
    let out = |usual| rule(0, usual, 10_800., -1., Same);
    let tip = |old, usual| rule(old, usual, 10_800., 1., Same);
    Some(match name {
        "roundRect" | "plaque" => vec![near(0, 3600, Same)],
        "octagon" => vec![near(0, 6326, Same)],
        "plus" | "cube" | "donut" | "sun" => vec![near(0, 5400, Same)],
        "bevel" | "noSmoking" | "verticalScroll" | "horizontalScroll" => {
            vec![near(0, 2700, Same)]
        }
        "triangle" | "moon" => vec![near(0, 10_800, Same)],
        "bracketPair" => vec![near(0, 3600, Same)],
        "bracePair" => vec![near(0, 1800, Same)],
        "foldedCorner" => vec![far(0, 18_900, Same)],
        "can" => vec![near(0, 5400, Height)],
        "parallelogram" | "trapezoid" | "hexagon" => vec![near(0, 5400, Width)],
        "homePlate" | "chevron" => vec![far(0, 16_200, Width)],
        "leftBracket" | "rightBracket" => vec![near(0, 1800, Height)],
        "leftBrace" | "rightBrace" => vec![near(0, 1800, Height), near(1, 10_800, Same)],
        "smileyFace" => vec![rule(0, 17_520, 16_515., 1., Same)],
        "star4" => vec![out(8100)],
        "star8" => vec![out(2538)],
        "star16" | "star24" | "star32" => vec![out(2700)],
        "rightArrow" | "notchedRightArrow" => vec![shaft(1, 5400), far(0, 16_200, Width)],
        "leftArrow" => vec![shaft(1, 5400), near(0, 5400, Width)],
        "upArrow" => vec![shaft(1, 5400), near(0, 5400, Height)],
        "downArrow" => vec![shaft(1, 5400), far(0, 16_200, Height)],
        "leftRightArrow" => vec![shaft(1, 5400), near(0, 4320, Width)],
        "upDownArrow" => vec![shaft(0, 5400), near(1, 4320, Height)],
        "wedgeRectCallout" | "wedgeEllipseCallout" | "cloudCallout" => {
            vec![tip(0, 1350), tip(1, 25_920)]
        }
        "wedgeRoundRectCallout" => {
            vec![tip(0, 1350), tip(1, 25_920), rule(2, 3600, 0., 1., Same)]
        }
        "bentConnector3" | "curvedConnector3" => vec![near(0, 10_800, Same)],
        "bentConnector4" | "curvedConnector4" => {
            vec![near(0, 10_800, Same), near(1, 10_800, Same)]
        }
        "bentConnector5" | "curvedConnector5" => vec![
            near(0, 10_800, Same),
            near(1, 10_800, Same),
            near(2, 10_800, Same),
        ],
        // The line's points, once from its tip on and now from the box on,
        // each point's height first.
        _ if name.ends_with("allout1") => backwards(&[-8280, 24_300, -1800, 4050]),
        _ if name.ends_with("allout2") => backwards(&[-10_080, 24_300, -3600, 4050, -1800, 4050]),
        _ if name.ends_with("allout3") => {
            backwards(&[23_400, 24_400, 25_200, 21_600, 25_200, 4050, 23_400, 4050])
        }
        _ => return None,
    })
}

fn backwards(usual: &[i32]) -> Vec<Rule> {
    let all = usual.iter().enumerate().rev();
    all.map(|(old, usual)| rule(old, *usual, 0., 1., Side::Same))
        .collect()
}

/// How many times the shorter side goes into the one a rule is about.
fn sides(side: Side, w: f64, h: f64) -> f64 {
    let short = w.min(h);
    match side {
        _ if short <= 0. => 1.,
        Side::Same => 1.,
        Side::Width => w / short,
        Side::Height => h / short,
    }
}

/// The handles of the shape `name`, as large as `w` and `h` say, by the
/// older numbers `given`.
pub(super) fn adjusts(
    name: &str,
    given: &[Option<i32>],
    w: f64,
    h: f64,
) -> Option<Vec<(String, f64)>> {
    if name == "arc" {
        // Where it starts and ends, in degrees once and now.
        let angle = |old: usize, usual: i32| {
            let old = given.get(old).copied().flatten().unwrap_or(usual);
            (f64::from(old) / 65_536.).rem_euclid(360.) * 60_000.
        };
        return Some(vec![
            ("adj1".into(), angle(0, -5_898_240)),
            ("adj2".into(), angle(1, 0)),
        ]);
    }
    let rules = rules(name)?;
    let one = rules.len() == 1 && !name.contains("Connector");
    let value = |rule: &Rule| {
        let old = given.get(rule.old).copied().flatten().unwrap_or(rule.usual);
        (f64::from(old) - rule.from) * rule.by / 21_600. * 100_000. * sides(rule.side, w, h)
    };
    let all = rules.iter().enumerate().map(|(i, rule)| {
        let name = if one {
            "adj".to_owned()
        } else {
            format!("adj{}", i + 1)
        };
        (name, value(rule))
    });
    let mut all: Vec<(String, f64)> = all.collect();
    // Excel refuses a file that says one of its two numbers alone.
    if name == "hexagon" {
        all.push(("vf".into(), 115_470.));
    }
    Some(all)
}

/// The older numbers for the handles `given` of the shape `name`, by
/// their places, where both ages have them.
pub(super) fn older_adjusts(
    name: &str,
    given: &[(String, f64)],
    w: f64,
    h: f64,
) -> Option<Vec<(usize, i32)>> {
    let place = |name: &str| -> usize {
        let number = name.trim_start_matches("adj").parse::<usize>();
        number.map_or(0, |n| n.saturating_sub(1))
    };
    if name == "arc" {
        let angle = |v: f64| {
            let turn = (v / 60_000.).rem_euclid(360.);
            let turn = if turn > 180. { turn - 360. } else { turn };
            (turn * 65_536.).round() as i32
        };
        return Some(given.iter().map(|(n, v)| (place(n), angle(*v))).collect());
    }
    if given.is_empty() {
        return Some(Vec::new());
    }
    let rules = rules(name)?;
    let of = |(name, value): &(String, f64)| {
        let rule = rules.get(place(name))?;
        let old = value / sides(rule.side, w, h) / 100_000. * 21_600. / rule.by + rule.from;
        Some((rule.old, old.round() as i32))
    };
    let own = given.iter().filter(|(name, _)| name.starts_with("adj"));
    own.map(of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_names_go_both_ways() {
        for (kind, name) in &NAMES[..147] {
            assert!(
                zcel_core::shape::geometry::preset_names().contains(name),
                "{name}"
            );
            if !(178..=181).contains(kind) {
                assert_eq!(number(name), Some(*kind));
            }
        }
        assert_eq!(name(202), Some("rect"));
        assert_eq!(name(203), None);
    }

    /// A handle goes to the older number and back, whatever the box.
    #[test]
    fn handles_go_both_ways() {
        for (_, name) in &NAMES[..147] {
            let Some(rules) = rules(name) else { continue };
            let old: Vec<Option<i32>> = (0..8).map(|n| Some(4000 + n * 700)).collect();
            let new = adjusts(name, &old, 300., 100.).unwrap();
            let mut back = older_adjusts(name, &new, 300., 100.).unwrap();
            back.sort_unstable();
            let whole: Vec<(usize, i32)> = (0..rules.len())
                .map(|n| (n, 4000 + n as i32 * 700))
                .collect();
            assert_eq!(back, whole, "{name}");
        }
        let arrow = adjusts("rightArrow", &[Some(16_200), Some(5400)], 200., 100.).unwrap();
        assert_eq!(arrow, [("adj1".into(), 50_000.), ("adj2".into(), 50_000.)]);
        let arc = adjusts("arc", &[None, None], 1., 1.).unwrap();
        assert_eq!(arc[0].1, 16_200_000.);
    }
}
