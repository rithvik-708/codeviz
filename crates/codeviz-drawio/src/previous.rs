//! Reading the `.drawio` file a re-run replaces, as codeviz wrote it or as
//! draw.io saved it after the user edited it (attributes reordered, extra
//! attributes, `UserObject` for `object`, compressed pages).

use std::collections::BTreeMap;
use std::io::Read as _;

use base64::Engine as _;
use codeviz_core::layout::{PrevCell, Previous, REMOVED_LAYER, RawCell, Rect};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer, XmlVersion};

use crate::DrawioError;

/// The pages codeviz writes. Any other page is the user's and is kept.
const OWN_PAGES: &[&str] = &["system", "workflow", "legend"];

fn xml_err(e: impl std::fmt::Display) -> DrawioError {
    DrawioError::Xml(e.to_string())
}

fn attrs(e: &BytesStart<'_>) -> Result<BTreeMap<String, String>, DrawioError> {
    let mut out = BTreeMap::new();
    for a in e.attributes() {
        let a = a.map_err(xml_err)?;
        let v = a
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(xml_err)?
            .into_owned();
        out.insert(a.key.as_ref().to_string(), v);
    }
    Ok(out)
}

/// A page of the file: its id, its raw XML, and its graph model (decoded
/// when draw.io saved it compressed).
struct Page {
    id: String,
    raw: String,
    model: Option<String>,
}

/// A page being read: id, start, model start, model end, text content.
type OpenPage = (String, usize, Option<usize>, Option<usize>, String);

fn pages(text: &str) -> Result<Vec<Page>, DrawioError> {
    let mut reader = Reader::from_str(text);
    let mut out = Vec::new();
    let mut saw_mxfile = false;
    // The open page: id, start, model start, model end, text.
    let mut open: Option<OpenPage> = None;
    loop {
        let before = reader.buffer_position() as usize;
        let ev = reader.read_event().map_err(xml_err)?;
        let after = reader.buffer_position() as usize;
        match ev {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "mxfile" => {
                saw_mxfile = true;
            }
            Event::Start(e) if e.local_name().as_ref() == "diagram" => {
                let id = attrs(&e)?.remove("id").unwrap_or_default();
                open = Some((id, before, None, None, String::new()));
            }
            Event::Empty(e) if e.local_name().as_ref() == "diagram" => {
                let id = attrs(&e)?.remove("id").unwrap_or_default();
                out.push(Page {
                    id,
                    raw: text[before..after].to_string(),
                    model: None,
                });
            }
            Event::Start(e) if e.local_name().as_ref() == "mxGraphModel" => {
                if let Some(p) = open.as_mut()
                    && p.2.is_none()
                {
                    p.2 = Some(before);
                }
            }
            Event::End(e) if e.local_name().as_ref() == "mxGraphModel" => {
                if let Some(p) = open.as_mut() {
                    p.3 = Some(after);
                }
            }
            Event::Text(t) => {
                if let Some(p) = open.as_mut()
                    && p.2.is_none()
                {
                    p.4.push_str(&t.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Event::End(e) if e.local_name().as_ref() == "diagram" => {
                let Some((id, start, ms, me, body)) = open.take() else {
                    continue;
                };
                let model = match (ms, me) {
                    (Some(s), Some(e)) => Some(text[s..e].to_string()),
                    _ if !body.trim().is_empty() => Some(inflate(body.trim())?),
                    _ => None,
                };
                out.push(Page {
                    id,
                    raw: text[start..after].to_string(),
                    model,
                });
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !saw_mxfile {
        return Err(DrawioError::Invalid("no <mxfile> root".into()));
    }
    Ok(out)
}

/// A compressed page: base64, raw deflate, then URL-encoding.
fn inflate(b64: &str) -> Result<String, DrawioError> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| DrawioError::Invalid(format!("compressed page: {e}")))?;
    let mut s = String::new();
    flate2::read::DeflateDecoder::new(&bytes[..])
        .read_to_string(&mut s)
        .map_err(|e| DrawioError::Invalid(format!("compressed page: {e}")))?;
    url_decode(&s)
}

fn url_decode(s: &str) -> Result<String, DrawioError> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).map_err(|e| DrawioError::Invalid(format!("compressed page: {e}")))
}

/// One top-level cell of the diagram page, as read.
#[derive(Default)]
struct Cell {
    /// Attributes of `object`/`UserObject`, or of the bare `mxCell`.
    outer: BTreeMap<String, String>,
    /// Attributes of the `mxCell`.
    cell: BTreeMap<String, String>,
    geometry: BTreeMap<String, String>,
    geometry_raw: Option<String>,
    start: usize,
}

fn num(m: &BTreeMap<String, String>, k: &str) -> i32 {
    m.get(k)
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(|v| v.round() as i32)
        .unwrap_or(0)
}

fn pair(v: Option<&String>) -> Option<(i32, i32)> {
    let (a, b) = v?.split_once(',')?;
    let a = a.trim().parse::<f64>().ok()?.round() as i32;
    let b = b.trim().parse::<f64>().ok()?.round() as i32;
    Some((a, b))
}

/// The waypoints in an edge's `<mxGeometry>` (`<Array as="points">`), rounded.
fn points_of(geometry: &str) -> Vec<(i32, i32)> {
    let mut reader = Reader::from_str(geometry);
    let mut out = Vec::new();
    // Depth of the open points array, when inside one.
    let mut array: Option<usize> = None;
    let mut depth = 0usize;
    loop {
        let (e, empty) = match reader.read_event() {
            Ok(Event::Start(e)) => (e, false),
            Ok(Event::Empty(e)) => (e, true),
            Ok(Event::End(_)) => {
                if array == Some(depth) {
                    array = None;
                }
                depth = depth.saturating_sub(1);
                continue;
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        if !empty {
            depth += 1;
        }
        let Ok(a) = attrs(&e) else { continue };
        match e.local_name().as_ref() {
            "Array" if !empty && a.get("as").map(String::as_str) == Some("points") => {
                array = Some(depth);
            }
            "mxPoint" if array.is_some() => out.push((num(&a, "x"), num(&a, "y"))),
            _ => {}
        }
    }
    out
}

/// `codeviz_auto_route="x,y x,y"`.
fn route_attr(v: Option<&String>) -> Vec<(i32, i32)> {
    v.map(|v| {
        v.split_whitespace()
            .filter_map(|p| pair(Some(&p.to_string())))
            .collect()
    })
    .unwrap_or_default()
}

fn read_model(xml: &str, prev: &mut Previous) -> Result<(), DrawioError> {
    let mut reader = Reader::from_str(xml);
    let mut depth = 0usize;
    let mut cur: Option<Cell> = None;
    // Where an open <mxGeometry> started, and its depth.
    let mut geom: Option<(usize, usize)> = None;
    loop {
        let before = reader.buffer_position() as usize;
        let ev = reader.read_event().map_err(xml_err)?;
        let after = reader.buffer_position() as usize;
        match ev {
            Event::Start(e) => {
                depth += 1;
                start_tag(&e, depth, before, &mut cur, &mut geom)?;
            }
            Event::Empty(e) => {
                start_tag(&e, depth + 1, before, &mut cur, &mut geom)?;
                if e.local_name().as_ref() == "mxGeometry"
                    && let (Some(c), Some((s, _))) = (cur.as_mut(), geom.take())
                {
                    c.geometry_raw = Some(xml[s..after].to_string());
                }
                if depth + 1 == 3
                    && let Some(c) = cur.take()
                {
                    finish(c, &xml[before..after], prev);
                }
            }
            Event::End(e) => {
                if e.local_name().as_ref() == "mxGeometry"
                    && let Some((s, d)) = geom
                    && d == depth
                {
                    if let Some(c) = cur.as_mut() {
                        c.geometry_raw = Some(xml[s..after].to_string());
                    }
                    geom = None;
                }
                if depth == 3
                    && let Some(c) = cur.take()
                {
                    let start = c.start;
                    finish(c, &xml[start..after], prev);
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(())
}

/// mxGraphModel is depth 1, root depth 2, cells depth 3.
fn start_tag(
    e: &BytesStart<'_>,
    depth: usize,
    pos: usize,
    cur: &mut Option<Cell>,
    geom: &mut Option<(usize, usize)>,
) -> Result<(), DrawioError> {
    let name = e.local_name();
    let name = name.as_ref();
    if depth == 3 {
        let a = attrs(e)?;
        let mut c = Cell {
            start: pos,
            ..Cell::default()
        };
        if name == "mxCell" {
            c.cell = a.clone();
        }
        c.outer = a;
        *cur = Some(c);
        return Ok(());
    }
    let Some(c) = cur.as_mut() else {
        return Ok(());
    };
    match name {
        "mxCell" if depth == 4 => c.cell = attrs(e)?,
        "mxGeometry" if geom.is_none() && c.geometry_raw.is_none() => {
            c.geometry = attrs(e)?;
            *geom = Some((pos, depth));
        }
        _ => {}
    }
    Ok(())
}

fn finish(c: Cell, raw: &str, prev: &mut Previous) {
    let id = c.outer.get("id").cloned().unwrap_or_default();
    let parent = c.cell.get("parent").cloned();
    if id.is_empty()
        || id == "0"
        || id == REMOVED_LAYER
        || (id == "1" && parent.as_deref() == Some("0"))
    {
        return;
    }
    let source = c.cell.get("source").cloned();
    let target = c.cell.get("target").cloned();
    let raw_cell = RawCell {
        id: id.clone(),
        parent: parent.clone(),
        source: source.clone(),
        target: target.clone(),
        raw: raw.to_string(),
    };
    if parent.as_deref() == Some(REMOVED_LAYER) {
        prev.removed.push(raw_cell);
        return;
    }
    if c.outer.get("codeviz_id") != Some(&id) {
        prev.user_cells.push(raw_cell);
        return;
    }
    let edge = c.cell.get("edge").map(String::as_str) == Some("1");
    let rect = (!edge && !c.geometry.is_empty()).then(|| Rect {
        x: num(&c.geometry, "x"),
        y: num(&c.geometry, "y"),
        w: num(&c.geometry, "width"),
        h: num(&c.geometry, "height"),
    });
    prev.cells.insert(
        id,
        PrevCell {
            edge,
            group: c.outer.get("codeviz_kind").map(String::as_str) == Some("group"),
            parent: parent.unwrap_or_else(|| "1".into()),
            rect,
            auto_pos: pair(c.outer.get("codeviz_auto_pos")),
            auto_size: pair(c.outer.get("codeviz_auto_size")),
            source,
            target,
            points: c.geometry_raw.as_deref().map(points_of).unwrap_or_default(),
            auto_route: route_attr(c.outer.get("codeviz_auto_route")),
            geometry: c.geometry_raw,
            raw: raw.to_string(),
        },
    );
}

/// Read the file a re-run replaces.
pub fn read_previous(text: &str) -> Result<Previous, DrawioError> {
    let pages = pages(text)?;
    let mut prev = Previous::default();
    let main = pages
        .iter()
        .position(|p| p.id == "system" || p.id == "workflow");
    for (i, p) in pages.iter().enumerate() {
        if Some(i) == main {
            if let Some(m) = &p.model {
                read_model(m, &mut prev)?;
            }
        } else if !OWN_PAGES.contains(&p.id.as_str()) {
            prev.user_pages.push(p.raw.clone());
        }
    }
    Ok(prev)
}

/// Move a cell into the removed layer: `parent` becomes the layer, and a
/// vertex's position is shifted by `(dx, dy)` to stay where it was drawn.
pub fn relocate(raw: &str, dx: i32, dy: i32) -> Result<String, DrawioError> {
    let mut reader = Reader::from_str(raw);
    let mut writer = Writer::new(Vec::new());
    let mut depth = 0usize;
    let mut cell_depth: Option<usize> = None;
    loop {
        let ev = reader.read_event().map_err(xml_err)?;
        let (e, empty) = match ev {
            Event::Eof => break,
            Event::Start(e) => {
                depth += 1;
                (e, false)
            }
            Event::Empty(e) => (e, true),
            Event::End(e) => {
                depth = depth.saturating_sub(1);
                writer.write_event(Event::End(e)).map_err(xml_err)?;
                continue;
            }
            other => {
                writer.write_event(other).map_err(xml_err)?;
                continue;
            }
        };
        let d = if empty { depth + 1 } else { depth };
        let name = e.local_name();
        let changed = match name.as_ref() {
            "mxCell" if cell_depth.is_none() => {
                cell_depth = Some(d);
                Some(set_attrs(
                    &e,
                    &[("parent", REMOVED_LAYER.to_string())],
                    (0, 0),
                )?)
            }
            "mxGeometry" if cell_depth.is_some_and(|c| d == c + 1) => {
                let relative = attrs(&e)?.get("relative").map(String::as_str) == Some("1");
                (!relative)
                    .then(|| set_attrs(&e, &[], (dx, dy)))
                    .transpose()?
            }
            _ => None,
        };
        let out = changed.unwrap_or(e);
        let ev = if empty {
            Event::Empty(out)
        } else {
            Event::Start(out)
        };
        writer.write_event(ev).map_err(xml_err)?;
    }
    String::from_utf8(writer.into_inner()).map_err(xml_err)
}

/// A copy of a start tag with some attributes replaced and `x`/`y` shifted.
/// Values are copied as written; new values are escaped here.
fn set_attrs(
    e: &BytesStart<'_>,
    set: &[(&str, String)],
    shift: (i32, i32),
) -> Result<BytesStart<'static>, DrawioError> {
    let mut out = e.name().as_ref().to_string();
    let mut seen: Vec<&str> = Vec::new();
    let mut xy = [("x", false), ("y", false)];
    for a in e.attributes() {
        let a = a.map_err(xml_err)?;
        let key = a.key.as_ref().to_string();
        if let Some((k, v)) = set.iter().find(|(k, _)| *k == key) {
            seen.push(k);
            push(&mut out, &key, &crate::writer::xml_attr(v));
            continue;
        }
        let d = match key.as_str() {
            "x" => Some(shift.0),
            "y" => Some(shift.1),
            _ => None,
        };
        if let Some(d) = d {
            for s in xy.iter_mut().filter(|(k, _)| *k == key) {
                s.1 = true;
            }
            let v = a.value.trim().parse::<f64>().unwrap_or(0.0);
            push(&mut out, &key, &fmt_num(v + f64::from(d)));
            continue;
        }
        push(&mut out, &key, &a.value);
    }
    for (k, v) in set {
        if !seen.contains(k) {
            push(&mut out, k, &crate::writer::xml_attr(v));
        }
    }
    // draw.io leaves out a zero `x` or `y`.
    for ((k, present), d) in xy.iter().zip([shift.0, shift.1]) {
        if !present && d != 0 && set.is_empty() {
            push(&mut out, k, &d.to_string());
        }
    }
    let name_len = e.name().as_ref().len();
    Ok(BytesStart::from_content(out, name_len))
}

/// Append an attribute whose value is already escaped.
fn push(out: &mut String, key: &str, escaped: &str) {
    out.push_str(&format!(" {key}=\"{escaped}\""));
}

fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    const SAVED: &str = r#"<mxfile host="Electron" modified="2026-12-19T10:00:00Z" agent="x" version="24.7.17">
  <diagram name="System" id="system">
    <mxGraphModel dx="1200" dy="800" grid="1" gridSize="8">
      <root>
        <mxCell id="0" />
        <mxCell id="1" parent="0" />
        <object label="Backend" codeviz_kind="group" codeviz_id="grp" id="grp" codeviz_auto_pos="40,40" codeviz_auto_size="400,200">
          <mxCell style="swimlane;" parent="1" vertex="1">
            <mxGeometry x="40" y="40" width="400" height="200" as="geometry" />
          </mxCell>
        </object>
        <UserObject label="api &amp;lt;b&amp;gt;" id="api" codeviz_id="api" codeviz_kind="service" codeviz_auto_pos="24,48" codeviz_auto_size="160,64" evidence="a.py:1" placeholders="1">
          <mxCell style="rounded=1;" parent="grp" vertex="1">
            <mxGeometry x="100.5" y="64" width="160" height="64" as="geometry" />
          </mxCell>
        </UserObject>
        <object label="db" id="db" codeviz_id="db" codeviz_kind="database" codeviz_auto_pos="600,48" codeviz_auto_size="120,80">
          <mxCell style="shape=cylinder3;" parent="1" vertex="1">
            <mxGeometry x="600" y="48" width="120" height="80" as="geometry" />
          </mxCell>
        </object>
        <object label="SQL" id="e1" codeviz_id="e1" codeviz_kind="data">
          <mxCell style="edgeStyle=orthogonalEdgeStyle;" parent="1" source="api" target="db" edge="1">
            <mxGeometry relative="1" as="geometry">
              <Array as="points">
                <mxPoint x="400" y="200" />
              </Array>
            </mxGeometry>
          </mxCell>
        </object>
        <mxCell id="note-1" value="my note" style="text;" parent="1" vertex="1">
          <mxGeometry y="400" width="120" height="40" as="geometry" />
        </mxCell>
        <object label="copy" id="Xy12" codeviz_id="db" codeviz_kind="database">
          <mxCell style="shape=cylinder3;" parent="1" vertex="1">
            <mxGeometry x="900" y="48" width="120" height="80" as="geometry" />
          </mxCell>
        </object>
        <mxCell id="codeviz-removed" value="Removed since last run" parent="0" visible="0" />
        <object label="old" id="old" codeviz_id="old" codeviz_kind="service">
          <mxCell style="rounded=1;" parent="codeviz-removed" vertex="1">
            <mxGeometry x="10" y="10" width="160" height="64" as="geometry" />
          </mxCell>
        </object>
      </root>
    </mxGraphModel>
  </diagram>
  <diagram id="legend" name="Legend &amp; assumptions"><mxGraphModel><root><mxCell id="legend-0"/></root></mxGraphModel></diagram>
  <diagram id="mine" name="My notes"><mxGraphModel><root><mxCell id="m0"/></root></mxGraphModel></diagram>
</mxfile>
"#;

    #[test]
    fn reads_a_file_draw_io_saved() {
        let p = read_previous(SAVED).unwrap();
        let ids: Vec<&str> = p.cells.keys().map(String::as_str).collect();
        assert_eq!(ids, vec!["api", "db", "e1", "grp"]);
        let api = &p.cells["api"];
        assert_eq!(api.parent, "grp");
        assert_eq!(
            api.rect,
            Some(Rect {
                x: 101,
                y: 64,
                w: 160,
                h: 64
            })
        );
        assert!(api.moved());
        assert!(!p.cells["db"].moved());
        assert!(p.cells["grp"].group);
        let e = &p.cells["e1"];
        assert!(e.edge);
        assert_eq!(e.source.as_deref(), Some("api"));
        assert!(
            e.geometry
                .as_deref()
                .unwrap()
                .contains("<mxPoint x=\"400\"")
        );
        // The user's note and the user's copy of a codeviz box are the user's.
        let user: Vec<&str> = p.user_cells.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(user, vec!["note-1", "Xy12"]);
        assert!(p.user_cells[0].raw.starts_with("<mxCell id=\"note-1\""));
        assert!(p.user_cells[0].raw.ends_with("</mxCell>"));
        assert_eq!(p.removed.len(), 1);
        assert_eq!(p.removed[0].id, "old");
        assert_eq!(p.user_pages.len(), 1);
        assert!(p.user_pages[0].contains("My notes"));
    }

    #[test]
    fn reads_a_compressed_page() {
        let model = r#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><object id="a" codeviz_id="a" codeviz_auto_pos="0,0"><mxCell parent="1" vertex="1"><mxGeometry x="8" width="16" height="16" as="geometry"/></mxCell></object></root></mxGraphModel>"#;
        // draw.io: encodeURIComponent, raw deflate, base64.
        let encoded: String = model
            .bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect();
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(encoded.as_bytes()).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(z.finish().unwrap());
        let file =
            format!(r#"<mxfile><diagram id="system" name="System">{b64}</diagram></mxfile>"#);
        let p = read_previous(&file).unwrap();
        let a = &p.cells["a"];
        assert_eq!(
            a.rect,
            Some(Rect {
                x: 8,
                y: 0,
                w: 16,
                h: 16
            })
        );
        assert!(a.moved());
    }

    #[test]
    fn rejects_what_is_not_a_drawio_file() {
        assert!(read_previous("hello").is_err());
        assert!(read_previous("<svg/>").is_err());
    }

    #[test]
    fn relocates_into_the_removed_layer() {
        let p = read_previous(SAVED).unwrap();
        let raw = relocate(&p.cells["api"].raw, 40, 40).unwrap();
        assert!(raw.contains("parent=\"codeviz-removed\""), "{raw}");
        assert!(raw.contains("x=\"140.5\" y=\"104\""), "{raw}");
        // Labels stay escaped exactly as they were.
        assert!(raw.contains("label=\"api &amp;lt;b&amp;gt;\""), "{raw}");
        let note = relocate(&p.user_cells[0].raw, 0, 16).unwrap();
        assert!(note.contains("y=\"416\""), "{note}");
        // A missing x stays missing when it does not move.
        assert!(!note.contains(" x="), "{note}");
    }
}
