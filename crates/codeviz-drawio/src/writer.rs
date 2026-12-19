//! Writes uncompressed mxGraph XML. Output depends only on the input, so the
//! same diagram always gives byte-identical files.

use std::fmt::Write as _;

use std::collections::BTreeSet;

use codeviz_core::ir::{Answered, Diagram, DiagramKind, EdgeKind, Node, NodeKind};
use codeviz_core::layout::{Previous, REMOVED_LAYER, RawCell, Rect, Route};
use codeviz_core::pipeline::RenderInput;

use crate::DrawioError;
use crate::styles::StylePresets;

/// Escape text for a double-quoted XML attribute.
pub fn xml_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c => out.push(c),
        }
    }
    out
}

/// Escape text placed inside an HTML label (`html=1`).
pub fn html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

struct Out {
    buf: String,
}

impl Out {
    fn line(&mut self, indent: usize, s: &str) {
        for _ in 0..indent {
            self.buf.push_str("  ");
        }
        self.buf.push_str(s);
        self.buf.push('\n');
    }
}

fn attrs(pairs: &[(&str, &str)]) -> String {
    let mut s = String::new();
    for (k, v) in pairs {
        let _ = write!(s, " {k}=\"{}\"", xml_attr(v));
    }
    s
}

fn geometry(r: &Rect) -> String {
    format!(
        "<mxGeometry x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" as=\"geometry\"/>",
        r.x, r.y, r.w, r.h
    )
}

fn node_label(n: &Node, styles: &StylePresets) -> String {
    let mut label = html(&n.label);
    if let Some(t) = &n.tech {
        let _ = write!(
            label,
            "<br><span style=\"{}\">{}</span>",
            styles.other("tech"),
            html(t)
        );
    }
    label
}

const MODEL_ATTRS: &str = "grid=\"1\" gridSize=\"8\" guides=\"1\" tooltips=\"1\" connect=\"1\" arrows=\"1\" fold=\"1\" page=\"0\" pageScale=\"1\" math=\"0\" shadow=\"0\"";

/// `x,y x,y`.
fn points_attr(points: &[(i32, i32)]) -> String {
    points
        .iter()
        .map(|(x, y)| format!("{x},{y}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `num / den` as a short decimal (six places at most, no trailing zeros).
fn fraction(num: i32, den: i32) -> String {
    if den <= 0 {
        return "0".into();
    }
    let (num, den) = (i64::from(num), i64::from(den));
    let sign = if num < 0 { "-" } else { "" };
    let num = num.abs();
    let micros = (2 * num * 1_000_000 + den) / (2 * den);
    let (whole, frac) = (micros / 1_000_000, micros % 1_000_000);
    if frac == 0 {
        return format!("{sign}{whole}");
    }
    let digits = format!("{frac:06}");
    format!("{sign}{whole}.{}", digits.trim_end_matches('0'))
}

/// The style keys that pin a routed edge's ends.
fn anchors(r: &Route) -> String {
    let mut s = format!(
        "exitX={};exitY={};",
        fraction(r.exit.dx, r.exit.w),
        fraction(r.exit.dy, r.exit.h)
    );
    if !r.exit.perimeter {
        s.push_str("exitPerimeter=0;");
    }
    s.push_str(&format!(
        "entryX={};entryY={};",
        fraction(r.entry.dx, r.entry.w),
        fraction(r.entry.dy, r.entry.h)
    ));
    if !r.entry.perimeter {
        s.push_str("entryPerimeter=0;");
    }
    s
}

fn auto_attrs(r: &Rect) -> (String, String) {
    (format!("{},{}", r.x, r.y), format!("{},{}", r.w, r.h))
}

/// Render the diagram page and the legend page as a complete `.drawio` file,
/// keeping what the user added to the file it replaces.
pub fn render(input: &RenderInput<'_>, styles: &StylePresets) -> Result<String, DrawioError> {
    let RenderInput {
        diagram: d,
        layout,
        placed,
        facts,
        answered,
        previous,
    } = *input;
    let mut o = Out { buf: String::new() };
    o.line(0, "<mxfile host=\"codeviz\" version=\"1\">");
    let (page_id, page_name) = match d.kind {
        DiagramKind::System => ("system", "System"),
        DiagramKind::Workflow => ("workflow", "Workflow"),
    };
    o.line(
        1,
        &format!("<diagram id=\"{page_id}\" name=\"{page_name}\">"),
    );
    o.line(2, &format!("<mxGraphModel {MODEL_ATTRS}>"));
    o.line(3, "<root>");
    o.line(4, "<mxCell id=\"0\"/>");
    o.line(4, "<mxCell id=\"1\" parent=\"0\"/>");

    for g in &d.groups {
        let Some(r) = layout.groups.get(&g.id) else {
            // A container with no members is not drawn.
            continue;
        };
        let style = match g.kind {
            codeviz_core::ir::GroupKind::Lane => styles.other("lane"),
            _ => styles.other("group"),
        };
        let (pos, size) = auto_attrs(placed.groups.get(&g.id).unwrap_or(r));
        o.line(
            4,
            &format!(
                "<object{}>",
                attrs(&[
                    ("id", &g.id),
                    ("label", &html(&g.label)),
                    ("codeviz_id", &g.id),
                    ("codeviz_kind", "group"),
                    ("codeviz_auto_pos", &pos),
                    ("codeviz_auto_size", &size),
                ])
            ),
        );
        o.line(
            5,
            &format!(
                "<mxCell style=\"{}\" vertex=\"1\" parent=\"1\">",
                xml_attr(style)
            ),
        );
        o.line(6, &geometry(r));
        o.line(5, "</mxCell>");
        o.line(4, "</object>");
    }

    for n in &d.nodes {
        let r = layout
            .nodes
            .get(&n.id)
            .ok_or_else(|| DrawioError::MissingLayout(n.id.clone()))?;
        let spans = facts.spans_of(&n.evidence);
        let tooltip = match &n.description {
            Some(desc) => desc.clone(),
            None => [n.tech.clone(), spans.first().cloned()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
        };
        let parent = n
            .group
            .as_deref()
            .filter(|g| layout.groups.contains_key(*g))
            .unwrap_or("1");
        let (pos, size) = auto_attrs(placed.nodes.get(&n.id).unwrap_or(r));
        let evidence = spans.join(", ");
        let mut a: Vec<(&str, &str)> = vec![("id", &n.id), ("label", "")];
        let label = node_label(n, styles);
        a[1].1 = &label;
        if !tooltip.is_empty() {
            a.push(("tooltip", &tooltip));
        }
        a.extend([
            ("codeviz_id", n.id.as_str()),
            ("codeviz_kind", n.kind.as_str()),
            ("codeviz_auto_pos", pos.as_str()),
            ("codeviz_auto_size", size.as_str()),
            ("evidence", evidence.as_str()),
        ]);
        o.line(4, &format!("<object{}>", attrs(&a)));
        o.line(
            5,
            &format!(
                "<mxCell style=\"{}\" vertex=\"1\" parent=\"{}\">",
                xml_attr(styles.node(n.kind)),
                xml_attr(parent)
            ),
        );
        o.line(6, &geometry(r));
        o.line(5, "</mxCell>");
        o.line(4, "</object>");
    }

    for e in &d.edges {
        let inferred = e.is_inferred();
        let mut label = e.label.as_deref().map(html).unwrap_or_default();
        if let EdgeKind::Branch { condition } = &e.kind
            && label.is_empty()
        {
            label = html(condition);
        }
        if inferred {
            label = if label.is_empty() {
                "inferred".into()
            } else {
                format!("{label} (inferred)")
            };
        }
        let evidence = facts.spans_of(&e.evidence).join(", ");
        let route = layout.edges.get(&e.id);
        // codeviz's own route, recorded so a re-run can tell it from one the user bent.
        let auto_route = route.map(|r| points_attr(&r.points)).unwrap_or_default();
        let mut a: Vec<(&str, &str)> = vec![
            ("id", &e.id),
            ("label", &label),
            ("codeviz_id", &e.id),
            ("codeviz_kind", e.kind.as_str()),
            ("evidence", &evidence),
        ];
        if inferred {
            a.push(("inferred", "1"));
        }
        if !auto_route.is_empty() {
            a.push(("codeviz_auto_route", &auto_route));
        }
        // An edge the user bent keeps its waypoints, and draw.io picks its ends.
        let kept = previous
            .cells
            .get(&e.id)
            .filter(|c| {
                c.bent()
                    && c.source.as_deref() == Some(e.from.as_str())
                    && c.target.as_deref() == Some(e.to.as_str())
            })
            .and_then(|c| c.geometry.as_deref());
        let mut style = styles.edge(&e.kind, inferred);
        if kept.is_none()
            && let Some(r) = route
        {
            style.push_str(&anchors(r));
        }
        o.line(4, &format!("<object{}>", attrs(&a)));
        o.line(
            5,
            &format!(
                "<mxCell style=\"{}\" edge=\"1\" parent=\"1\" source=\"{}\" target=\"{}\">",
                xml_attr(&style),
                xml_attr(&e.from),
                xml_attr(&e.to)
            ),
        );
        let label_x = match route {
            Some(r) if r.label != 0 => format!(" x=\"{}\"", fraction(r.label, 1000)),
            _ => String::new(),
        };
        match (kept, route) {
            (Some(g), _) => o.line(6, g),
            (None, Some(r)) if !r.points.is_empty() => {
                o.line(
                    6,
                    &format!("<mxGeometry{label_x} relative=\"1\" as=\"geometry\">"),
                );
                o.line(7, "<Array as=\"points\">");
                for (x, y) in &r.points {
                    o.line(8, &format!("<mxPoint x=\"{x}\" y=\"{y}\"/>"));
                }
                o.line(7, "</Array>");
                o.line(6, "</mxGeometry>");
            }
            _ => o.line(
                6,
                &format!("<mxGeometry{label_x} relative=\"1\" as=\"geometry\"/>"),
            ),
        }
        o.line(5, "</mxCell>");
        o.line(4, "</object>");
    }

    let mut drawn: BTreeSet<String> = ["0", "1"].into_iter().map(String::from).collect();
    drawn.extend(layout.groups.keys().cloned());
    drawn.extend(d.nodes.iter().map(|n| n.id.clone()));
    drawn.extend(d.edges.iter().map(|e| e.id.clone()));
    let removed = removed_cells(previous, &drawn)?;
    let users: Vec<&RawCell> = previous
        .user_cells
        .iter()
        .filter(|c| !drawn.contains(&c.id) && !removed.iter().any(|r| r.id == c.id))
        .collect();
    let mut all = drawn.clone();
    all.extend(users.iter().map(|c| c.id.clone()));
    all.extend(removed.iter().map(|c| c.id.clone()));
    if !removed.is_empty() {
        all.insert(REMOVED_LAYER.to_string());
    }
    let resolves = |c: &RawCell| {
        [&c.parent, &c.source, &c.target]
            .into_iter()
            .flatten()
            .all(|r| all.contains(r))
    };
    // What the user added to the page.
    for c in users.into_iter().filter(|c| resolves(c)) {
        o.line(4, &c.raw);
    }
    let removed: Vec<&RawCell> = removed.iter().filter(|c| resolves(c)).collect();
    if !removed.is_empty() {
        o.line(
            4,
            &format!(
                "<mxCell id=\"{REMOVED_LAYER}\" value=\"Removed since last run\" parent=\"0\" visible=\"0\"/>"
            ),
        );
        for c in &removed {
            o.line(4, &c.raw);
        }
    }

    o.line(3, "</root>");
    o.line(2, "</mxGraphModel>");
    o.line(1, "</diagram>");
    let boxes = removed.iter().filter(|c| c.source.is_none()).count();
    legend(&mut o, d, answered, boxes, styles);
    for p in &previous.user_pages {
        o.line(1, p);
    }
    o.line(0, "</mxfile>");
    Ok(o.buf)
}

/// Cells of the previous file that this run no longer draws, moved into the
/// removed layer, after those already there. Positions inside a container
/// become positions on the page.
fn removed_cells(
    previous: &Previous,
    drawn: &BTreeSet<String>,
) -> Result<Vec<RawCell>, DrawioError> {
    let mut out: Vec<RawCell> = Vec::new();
    for c in &previous.removed {
        if !drawn.contains(&c.id) {
            out.push(c.clone());
        }
    }
    for (id, c) in &previous.cells {
        if drawn.contains(id) || out.iter().any(|r| &r.id == id) {
            continue;
        }
        let (dx, dy) = previous
            .cells
            .get(&c.parent)
            .and_then(|p| p.rect)
            .map(|r| (r.x, r.y))
            .unwrap_or((0, 0));
        let (dx, dy) = if c.edge { (0, 0) } else { (dx, dy) };
        out.push(RawCell {
            id: id.clone(),
            parent: Some(REMOVED_LAYER.to_string()),
            source: c.source.clone(),
            target: c.target.clone(),
            raw: crate::previous::relocate(&c.raw, dx, dy)?,
        });
    }
    Ok(out)
}

/// The "Legend & assumptions" page: node kinds, edge styles, inferred edges,
/// answered questions and notes.
fn legend(o: &mut Out, d: &Diagram, answered: &[Answered], removed: usize, styles: &StylePresets) {
    o.line(
        1,
        "<diagram id=\"legend\" name=\"Legend &amp; assumptions\">",
    );
    o.line(2, &format!("<mxGraphModel {MODEL_ATTRS}>"));
    o.line(3, "<root>");
    o.line(4, "<mxCell id=\"legend-0\"/>");
    o.line(4, "<mxCell id=\"legend-1\" parent=\"legend-0\"/>");

    let text_cell =
        |o: &mut Out, id: &str, value: &str, style: &str, r: Rect| {
            o.line(4, &format!(
            "<mxCell id=\"{id}\" value=\"{}\" style=\"{}\" vertex=\"1\" parent=\"legend-1\">",
            xml_attr(value),
            xml_attr(style)
        ));
            o.line(5, &geometry(&r));
            o.line(4, "</mxCell>");
        };

    text_cell(
        o,
        "legend-title",
        &html(&d.title),
        styles.other("title"),
        Rect {
            x: 40,
            y: 24,
            w: 640,
            h: 32,
        },
    );
    text_cell(
        o,
        "legend-kinds",
        "<b>Node kinds</b>",
        styles.other("text"),
        Rect {
            x: 40,
            y: 64,
            w: 320,
            h: 24,
        },
    );

    let used: Vec<NodeKind> = NodeKind::ALL
        .iter()
        .copied()
        .filter(|k| d.nodes.iter().any(|n| n.kind == *k))
        .collect();
    let mut y = 96;
    for (i, k) in used.iter().enumerate() {
        let (col, row) = (i % 4, i / 4);
        let (w, h) = match k {
            NodeKind::Actor => (40, 64),
            NodeKind::Database | NodeKind::Cache => (96, 72),
            _ => (128, 56),
        };
        let x = 40 + col as i32 * 176 + (128 - w) / 2;
        let ry = 96 + row as i32 * 112;
        text_cell(
            o,
            &format!("legend-kind-{}", k.as_str()),
            k.display_name(),
            styles.node(*k),
            Rect { x, y: ry, w, h },
        );
        y = ry + 112;
    }

    text_cell(
        o,
        "legend-edges",
        "<b>Edges</b>",
        styles.other("text"),
        Rect {
            x: 40,
            y,
            w: 320,
            h: 24,
        },
    );
    y += 32;
    let mut samples: Vec<(&str, EdgeKind, bool)> = vec![
        ("sync call", EdgeKind::Sync, false),
        ("async / messages", EdgeKind::Async, false),
        ("data access", EdgeKind::Data, false),
    ];
    if d.kind == DiagramKind::Workflow {
        samples.push(("navigation", EdgeKind::Navigation, false));
        samples.push((
            "branch",
            EdgeKind::Branch {
                condition: String::new(),
            },
            false,
        ));
    }
    samples.push(("inferred (no evidence)", EdgeKind::Sync, true));
    for (name, kind, inferred) in samples {
        let id = format!(
            "legend-edge-{}",
            if inferred { "inferred" } else { kind.as_str() }
        );
        o.line(
            4,
            &format!(
                "<mxCell id=\"{id}\" value=\"{}\" style=\"{}\" edge=\"1\" parent=\"legend-1\">",
                xml_attr(name),
                xml_attr(&format!(
                    "{}labelPosition=right;align=left;",
                    styles.edge(&kind, inferred)
                ))
            ),
        );
        o.line(5, "<mxGeometry relative=\"1\" as=\"geometry\">");
        o.line(
            6,
            &format!("<mxPoint x=\"40\" y=\"{y}\" as=\"sourcePoint\"/>"),
        );
        o.line(
            6,
            &format!("<mxPoint x=\"160\" y=\"{y}\" as=\"targetPoint\"/>"),
        );
        o.line(5, "</mxGeometry>");
        o.line(4, "</mxCell>");
        y += 32;
    }

    // Text sections.
    let label_of = |id: &str| -> String {
        d.nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.label.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let inferred: Vec<String> = d
        .edges
        .iter()
        .filter(|e| e.is_inferred())
        .map(|e| format!("{} → {}", label_of(&e.from), label_of(&e.to)))
        .collect();
    let answers: Vec<String> = answered
        .iter()
        .map(|a| {
            let src = match a.source {
                codeviz_core::ir::AnswerSource::Saved => "saved answer",
                codeviz_core::ir::AnswerSource::User => "answered",
                codeviz_core::ir::AnswerSource::Default => "default",
            };
            format!("{} → {} ({src})", a.text, a.answer)
        })
        .collect();
    let section = |title: &str, items: &[String]| -> (String, usize) {
        let mut s = format!("<b>{}</b><br>", html(title));
        if items.is_empty() {
            s.push_str("<i>none</i><br>");
            return (s, 2);
        }
        for it in items {
            let _ = write!(s, "• {}<br>", html(it));
        }
        (s, items.len() + 1)
    };
    let mut body = String::new();
    let mut lines = 0;
    for (title, items) in [
        (
            "Inferred edges (no file:line evidence, drawn dashed)",
            &inferred,
        ),
        ("Assumptions & notes", &d.notes),
        ("Clarifying questions", &answers),
    ] {
        let (s, n) = section(title, items);
        body.push_str(&s);
        body.push_str("<br>");
        lines += n + 1;
    }
    if removed > 0 {
        let what = if removed == 1 {
            "1 box"
        } else {
            &format!("{removed} boxes")
        };
        let _ = write!(
            body,
            "<b>Removed since last run</b><br>• {what} no longer in the code, kept on the hidden layer “Removed since last run” (Edit → Layers).<br><br>"
        );
        lines += 3;
    }
    body.push_str("<i>Every box and arrow keeps its source locations in the <b>evidence</b> property (Edit Data).</i>");
    lines += 2;
    let h = ((lines as i32 * 18 + 24 + 7) / 8) * 8;
    text_cell(
        o,
        "legend-notes",
        &body,
        styles.other("text"),
        Rect {
            x: 760,
            y: 64,
            w: 560,
            h,
        },
    );

    o.line(3, "</root>");
    o.line(2, "</mxGraphModel>");
    o.line(1, "</diagram>");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaping() {
        assert_eq!(
            xml_attr("a<b & \"c\"\nd"),
            "a&lt;b &amp; &quot;c&quot;&#10;d"
        );
        assert_eq!(html("<x>&"), "&lt;x&gt;&amp;");
    }
}
