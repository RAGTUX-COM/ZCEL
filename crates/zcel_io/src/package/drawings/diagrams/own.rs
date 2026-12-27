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
    fn definition(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Blocks => (include_str!("own/blocks.xml"), "blocks", "list"),
            Self::Bars => (include_str!("own/bars.xml"), "bars", "list"),
            Self::Steps => (include_str!("own/steps.xml"), "steps", "process"),
            Self::Cycle => (include_str!("own/round.xml"), "round", "cycle"),
            Self::Hierarchy => (include_str!("own/tree.xml"), "tree", "hierarchy"),
        }
    }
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
const LOOKS: [(&str, Paint); 32] = [
    ("node0", Paint::Solid),
    ("node1", Paint::Solid),
    ("node2", Paint::Solid),
    ("node3", Paint::Solid),
    ("node4", Paint::Solid),
    ("lnNode1", Paint::Solid),
    ("vennNode1", Paint::Light),
    ("alignNode1", Paint::Solid),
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
    ("fgAcc1", Paint::Light),
    ("bgAcc1", Paint::Light),
    ("bgAccFollowNode1", Paint::Light),
    ("alignAccFollowNode1", Paint::Light),
    ("bgShp", Paint::Light),
    ("revTx", Paint::Words),
];

fn colors() -> String {
    let accent = r#"<a:schemeClr val="accent1"/>"#;
    let light = r#"<a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr>"#;
    let of =
        |name: &str, color: &str| format!(r#"<a:schemeClr val="{name}">{color}</a:schemeClr>"#);
    let none = of("lt1", r#"<a:alpha val="0"/>"#);
    let (white, dark) = (of("lt1", ""), of("dk1", ""));
    let labels: String = LOOKS
        .iter()
        .map(|(name, paint)| {
            let (fill, line, words) = match paint {
                Paint::Solid => (accent, white.as_str(), white.as_str()),
                Paint::Light => (light, light, dark.as_str()),
                Paint::Line => (accent, accent, dark.as_str()),
                Paint::Words => (none.as_str(), none.as_str(), dark.as_str()),
            };
            format!(
                r#"<dgm:styleLbl name="{name}"><dgm:fillClrLst meth="repeat">{fill}</dgm:fillClrLst><dgm:linClrLst meth="repeat">{line}</dgm:linClrLst><dgm:effectClrLst/><dgm:txLinClrLst/><dgm:txFillClrLst meth="repeat">{words}</dgm:txFillClrLst><dgm:txEffectClrLst/></dgm:styleLbl>"#
            )
        })
        .collect();
    format!(
        r#"{PROLOG}<dgm:colorsDef xmlns:dgm="{DGM_NS}" xmlns:a="{A_NS}" uniqueId="urn:zcel.org/diagram/colors/accent1"><dgm:title val="Accent 1"/><dgm:desc val=""/><dgm:catLst><dgm:cat type="accent1" pri="100"/></dgm:catLst>{labels}</dgm:colorsDef>"#
    )
}

fn style() -> String {
    let scene = r#"<dgm:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></dgm:scene3d>"#;
    let labels: String = LOOKS
        .iter()
        .map(|(name, paint)| {
            let (line, fill, words) = match paint {
                Paint::Solid => (2, 1, "lt1"),
                Paint::Light => (0, 1, "dk1"),
                Paint::Line => (2, 0, "tx1"),
                Paint::Words => (0, 0, "tx1"),
            };
            let of = |tag: &str, n: u32| {
                format!(r#"<a:{tag} idx="{n}"><a:scrgbClr r="0" g="0" b="0"/></a:{tag}>"#)
            };
            let (line, fill, effect) = (of("lnRef", line), of("fillRef", fill), of("effectRef", 0));
            format!(
                r#"<dgm:styleLbl name="{name}">{scene}<dgm:sp3d/><dgm:txPr/><dgm:style>{line}{fill}{effect}<a:fontRef idx="minor"><a:schemeClr val="{words}"/></a:fontRef></dgm:style></dgm:styleLbl>"#
            )
        })
        .collect();
    format!(
        r#"{PROLOG}<dgm:styleDef xmlns:dgm="{DGM_NS}" xmlns:a="{A_NS}" uniqueId="urn:zcel.org/diagram/style/plain"><dgm:title val="Plain"/><dgm:desc val=""/><dgm:catLst><dgm:cat type="simple" pri="100"/></dgm:catLst>{scene}{labels}</dgm:styleDef>"#
    )
}

/// The data of a diagram that says nothing yet.
fn data(layout: OwnLayout) -> String {
    let (_, id, group) = layout.definition();
    let doc = zcel_core::new_guid();
    format!(
        r#"{PROLOG}<dgm:dataModel xmlns:dgm="{DGM_NS}" xmlns:a="{A_NS}"><dgm:ptLst><dgm:pt modelId="{doc}" type="doc"><dgm:prSet loTypeId="urn:zcel.org/diagram/layout/{id}" loCatId="{group}" qsTypeId="urn:zcel.org/diagram/style/plain" qsCatId="simple" csTypeId="urn:zcel.org/diagram/colors/accent1" csCatId="accent1"/><dgm:spPr/><dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t></dgm:pt></dgm:ptLst><dgm:cxnLst/><dgm:bg/><dgm:whole/><dgm:extLst><a:ext uri="{DSP_NS}"><dsp:dataModelExt xmlns:dsp="{DSP_NS}" relId="rId5" minVer="{DGM_NS}"/></a:ext></dgm:extLst></dgm:dataModel>"#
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
        ("quickStyle", "Style", style()),
        ("colors", "Colors", colors()),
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
