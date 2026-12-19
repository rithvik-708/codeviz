//! Structural check of a `.drawio` file: it parses, ids are unique per page,
//! and every `parent`, `source` and `target` resolves.

use std::collections::BTreeSet;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::DrawioError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageReport {
    pub id: String,
    pub name: String,
    pub vertices: usize,
    pub edges: usize,
}

#[derive(Debug, Clone, Default)]
struct Page {
    report: Option<PageReport>,
    ids: BTreeSet<String>,
    refs: Vec<(String, String, String)>,
}

fn attr(e: &BytesStart<'_>, name: &str) -> Result<Option<String>, DrawioError> {
    for a in e.attributes() {
        let a = a.map_err(|err| DrawioError::Xml(err.to_string()))?;
        if a.key.as_ref() == name {
            let v = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|err| DrawioError::Xml(err.to_string()))?;
            return Ok(Some(v.into_owned()));
        }
    }
    Ok(None)
}

/// Parse a `.drawio` document and check its references.
pub fn check(xml: &str) -> Result<Vec<PageReport>, DrawioError> {
    let mut reader = Reader::from_str(xml);
    let mut pages: Vec<PageReport> = Vec::new();
    let mut page: Option<Page> = None;
    let mut object_id: Option<String> = None;
    let mut saw_mxfile = false;

    loop {
        let ev = reader
            .read_event()
            .map_err(|e| DrawioError::Xml(e.to_string()))?;
        let (e, empty) = match &ev {
            Event::Start(e) => (e, false),
            Event::Empty(e) => (e, true),
            Event::End(e) => {
                match e.local_name().as_ref() {
                    "object" | "UserObject" => object_id = None,
                    "diagram" => {
                        if let Some(p) = page.take() {
                            finish_page(p, &mut pages)?;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            Event::Eof => break,
            _ => continue,
        };
        match e.local_name().as_ref() {
            "mxfile" => saw_mxfile = true,
            "diagram" => {
                let id = attr(e, "id")?.unwrap_or_default();
                let name = attr(e, "name")?.unwrap_or_default();
                page = Some(Page {
                    report: Some(PageReport {
                        id,
                        name,
                        vertices: 0,
                        edges: 0,
                    }),
                    ..Page::default()
                });
            }
            "object" | "UserObject" => {
                let id = attr(e, "id")?
                    .ok_or_else(|| DrawioError::Invalid("object without id".into()))?;
                if !empty {
                    object_id = Some(id);
                }
            }
            "mxCell" => {
                let p = page
                    .as_mut()
                    .ok_or_else(|| DrawioError::Invalid("mxCell outside a diagram".into()))?;
                let id = attr(e, "id")?
                    .or_else(|| object_id.clone())
                    .ok_or_else(|| DrawioError::Invalid("mxCell without id".into()))?;
                if !p.ids.insert(id.clone()) {
                    return Err(DrawioError::Invalid(format!("duplicate id `{id}`")));
                }
                for key in ["parent", "source", "target"] {
                    if let Some(r) = attr(e, key)? {
                        p.refs.push((id.clone(), key.to_string(), r));
                    }
                }
                if let Some(r) = p.report.as_mut() {
                    if attr(e, "edge")?.as_deref() == Some("1") {
                        r.edges += 1;
                    } else if attr(e, "vertex")?.as_deref() == Some("1") {
                        r.vertices += 1;
                    }
                }
            }
            _ => {}
        }
    }
    if !saw_mxfile {
        return Err(DrawioError::Invalid("no <mxfile> root".into()));
    }
    if pages.is_empty() {
        return Err(DrawioError::Invalid("no <diagram> pages".into()));
    }
    Ok(pages)
}

fn finish_page(p: Page, pages: &mut Vec<PageReport>) -> Result<(), DrawioError> {
    for (id, key, target) in &p.refs {
        if !p.ids.contains(target) {
            return Err(DrawioError::Invalid(format!(
                "`{id}` has {key}=\"{target}\" which does not exist"
            )));
        }
    }
    if let Some(r) = p.report {
        pages.push(r);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = r#"<mxfile><diagram id="p" name="P"><mxGraphModel><root>
<mxCell id="0"/><mxCell id="1" parent="0"/>
<object id="a" label="A"><mxCell vertex="1" parent="1"><mxGeometry as="geometry"/></mxCell></object>
<mxCell id="b" vertex="1" parent="1"/>
<mxCell id="e" edge="1" parent="1" source="a" target="b"/>
</root></mxGraphModel></diagram></mxfile>"#;

    #[test]
    fn accepts_valid() {
        let pages = check(OK).unwrap();
        assert_eq!(
            pages,
            vec![PageReport {
                id: "p".into(),
                name: "P".into(),
                vertices: 2,
                edges: 1
            }]
        );
    }

    #[test]
    fn rejects_dangling_and_duplicates() {
        let dangling = OK.replace("target=\"b\"", "target=\"zzz\"");
        assert!(check(&dangling).unwrap_err().to_string().contains("zzz"));
        let dup = OK.replace("id=\"b\"", "id=\"a\"");
        assert!(check(&dup).unwrap_err().to_string().contains("duplicate"));
        assert!(check("<mxfile><diagram>").is_err());
    }
}
