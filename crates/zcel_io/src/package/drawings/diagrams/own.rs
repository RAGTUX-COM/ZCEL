//! The diagrams zcel makes: its own definitions of the basic layouts, its
//! own colours and its own style, written from the standard. Those a file
//! made by Excel holds are Microsoft's and stay in that file.

use zcel_core::DrawingId;
use zcel_core::diagram::Outline;
use zcel_core::print::Measure;

use super::super::tree::Element;
use super::super::*;
use super::{DiagramError, Opened, Setting};

/// A layout of zcel's gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OwnLayout {
    Blocks,
    Bars,
    Steps,
    Cycle,
    Hierarchy,
}

impl OwnLayout {
    pub const ALL: [Self; 5] = [
        Self::Blocks,
        Self::Bars,
        Self::Steps,
        Self::Cycle,
        Self::Hierarchy,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Blocks => "Block List",
            Self::Bars => "Vertical List",
            Self::Steps => "Process",
            Self::Cycle => "Cycle",
            Self::Hierarchy => "Hierarchy",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Blocks => "Things that go together, in rows of equal blocks.",
            Self::Bars => "Lines of text one above the other, with room for more under each.",
            Self::Steps => "Steps that follow one another, with arrows between.",
            Self::Cycle => "Steps that come round again, about a middle.",
            Self::Hierarchy => "Who or what is under whom, level by level.",
        }
    }

    /// Its definition, the name in that and the group it is in.
    pub(super) fn definition(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Blocks => (include_str!("own/blocks.xml"), "blocks", "list"),
            Self::Bars => (include_str!("own/bars.xml"), "bars", "list"),
            Self::Steps => (include_str!("own/steps.xml"), "steps", "process"),
            Self::Cycle => (include_str!("own/round.xml"), "round", "cycle"),
            Self::Hierarchy => (include_str!("own/tree.xml"), "tree", "hierarchy"),
        }
    }
}

/// The id of the definition `name` has among zcel's.
pub(super) fn layout_id(name: &str) -> String {
    format!("urn:zcel.org/diagram/layout/{name}")
}

const PROLOG: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const DGM_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const DSP_NS: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const OFFICE_RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DRAWING_REL_KIND: &str =
    "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.drawingml.diagram";
const DRAWING_PART_TYPE: &str = "application/vnd.ms-office.drawingml.diagramDrawing+xml";

/// How the shapes with a look are painted: with which of the theme's
/// lines, fills and effects, in the accent or not.
enum Paint {
    /// Filled with the accent, with light words.
    Solid,
    /// Filled with a light shade of it, with dark words.
    Light,
    /// A line in it.
    Line,
    /// Dark words and nothing else.
    Words,
}

/// The looks the standard's layouts name (21.4.7.20 has them as words any
/// layout may use), so that a diagram given another layout elsewhere is
/// painted there too.
const LOOKS: [(&str, Paint); 49] = [
    ("node0", Paint::Solid),
    ("node1", Paint::Solid),
    ("node2", Paint::Solid),
    ("node3", Paint::Solid),
    ("node4", Paint::Solid),
    ("lnNode1", Paint::Solid),
    ("vennNode1", Paint::Light),
    ("alignNode1", Paint::Solid),
    ("fgImgPlace1", Paint::Light),
    ("alignImgPlace1", Paint::Light),
    ("bgImgPlace1", Paint::Light),
    ("asst0", Paint::Solid),
    ("asst1", Paint::Solid),
    ("asst2", Paint::Solid),
    ("asst3", Paint::Solid),
    ("asst4", Paint::Solid),
    ("sibTrans2D1", Paint::Light),
    ("fgSibTrans2D1", Paint::Light),
    ("bgSibTrans2D1", Paint::Light),
    ("sibTrans1D1", Paint::Line),
    ("parChTrans2D1", Paint::Light),
    ("parChTrans2D2", Paint::Light),
    ("parChTrans2D3", Paint::Light),
    ("parChTrans2D4", Paint::Light),
    ("parChTrans1D1", Paint::Line),
    ("parChTrans1D2", Paint::Line),
    ("parChTrans1D3", Paint::Line),
    ("parChTrans1D4", Paint::Line),
    ("callout", Paint::Line),
    ("fgAcc0", Paint::Light),
    ("fgAcc1", Paint::Light),
    ("fgAcc2", Paint::Light),
    ("fgAcc3", Paint::Light),
    ("fgAcc4", Paint::Light),
    ("conFgAcc1", Paint::Light),
    ("alignAcc1", Paint::Light),
    ("trAlignAcc1", Paint::Light),
    ("bgAcc1", Paint::Light),
    ("solidFgAcc1", Paint::Light),
    ("solidAlignAcc1", Paint::Light),
    ("solidBgAcc1", Paint::Light),
    ("fgAccFollowNode1", Paint::Light),
    ("alignAccFollowNode1", Paint::Light),
    ("bgAccFollowNode1", Paint::Light),
    ("bgShp", Paint::Light),
    ("dkBgShp", Paint::Solid),
    ("trBgShp", Paint::Light),
    ("fgShp", Paint::Light),
    ("revTx", Paint::Words),
];

/// The colours of zcel's gallery: those of the theme, so that a diagram
/// goes with the rest of the workbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OwnColors {
    /// The theme's dark colour for text.
    Dark,
    /// An accent for each shape in turn, from the second on.
    Colorful,
    /// Filled with one of the six accents.
    Accent(u8),
    /// White, with a line in the accent.
    Outline(u8),
}

impl OwnColors {
    pub const ALL: [Self; 14] = [
        Self::Dark,
        Self::Colorful,
        Self::Accent(1),
        Self::Accent(2),
        Self::Accent(3),
        Self::Accent(4),
        Self::Accent(5),
        Self::Accent(6),
        Self::Outline(1),
        Self::Outline(2),
        Self::Outline(3),
        Self::Outline(4),
        Self::Outline(5),
        Self::Outline(6),
    ];

    pub fn name(self) -> String {
        match self {
            Self::Dark => "Dark".to_owned(),
            Self::Colorful => "Colorful".to_owned(),
            Self::Accent(n) => format!("Accent {n}"),
            Self::Outline(n) => format!("Accent {n} Outline"),
        }
    }

    pub(super) fn id(self) -> String {
        let name = self.name().to_lowercase().replace(' ', "");
        format!("urn:zcel.org/diagram/colors/{name}")
    }

    /// The group the standard has for such colours.
    pub(super) fn group(self) -> String {
        match self {
            Self::Dark => "mainScheme".to_owned(),
            Self::Colorful => "colorful".to_owned(),
            Self::Accent(n) | Self::Outline(n) => format!("accent{n}"),
        }
    }

    pub(super) fn definition(self) -> String {
        let of = |name: &str, change: &str| match change {
            "" => format!(r#"<a:schemeClr val="{name}"/>"#),
            _ => format!(r#"<a:schemeClr val="{name}">{change}</a:schemeClr>"#),
        };
        let bases: Vec<String> = match self {
            Self::Dark => vec!["dk2".to_owned()],
            Self::Colorful => (2..=6).map(|n| format!("accent{n}")).collect(),
            Self::Accent(n) | Self::Outline(n) => vec![format!("accent{n}")],
        };
        let each = |change: &str| bases.iter().map(|b| of(b, change)).collect::<String>();
        let (full, light) = (each(""), each(r#"<a:tint val="40000"/>"#));
        let none = of("lt1", r#"<a:alpha val="0"/>"#);
        let (white, dark) = (of("lt1", ""), of("dk1", ""));
        let is_outline = matches!(self, Self::Outline(_));
        let labels: String = LOOKS
            .iter()
            .map(|(name, paint)| {
                let (fill, line, words) = match paint {
                    Paint::Solid if is_outline => (&white, &full, &dark),
                    Paint::Solid => (&full, &white, &white),
                    Paint::Light => (&light, &light, &dark),
                    Paint::Line => (&full, &full, &dark),
                    Paint::Words => (&none, &none, &dark),
                };
                format!(
                    r#"<dgm:styleLbl name="{name}"><dgm:fillClrLst meth="repeat">{fill}</dgm:fillClrLst><dgm:linClrLst meth="repeat">{line}</dgm:linClrLst><dgm:effectClrLst/><dgm:txLinClrLst/><dgm:txFillClrLst meth="repeat">{words}</dgm:txFillClrLst><dgm:txEffectClrLst/></dgm:styleLbl>"#
                )
            })
            .collect();
        let (id, name, group) = (self.id(), self.name(), self.group());
        format!(
            r#"{PROLOG}<dgm:colorsDef xmlns:dgm="{DGM_NS}" xmlns:a="{A_NS}" uniqueId="{id}"><dgm:title val="{name}"/><dgm:desc val=""/><dgm:catLst><dgm:cat type="{group}" pri="100"/></dgm:catLst>{labels}</dgm:colorsDef>"#
        )
    }
}

/// The styles of zcel's gallery: which of the theme's lines, fills and
/// effects the shapes have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OwnStyle {
    Plain,
    Fine,
    Soft,
    Strong,
}

impl OwnStyle {
    pub const ALL: [Self; 4] = [Self::Plain, Self::Fine, Self::Soft, Self::Strong];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "Plain",
            Self::Fine => "Fine Lines",
            Self::Soft => "Soft",
            Self::Strong => "Strong",
        }
    }

    pub(super) fn id(self) -> String {
        let name = self.name().to_lowercase().replace(' ', "");
        format!("urn:zcel.org/diagram/style/{name}")
    }

    pub(super) fn group(self) -> &'static str {
        "simple"
    }

    pub(super) fn definition(self) -> String {
        let scene = r#"<dgm:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></dgm:scene3d>"#;
        // The line, the fill and the effect of what is filled.
        let (thick, full, effect) = match self {
            Self::Plain => (2, 1, 0),
            Self::Fine => (1, 1, 0),
            Self::Soft => (1, 2, 1),
            Self::Strong => (1, 3, 3),
        };
        let labels: String = LOOKS
            .iter()
            .map(|(name, paint)| {
                let (line, fill, effect, words) = match paint {
                    Paint::Solid => (thick, full, effect, "lt1"),
                    Paint::Light => (0, full, 0, "dk1"),
                    Paint::Line => (thick, 0, 0, "tx1"),
                    Paint::Words => (0, 0, 0, "tx1"),
                };
                let of = |tag: &str, n: u32| {
                    format!(r#"<a:{tag} idx="{n}"><a:scrgbClr r="0" g="0" b="0"/></a:{tag}>"#)
                };
                let (line, fill) = (of("lnRef", line), of("fillRef", fill));
                let effect = of("effectRef", effect);
                format!(
                    r#"<dgm:styleLbl name="{name}">{scene}<dgm:sp3d/><dgm:txPr/><dgm:style>{line}{fill}{effect}<a:fontRef idx="minor"><a:schemeClr val="{words}"/></a:fontRef></dgm:style></dgm:styleLbl>"#
                )
            })
            .collect();
        let (id, name, group) = (self.id(), self.name(), self.group());
        format!(
            r#"{PROLOG}<dgm:styleDef xmlns:dgm="{DGM_NS}" xmlns:a="{A_NS}" uniqueId="{id}"><dgm:title val="{name}"/><dgm:desc val=""/><dgm:catLst><dgm:cat type="{group}" pri="100"/></dgm:catLst>{scene}{labels}</dgm:styleDef>"#
        )
    }
}

/// The data of a diagram that says nothing yet.
fn data(layout: OwnLayout) -> String {
    let (_, id, group) = layout.definition();
    let id = layout_id(id);
    let doc = zcel_core::new_guid();
    format!(
        r#"{PROLOG}<dgm:dataModel xmlns:dgm="{DGM_NS}" xmlns:a="{A_NS}"><dgm:ptLst><dgm:pt modelId="{doc}" type="doc"><dgm:prSet loTypeId="{id}" loCatId="{group}" qsTypeId="urn:zcel.org/diagram/style/plain" qsCatId="simple" csTypeId="urn:zcel.org/diagram/colors/accent1" csCatId="accent1"/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt></dgm:ptLst><dgm:cxnLst/><dgm:bg/><dgm:whole/><dgm:extLst><a:ext uri="{DSP_NS}"><dsp:dataModelExt xmlns:dsp="{DSP_NS}" relId="rId5" minVer="{DGM_NS}"/></a:ext></dgm:extLst></dgm:dataModel>"#
    )
}

/// A new diagram of one of zcel's layouts, saying `outline`, to be put on
/// `sheet` of `book` at `anchor`.
pub fn new_diagram(
    book: &Book,
    sheet: SheetId,
    layout: OwnLayout,
    outline: &Outline,
    (name, anchor): (String, Anchor),
    measure: &dyn Measure,
) -> Result<Drawing, DiagramError> {
    let mut drawing = Drawing {
        id: DrawingId(0),
        name,
        description: None,
        hidden: false,
        decorative: false,
        rules: Rules::default(),
        anchor,
        kind: DrawingKind::Other("graphicFrame".into()),
        source: None,
        carried: None,
        moved_from: None,
    };
    let (open, corners, close, _) = anchor_parts(&drawing);
    let named = names(&drawing);
    let xml = format!(
        r#"{open}{corners}<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" {named}/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="{DGM_NS}"><dgm:relIds xmlns:dgm="{DGM_NS}" xmlns:r="{R_NS}" r:dm="rId1" r:lo="rId2" r:qs="rId3" r:cs="rId4"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/>{close}"#
    );
    drawing.source = Some((xml.into(), anchor));

    let parts = [
        ("data", "Data", data(layout)),
        ("layout", "Layout", layout.definition().0.to_owned()),
        ("quickStyle", "Style", OwnStyle::Plain.definition()),
        ("colors", "Colors", OwnColors::Accent(1).definition()),
        ("drawing", "", String::new()),
    ];
    let mut carried = Carried::default();
    for (n, (name, kind, xml)) in parts.into_iter().enumerate() {
        carried.rels.push(CarriedRel {
            id: format!("rId{}", n + 1),
            kind: match name {
                "drawing" => DRAWING_REL_KIND.to_owned(),
                "quickStyle" => format!("{OFFICE_RELS}/diagramQuickStyle"),
                _ => format!("{OFFICE_RELS}/diagram{kind}"),
            },
            target: CarriedTarget::Part(n),
        });
        carried.parts.push(CarriedPart {
            name: format!("xl/diagrams/{name}1.xml"),
            content_type: Some(match name {
                "drawing" => DRAWING_PART_TYPE.to_owned(),
                _ => format!("{TYPE}{kind}+xml"),
            }),
            bytes: xml.into_bytes().into(),
            rels: Vec::new(),
        });
    }
    let (_, (w, h)) = place_of(book, sheet, &anchor);
    let setting = Setting {
        size: (w as f64, h as f64),
        measure,
        theme: book.shape_theme(),
    };
    // The parts are written for the names a drawing part declares.
    drawing.carried = Some(Arc::new(Carried::default()));
    let opened = Opened {
        carried,
        at: [0, 1, 2, 3, 4],
    };
    let made = super::outlined(opened, &drawing, outline, setting, true)?;
    debug_assert!(
        made.source
            .as_ref()
            .is_some_and(|s| Element::parse(&s.0).is_some())
    );
    Ok(made)
}
