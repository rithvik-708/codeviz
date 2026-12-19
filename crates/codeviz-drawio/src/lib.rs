//! codeviz-drawio: mxGraph XML writer with style presets, a legend page, and a
//! structural checker for the files it writes.

pub mod check;
pub mod previous;
pub mod styles;
pub mod writer;

use codeviz_core::error::StageError;
use codeviz_core::layout::Previous;
use codeviz_core::pipeline::{RenderInput, Renderer};
use thiserror::Error;

pub use check::{PageReport, check};
pub use styles::StylePresets;

#[derive(Debug, Error)]
pub enum DrawioError {
    #[error("invalid style presets: {0}")]
    Styles(String),
    #[error("node `{0}` has no layout position")]
    MissingLayout(String),
    #[error("xml error: {0}")]
    Xml(String),
    #[error("invalid drawio document: {0}")]
    Invalid(String),
}

impl From<DrawioError> for StageError {
    fn from(e: DrawioError) -> Self {
        StageError::new("render", e.to_string())
    }
}

/// Renders `.drawio` files.
#[derive(Debug, Clone)]
pub struct DrawioRenderer {
    pub styles: StylePresets,
}

impl DrawioRenderer {
    pub fn new(styles: StylePresets) -> Self {
        DrawioRenderer { styles }
    }

    pub fn builtin() -> Result<Self, DrawioError> {
        Ok(DrawioRenderer::new(StylePresets::builtin()?))
    }
}

impl Renderer for DrawioRenderer {
    fn extension(&self) -> &str {
        "drawio"
    }

    fn render(&self, input: &RenderInput<'_>) -> Result<String, StageError> {
        let xml = writer::render(input, &self.styles)?;
        // Never write a file draw.io would reject.
        check(&xml)?;
        Ok(xml)
    }

    fn read_previous(&self, text: &str) -> Result<Previous, StageError> {
        Ok(previous::read_previous(text)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codeviz_core::facts::{Fact, FactId, FactKind, Facts, Span};
    use codeviz_core::ir::{
        Diagram, DiagramKind, Edge, EdgeKind, Group, GroupKind, Node, NodeKind,
    };
    use codeviz_core::layout::{Layout, Rect};
    use codeviz_core::stack::SignalKind;

    fn sample() -> (Diagram, Layout, Facts) {
        let fact = Fact {
            id: FactId("f1".into()),
            span: Span::line("docker-compose.yml", 9),
            scope: None,
            kind: FactKind::Stack {
                signal: SignalKind::DependsOn,
                value: "db".into(),
                detail: None,
            },
        };
        let node = |id: &str, kind, group: Option<&str>| Node {
            id: id.into(),
            label: format!("{id} <&>"),
            kind,
            tech: Some("Tech \"x\"".into()),
            group: group.map(str::to_string),
            description: None,
            evidence: vec![FactId("f1".into())],
        };
        let d = Diagram {
            kind: DiagramKind::System,
            title: "demo — system".into(),
            groups: vec![Group {
                id: "grp".into(),
                label: "Backend".into(),
                kind: GroupKind::Deployment,
            }],
            nodes: vec![
                node("api", NodeKind::Service, Some("grp")),
                node("db", NodeKind::Database, Some("grp")),
                node("user", NodeKind::Actor, None),
            ],
            edges: vec![
                Edge {
                    id: "e1".into(),
                    from: "api".into(),
                    to: "db".into(),
                    label: Some("SQL".into()),
                    kind: EdgeKind::Data,
                    evidence: vec![FactId("f1".into())],
                },
                Edge {
                    id: "e2".into(),
                    from: "user".into(),
                    to: "api".into(),
                    label: None,
                    kind: EdgeKind::Sync,
                    evidence: vec![],
                },
            ],
            notes: vec!["Assumed <x> & y".into()],
            questions: vec![],
        };
        let mut l = Layout::default();
        l.groups.insert(
            "grp".into(),
            Rect {
                x: 160,
                y: 40,
                w: 400,
                h: 200,
            },
        );
        l.nodes.insert(
            "api".into(),
            Rect {
                x: 24,
                y: 48,
                w: 160,
                h: 64,
            },
        );
        l.nodes.insert(
            "db".into(),
            Rect {
                x: 224,
                y: 48,
                w: 120,
                h: 80,
            },
        );
        l.nodes.insert(
            "user".into(),
            Rect {
                x: 40,
                y: 40,
                w: 40,
                h: 64,
            },
        );
        (d, l, Facts::new(vec![fact]))
    }

    #[test]
    fn renders_valid_round_trippable_xml() {
        let (d, l, f) = sample();
        let r = DrawioRenderer::builtin().unwrap();
        let prev = Previous::default();
        let input = RenderInput {
            diagram: &d,
            layout: &l,
            placed: &l,
            facts: &f,
            answered: &[],
            previous: &prev,
        };
        let xml = r.render(&input).unwrap();
        let pages = check(&xml).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].id, "system");
        assert_eq!(pages[0].vertices, 4);
        assert_eq!(pages[0].edges, 2);
        assert_eq!(pages[1].name, "Legend & assumptions");
        // Children point at their container; evidence and inferred markers are present.
        assert!(xml.contains("vertex=\"1\" parent=\"grp\""));
        assert!(xml.contains("evidence=\"docker-compose.yml:9\""));
        assert!(xml.contains("inferred=\"1\""));
        assert!(xml.contains("dashed=1;strokeColor=#999999"));
        // HTML label escaped twice: once for HTML, once for the XML attribute.
        assert!(xml.contains("api &amp;lt;&amp;amp;&amp;gt;"));
        // Same input, same bytes.
        assert_eq!(xml, r.render(&input).unwrap());
    }

    #[test]
    fn missing_layout_is_an_error() {
        let (d, mut l, f) = sample();
        l.nodes.remove("db");
        let r = DrawioRenderer::builtin().unwrap();
        let err = r
            .render(&RenderInput {
                diagram: &d,
                layout: &l,
                placed: &l,
                facts: &f,
                answered: &[],
                previous: &Previous::default(),
            })
            .unwrap_err();
        assert!(err.to_string().contains("db"));
    }
}
