//! The shapes a user can make, in the groups and the order of Excel's
//! Shapes gallery, each by the name Excel gives it, which a new one is
//! numbered under ("Oval 3").

/// A shape of the gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GalleryShape {
    /// The preset's name in files.
    pub preset: &'static str,
    /// What the gallery calls it.
    pub label: &'static str,
    /// Arrowheads at the start and the end.
    pub heads: (bool, bool),
    pub text_box: bool,
}

impl GalleryShape {
    /// The word a new one is named by.
    pub fn word(&self) -> &'static str {
        match self.preset {
            "line" => "Straight Connector",
            "straightConnector1" => "Straight Arrow Connector",
            "bentConnector3" => "Connector: Elbow",
            "curvedConnector3" => "Connector: Curved",
            _ if self.text_box => "TextBox",
            _ => self.label,
        }
    }
}

const fn shape(preset: &'static str, label: &'static str) -> GalleryShape {
    GalleryShape {
        preset,
        label,
        heads: (false, false),
        text_box: false,
    }
}

const fn arrow(preset: &'static str, label: &'static str, start: bool) -> GalleryShape {
    GalleryShape {
        heads: (start, true),
        ..shape(preset, label)
    }
}

pub const TEXT_BOX: GalleryShape = GalleryShape {
    text_box: true,
    ..shape("rect", "Text Box")
};

/// The gallery's groups.
pub const GALLERY: &[(&str, &[GalleryShape])] = &[
    (
        "Lines",
        &[
            shape("line", "Line"),
            arrow("straightConnector1", "Line Arrow", false),
            arrow("straightConnector1", "Line Arrow: Double", true),
            shape("bentConnector3", "Connector: Elbow"),
            arrow("bentConnector3", "Connector: Elbow Arrow", false),
            arrow("bentConnector3", "Connector: Elbow Double-Arrow", true),
            shape("curvedConnector3", "Connector: Curved"),
            arrow("curvedConnector3", "Connector: Curved Arrow", false),
            arrow("curvedConnector3", "Connector: Curved Double-Arrow", true),
        ],
    ),
    (
        "Rectangles",
        &[
            shape("rect", "Rectangle"),
            shape("roundRect", "Rectangle: Rounded Corners"),
            shape("snip1Rect", "Rectangle: Single Corner Snipped"),
            shape("snip2SameRect", "Rectangle: Top Corners Snipped"),
            shape("snip2DiagRect", "Rectangle: Diagonal Corners Snipped"),
            shape(
                "snipRoundRect",
                "Rectangle: Top Corners One Rounded and One Snipped",
            ),
            shape("round1Rect", "Rectangle: Single Corner Rounded"),
            shape("round2SameRect", "Rectangle: Top Corners Rounded"),
            shape("round2DiagRect", "Rectangle: Diagonal Corners Rounded"),
        ],
    ),
    (
        "Basic Shapes",
        &[
            TEXT_BOX,
            shape("ellipse", "Oval"),
            shape("triangle", "Isosceles Triangle"),
            shape("rtTriangle", "Right Triangle"),
            shape("parallelogram", "Parallelogram"),
            shape("trapezoid", "Trapezoid"),
            shape("diamond", "Diamond"),
            shape("pentagon", "Pentagon"),
            shape("hexagon", "Hexagon"),
            shape("heptagon", "Heptagon"),
            shape("octagon", "Octagon"),
            shape("decagon", "Decagon"),
            shape("dodecagon", "Dodecagon"),
            shape("pie", "Partial Circle"),
            shape("chord", "Chord"),
            shape("teardrop", "Teardrop"),
            shape("frame", "Frame"),
            shape("halfFrame", "Half Frame"),
            shape("corner", "L-Shape"),
            shape("diagStripe", "Diagonal Stripe"),
            shape("plus", "Cross"),
            shape("plaque", "Plaque"),
            shape("can", "Cylinder"),
            shape("cube", "Cube"),
            shape("bevel", "Rectangle: Beveled"),
            shape("donut", "Circle: Hollow"),
            shape("noSmoking", "\"Not Allowed\" Symbol"),
            shape("blockArc", "Block Arc"),
            shape("foldedCorner", "Rectangle: Folded Corner"),
            shape("smileyFace", "Smiley Face"),
            shape("heart", "Heart"),
            shape("lightningBolt", "Lightning Bolt"),
            shape("sun", "Sun"),
            shape("moon", "Moon"),
            shape("cloud", "Cloud"),
            shape("arc", "Arc"),
            shape("bracketPair", "Double Bracket"),
            shape("bracePair", "Double Brace"),
            shape("leftBracket", "Left Bracket"),
            shape("rightBracket", "Right Bracket"),
            shape("leftBrace", "Left Brace"),
            shape("rightBrace", "Right Brace"),
        ],
    ),
    (
        "Block Arrows",
        &[
            shape("rightArrow", "Arrow: Right"),
            shape("leftArrow", "Arrow: Left"),
            shape("upArrow", "Arrow: Up"),
            shape("downArrow", "Arrow: Down"),
            shape("leftRightArrow", "Arrow: Left-Right"),
            shape("upDownArrow", "Arrow: Up-Down"),
            shape("quadArrow", "Arrow: Quad"),
            shape("leftRightUpArrow", "Arrow: Left-Right-Up"),
            shape("bentArrow", "Arrow: Bent"),
            shape("uturnArrow", "Arrow: U-Turn"),
            shape("leftUpArrow", "Arrow: Left-Up"),
            shape("bentUpArrow", "Arrow: Bent-Up"),
            shape("curvedRightArrow", "Arrow: Curved Right"),
            shape("curvedLeftArrow", "Arrow: Curved Left"),
            shape("curvedUpArrow", "Arrow: Curved Up"),
            shape("curvedDownArrow", "Arrow: Curved Down"),
            shape("stripedRightArrow", "Arrow: Striped Right"),
            shape("notchedRightArrow", "Arrow: Notched Right"),
            shape("homePlate", "Arrow: Pentagon"),
            shape("chevron", "Arrow: Chevron"),
            shape("rightArrowCallout", "Callout: Right Arrow"),
            shape("downArrowCallout", "Callout: Down Arrow"),
            shape("leftArrowCallout", "Callout: Left Arrow"),
            shape("upArrowCallout", "Callout: Up Arrow"),
            shape("leftRightArrowCallout", "Callout: Left-Right Arrow"),
            shape("quadArrowCallout", "Callout: Quad Arrow"),
            shape("circularArrow", "Arrow: Circular"),
        ],
    ),
    (
        "Equation Shapes",
        &[
            shape("mathPlus", "Plus Sign"),
            shape("mathMinus", "Minus Sign"),
            shape("mathMultiply", "Multiplication Sign"),
            shape("mathDivide", "Division Sign"),
            shape("mathEqual", "Equals"),
            shape("mathNotEqual", "Not Equal"),
        ],
    ),
    (
        "Flowchart",
        &[
            shape("flowChartProcess", "Flowchart: Process"),
            shape("flowChartAlternateProcess", "Flowchart: Alternate Process"),
            shape("flowChartDecision", "Flowchart: Decision"),
            shape("flowChartInputOutput", "Flowchart: Data"),
            shape(
                "flowChartPredefinedProcess",
                "Flowchart: Predefined Process",
            ),
            shape("flowChartInternalStorage", "Flowchart: Internal Storage"),
            shape("flowChartDocument", "Flowchart: Document"),
            shape("flowChartMultidocument", "Flowchart: Multidocument"),
            shape("flowChartTerminator", "Flowchart: Terminator"),
            shape("flowChartPreparation", "Flowchart: Preparation"),
            shape("flowChartManualInput", "Flowchart: Manual Input"),
            shape("flowChartManualOperation", "Flowchart: Manual Operation"),
            shape("flowChartConnector", "Flowchart: Connector"),
            shape("flowChartOffpageConnector", "Flowchart: Off-page Connector"),
            shape("flowChartPunchedCard", "Flowchart: Card"),
            shape("flowChartPunchedTape", "Flowchart: Punched Tape"),
            shape("flowChartSummingJunction", "Flowchart: Summing Junction"),
            shape("flowChartOr", "Flowchart: Or"),
            shape("flowChartCollate", "Flowchart: Collate"),
            shape("flowChartSort", "Flowchart: Sort"),
            shape("flowChartExtract", "Flowchart: Extract"),
            shape("flowChartMerge", "Flowchart: Merge"),
            shape("flowChartOnlineStorage", "Flowchart: Stored Data"),
            shape("flowChartDelay", "Flowchart: Delay"),
            shape(
                "flowChartMagneticTape",
                "Flowchart: Sequential Access Storage",
            ),
            shape("flowChartMagneticDisk", "Flowchart: Magnetic Disk"),
            shape("flowChartMagneticDrum", "Flowchart: Direct Access Storage"),
            shape("flowChartDisplay", "Flowchart: Display"),
        ],
    ),
    (
        "Stars and Banners",
        &[
            shape("irregularSeal1", "Explosion: 8 Points"),
            shape("irregularSeal2", "Explosion: 14 Points"),
            shape("star4", "Star: 4 Points"),
            shape("star5", "Star: 5 Points"),
            shape("star6", "Star: 6 Points"),
            shape("star7", "Star: 7 Points"),
            shape("star8", "Star: 8 Points"),
            shape("star10", "Star: 10 Points"),
            shape("star12", "Star: 12 Points"),
            shape("star16", "Star: 16 Points"),
            shape("star24", "Star: 24 Points"),
            shape("star32", "Star: 32 Points"),
            shape("ribbon2", "Ribbon: Tilted Up"),
            shape("ribbon", "Ribbon: Tilted Down"),
            shape("ellipseRibbon2", "Ribbon: Curved and Tilted Up"),
            shape("ellipseRibbon", "Ribbon: Curved and Tilted Down"),
            shape("verticalScroll", "Scroll: Vertical"),
            shape("horizontalScroll", "Scroll: Horizontal"),
            shape("wave", "Wave"),
            shape("doubleWave", "Double Wave"),
        ],
    ),
    (
        "Callouts",
        &[
            shape("wedgeRectCallout", "Speech Bubble: Rectangle"),
            shape(
                "wedgeRoundRectCallout",
                "Speech Bubble: Rectangle with Corners Rounded",
            ),
            shape("wedgeEllipseCallout", "Speech Bubble: Oval"),
            shape("cloudCallout", "Thought Bubble: Cloud"),
            shape("borderCallout1", "Callout: Line"),
            shape("borderCallout2", "Callout: Bent Line"),
            shape("borderCallout3", "Callout: Double Bent Line"),
            shape("accentCallout1", "Callout: Line with Accent Bar"),
            shape("accentCallout2", "Callout: Bent Line with Accent Bar"),
            shape(
                "accentCallout3",
                "Callout: Double Bent Line with Accent Bar",
            ),
            shape("callout1", "Callout: Line with No Border"),
            shape("callout2", "Callout: Bent Line with No Border"),
            shape("callout3", "Callout: Double Bent Line with No Border"),
            shape(
                "accentBorderCallout1",
                "Callout: Line with Border and Accent Bar",
            ),
            shape(
                "accentBorderCallout2",
                "Callout: Bent Line with Border and Accent Bar",
            ),
            shape(
                "accentBorderCallout3",
                "Callout: Double Bent Line with Border and Accent Bar",
            ),
        ],
    ),
];

/// The shape of the gallery called `label`.
pub fn by_label(label: &str) -> Option<GalleryShape> {
    let all = GALLERY.iter().flat_map(|(_, shapes)| shapes.iter());
    all.into_iter().find(|s| s.label == label).copied()
}

/// What the gallery calls the form with this name in files.
pub fn label_of(preset: &str) -> Option<&'static str> {
    let mut all = GALLERY.iter().flat_map(|(_, shapes)| shapes.iter());
    all.find(|s| s.preset == preset).map(|s| s.label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_of_the_gallery_is_a_preset_with_a_label_of_its_own() {
        let presets = crate::shape::geometry::preset_names();
        let mut labels = std::collections::HashSet::new();
        for shape in GALLERY.iter().flat_map(|(_, shapes)| shapes.iter()) {
            assert!(presets.contains(&shape.preset), "{}", shape.preset);
            assert!(labels.insert(shape.label), "{}", shape.label);
            assert_eq!(by_label(shape.label), Some(*shape));
        }
        assert_eq!(labels.len(), 157);
    }
}
