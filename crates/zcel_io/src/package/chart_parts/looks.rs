//! How Excel's default chart style draws the elements a chart can be
//! given: what an element added to a chart is written with, and what one
//! is that the chart's own style has no look for. An element without a
//! look makes Excel take the chart for one of no style.

use super::super::{Child, children, local};
use super::{child, declared, rebuilt};

const GRIDLINE: &str = r#"<c:spPr><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="15000"/><a:lumOff val="85000"/></a:schemeClr></a:solidFill><a:round/></a:ln><a:effectLst/></c:spPr>"#;
const MINOR_GRIDLINE: &str = r#"<c:spPr><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="5000"/><a:lumOff val="95000"/></a:schemeClr></a:solidFill><a:round/></a:ln><a:effectLst/></c:spPr>"#;
const DROP_LINE: &str = r#"<c:spPr><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="35000"/><a:lumOff val="65000"/></a:schemeClr></a:solidFill><a:round/></a:ln><a:effectLst/></c:spPr>"#;
const HIGH_LOW_LINE: &str = r#"<c:spPr><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="75000"/><a:lumOff val="25000"/></a:schemeClr></a:solidFill><a:round/></a:ln><a:effectLst/></c:spPr>"#;
const UP_BAR: &str = r#"<c:spPr><a:solidFill><a:schemeClr val="lt1"/></a:solidFill><a:ln w="9525"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="15000"/><a:lumOff val="85000"/></a:schemeClr></a:solidFill></a:ln><a:effectLst/></c:spPr>"#;
const DOWN_BAR: &str = r#"<c:spPr><a:solidFill><a:schemeClr val="dk1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill><a:ln w="9525"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill></a:ln><a:effectLst/></c:spPr>"#;
const DATA_TABLE: &str = r#"<c:spPr><a:noFill/><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="15000"/><a:lumOff val="85000"/></a:schemeClr></a:solidFill><a:round/></a:ln><a:effectLst/></c:spPr><c:txPr><a:bodyPr rot="0" spcFirstLastPara="1" vertOverflow="ellipsis" vert="horz" wrap="square" anchor="ctr" anchorCtr="1"/><a:lstStyle/><a:p><a:pPr rtl="0"><a:defRPr sz="900" b="0" i="0" u="none" strike="noStrike" kern="1200" baseline="0"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#;
const LEGEND: &str = r#"<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln><a:effectLst/></c:spPr><c:txPr><a:bodyPr rot="0" spcFirstLastPara="1" vertOverflow="ellipsis" vert="horz" wrap="square" anchor="ctr" anchorCtr="1"/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900" b="0" i="0" u="none" strike="noStrike" kern="1200" baseline="0"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#;
const TITLE: &str = r#"<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln><a:effectLst/></c:spPr><c:txPr><a:bodyPr rot="0" spcFirstLastPara="1" vertOverflow="ellipsis" vert="horz" wrap="square" anchor="ctr" anchorCtr="1"/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1400" b="0" i="0" u="none" strike="noStrike" kern="1200" spc="0" baseline="0"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#;

/// Of what a series is given: its data labels and the lines to them, its
/// error bars and what a trendline says of itself.
pub(super) const DATA_LABELS: &str = r#"<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln><a:effectLst/></c:spPr><c:txPr><a:bodyPr rot="0" spcFirstLastPara="1" vertOverflow="ellipsis" vert="horz" wrap="square" lIns="38100" tIns="19050" rIns="38100" bIns="19050" anchor="ctr" anchorCtr="1"><a:spAutoFit/></a:bodyPr><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900" b="0" i="0" u="none" strike="noStrike" kern="1200" baseline="0"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="75000"/><a:lumOff val="25000"/></a:schemeClr></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#;
/// Of labels that are callouts.
pub(super) const CALLOUTS: &str = r#"<c:spPr><a:solidFill><a:sysClr val="window" lastClr="FFFFFF"/></a:solidFill><a:ln><a:solidFill><a:sysClr val="windowText" lastClr="000000"><a:lumMod val="25000"/><a:lumOff val="75000"/></a:sysClr></a:solidFill></a:ln><a:effectLst/></c:spPr><c:txPr><a:bodyPr rot="0" spcFirstLastPara="1" vertOverflow="clip" horzOverflow="clip" vert="horz" wrap="square" lIns="38100" tIns="19050" rIns="38100" bIns="19050" anchor="ctr" anchorCtr="1"><a:spAutoFit/></a:bodyPr><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900" b="0" i="0" u="none" strike="noStrike" kern="1200" baseline="0"><a:solidFill><a:schemeClr val="dk1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#;
/// Their shape, in the extension Excel 2013 added.
pub(super) const CALLOUT_SHAPE: &str = r#"<c15:spPr xmlns:c15="http://schemas.microsoft.com/office/drawing/2012/chart"><a:prstGeom prst="wedgeRectCallout"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></c15:spPr>"#;
pub(super) const LEADER_LINES: &str = r#"<c:spPr><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="35000"/><a:lumOff val="65000"/></a:schemeClr></a:solidFill><a:round/></a:ln><a:effectLst/></c:spPr>"#;
pub(super) const ERROR_BARS: &str = r#"<c:spPr><a:noFill/><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill><a:round/></a:ln><a:effectLst/></c:spPr>"#;
pub(super) const TRENDLINE_LABEL: &str = r#"<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln><a:effectLst/></c:spPr><c:txPr><a:bodyPr rot="0" spcFirstLastPara="1" vertOverflow="ellipsis" vert="horz" wrap="square" anchor="ctr" anchorCtr="1"/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900" b="0" i="0" u="none" strike="noStrike" kern="1200" baseline="0"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#;

const CATEGORY_AXIS: &str = r#"<c:spPr><a:noFill/><a:ln w="9525" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="15000"/><a:lumOff val="85000"/></a:schemeClr></a:solidFill><a:round/></a:ln><a:effectLst/></c:spPr><c:txPr><a:bodyPr rot="-60000000" spcFirstLastPara="1" vertOverflow="ellipsis" vert="horz" wrap="square" anchor="ctr" anchorCtr="1"/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900" b="0" i="0" u="none" strike="noStrike" kern="1200" baseline="0"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#;
const VALUE_AXIS: &str = r#"<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln><a:effectLst/></c:spPr><c:txPr><a:bodyPr rot="-60000000" spcFirstLastPara="1" vertOverflow="ellipsis" vert="horz" wrap="square" anchor="ctr" anchorCtr="1"/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="900" b="0" i="0" u="none" strike="noStrike" kern="1200" baseline="0"><a:solidFill><a:schemeClr val="tx1"><a:lumMod val="65000"/><a:lumOff val="35000"/></a:schemeClr></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#;

/// How the text of a title zcel writes begins, before it has a look.
const PLAIN_TEXT: &str = "<a:bodyPr/><a:lstStyle/><a:p>";

/// The shape and text properties of the element `name`.
fn of(name: &str) -> Option<&'static str> {
    Some(match name {
        "majorGridlines" => GRIDLINE,
        "minorGridlines" => MINOR_GRIDLINE,
        "dropLines" | "serLines" => DROP_LINE,
        "hiLowLines" => HIGH_LOW_LINE,
        "upBars" => UP_BAR,
        "downBars" => DOWN_BAR,
        "dTable" => DATA_TABLE,
        "legend" => LEGEND,
        "title" => TITLE,
        "catAx" => CATEGORY_AXIS,
        "valAx" => VALUE_AXIS,
        _ => return None,
    })
}

/// The default look of the element `name`, as its `spPr` and `txPr`.
pub(super) fn parts(name: &str, decls: &str) -> Vec<Child> {
    children(&format!(
        "<c:look>{}</c:look>",
        of(name).unwrap_or_default()
    ))
    .into_iter()
    .map(|k| child(&k.name, declared(&k.xml, decls)))
    .collect()
}

/// Gives the text zcel wrote in a title of the parts `kids` the look of
/// the title's `txPr`, which Excel does not apply to it by itself.
pub(super) fn style_text(kids: &mut [Child]) {
    let look = kids
        .iter()
        .find(|k| local(&k.name) == "txPr")
        .and_then(|k| {
            let (from, to) = (k.xml.find("<a:bodyPr")?, k.xml.find("<a:endParaRPr")?);
            k.xml.get(from..to).map(str::to_owned)
        });
    if let Some(look) = look
        && let Some(tx) = kids.iter_mut().find(|k| local(&k.name) == "tx")
    {
        tx.xml = tx.xml.replacen(PLAIN_TEXT, &look, 1);
    }
}

/// `xml`, an element, with Excel's default look where it has none of its
/// own (up/down bars in each of the two); as it is when it has one.
pub(super) fn dressed(xml: &str, decls: &str) -> String {
    let mut kids = children(xml);
    let name = xml[1..]
        .split([' ', '/', '>'])
        .next()
        .map(local)
        .unwrap_or_default();
    if name == "upDownBars" {
        for k in &mut kids {
            k.xml = dressed(&k.xml, decls);
        }
    } else if of(name).is_some()
        && !kids
            .iter()
            .any(|k| matches!(local(&k.name), "spPr" | "txPr"))
    {
        let at = kids
            .iter()
            .position(|k| local(&k.name) == "extLst")
            .unwrap_or(kids.len());
        kids.splice(at..at, parts(name, decls));
        if name == "title" {
            style_text(&mut kids);
        }
    }
    rebuilt(xml, &kids).unwrap_or_else(|| xml.to_owned())
}

/// [`dressed`] for those of `kids` named in `names`.
pub(super) fn dress(kids: &mut [Child], names: &[&str], decls: &str) {
    for k in kids {
        if names.contains(&local(&k.name)) {
            k.xml = dressed(&k.xml, decls);
        }
    }
}
