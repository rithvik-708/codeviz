//! Stable re-runs: drawing over an existing file keeps what the user did.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use codeviz_drawio::check;
use codeviz_drawio::previous::read_previous;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dest = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &dest);
        } else {
            std::fs::copy(e.path(), dest).unwrap();
        }
    }
}

/// A copy of `compose-multi` and where its diagram goes.
struct Repo {
    _dir: tempfile::TempDir,
    root: PathBuf,
    out: PathBuf,
    cache: PathBuf,
}

fn repo() -> Repo {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("shop");
    copy_dir(&fixture("compose-multi"), &root);
    let out = dir.path().join("system.drawio");
    let cache = dir.path().join("cache");
    Repo {
        _dir: dir,
        root,
        out,
        cache,
    }
}

impl Repo {
    /// Draw, and return the JSON result.
    fn draw(&self) -> serde_json::Value {
        let o = Command::new(env!("CARGO_BIN_EXE_codeviz"))
            .env("CODEVIZ_CACHE_DIR", &self.cache)
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("OPENAI_API_KEY")
            .env("OLLAMA_HOST", "http://127.0.0.1:9")
            .args([
                "system",
                "--no-llm",
                "--non-interactive",
                "--no-open",
                "--json",
            ])
            .arg(&self.root)
            .arg("--out")
            .arg(&self.out)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice(&o.stdout).unwrap()
    }

    fn xml(&self) -> String {
        std::fs::read_to_string(&self.out).unwrap()
    }

    fn edit(&self, f: impl FnOnce(String) -> String) {
        std::fs::write(&self.out, f(self.xml())).unwrap();
    }
}

/// The `<mxGeometry ...>` tag of a cell.
fn geometry_of<'a>(xml: &'a str, id: &str) -> &'a str {
    let at = xml.find(&format!("<object id=\"{id}\"")).unwrap();
    let g = at + xml[at..].find("<mxGeometry").unwrap();
    &xml[g..g + xml[g..].find('>').unwrap()]
}

fn attr<'a>(tag: &'a str, key: &str) -> &'a str {
    let s = tag.find(&format!(" {key}=\"")).unwrap() + key.len() + 3;
    &tag[s..s + tag[s..].find('"').unwrap()]
}

/// Set a cell's position as draw.io would after a drag.
fn move_cell(xml: String, id: &str, x: i32, y: i32) -> String {
    let old = geometry_of(&xml, id).to_string();
    let new = old
        .replace(&format!("x=\"{}\"", attr(&old, "x")), &format!("x=\"{x}\""))
        .replace(&format!("y=\"{}\"", attr(&old, "y")), &format!("y=\"{y}\""));
    xml.replacen(&old, &new, 1)
}

#[test]
fn an_unchanged_rerun_writes_the_same_bytes() {
    let r = repo();
    r.draw();
    let first = r.xml();
    r.draw();
    assert_eq!(first, r.xml());
}

#[test]
fn a_moved_box_stays_where_the_user_put_it() {
    let r = repo();
    r.draw();
    let auto = attr(geometry_of(&r.xml(), "svc-api"), "x").to_string();
    r.edit(|x| move_cell(x, "svc-api", 1000, 600));
    r.draw();
    let xml = r.xml();
    let g = geometry_of(&xml, "svc-api");
    assert_eq!((attr(g, "x"), attr(g, "y")), ("1000", "600"));
    check(&xml).unwrap();
    // codeviz's own place is still recorded, so the next run keeps it too.
    let p = read_previous(&xml).unwrap();
    assert_eq!(p.cells["svc-api"].auto_pos.unwrap().0.to_string(), auto);
    r.draw();
    assert_eq!(xml, r.xml());
}

#[test]
fn what_the_user_added_survives() {
    let r = repo();
    r.draw();
    r.edit(|x| {
        x.replacen(
            "    </root>",
            "        <mxCell id=\"note-1\" value=\"ask Ana about &amp;quot;mq&amp;quot;\" style=\"text;\" parent=\"1\" vertex=\"1\">\n          <mxGeometry x=\"40\" y=\"900\" width=\"200\" height=\"40\" as=\"geometry\" />\n        </mxCell>\n        <mxCell id=\"link-1\" style=\"endArrow=open;\" parent=\"1\" source=\"note-1\" target=\"svc-api\" edge=\"1\">\n          <mxGeometry relative=\"1\" as=\"geometry\" />\n        </mxCell>\n    </root>",
            1,
        )
        .replacen(
            "</mxfile>",
            "  <diagram id=\"mine\" name=\"My notes\"><mxGraphModel><root><mxCell id=\"m0\"/><mxCell id=\"m1\" parent=\"m0\"/></root></mxGraphModel></diagram>\n</mxfile>",
            1,
        )
    });
    r.draw();
    let xml = r.xml();
    assert!(xml.contains("<mxCell id=\"note-1\" value=\"ask Ana about &amp;quot;mq&amp;quot;\""));
    assert!(xml.contains("source=\"note-1\" target=\"svc-api\""));
    assert!(xml.contains("name=\"My notes\""));
    let pages = check(&xml).unwrap();
    assert_eq!(pages.len(), 3);
    r.draw();
    assert_eq!(xml, r.xml());
}

#[test]
fn removed_boxes_go_to_a_hidden_layer_and_come_back() {
    let r = repo();
    r.draw();
    let original = r.xml();
    let compose = r.root.join("docker-compose.yml");
    let text = std::fs::read_to_string(&compose).unwrap();
    // Drop the Redis service and everything that names it.
    let without: String = text
        .lines()
        .filter(|l| !l.contains("cache") && !l.contains("redis"))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(&compose, without).unwrap();
    std::fs::write(
        r.root.join("api/package.json"),
        std::fs::read_to_string(r.root.join("api/package.json"))
            .unwrap()
            .replace("\"ioredis\"", "\"left-pad\""),
    )
    .unwrap();

    r.draw();
    let xml = r.xml();
    check(&xml).unwrap();
    assert!(xml.contains("<mxCell id=\"codeviz-removed\" value=\"Removed since last run\" parent=\"0\" visible=\"0\"/>"));
    let p = read_previous(&xml).unwrap();
    assert!(!p.cells.contains_key("cache-cache"));
    let removed: Vec<&str> = p.removed.iter().map(|c| c.id.as_str()).collect();
    assert!(removed.contains(&"cache-cache"), "{removed:?}");
    assert!(xml.contains("Removed since last run&lt;/b&gt;"));
    // Inside the hidden layer it keeps its place on the page.
    r.draw();
    assert_eq!(xml, r.xml());

    // Put Redis back: it returns to the diagram and the layer goes.
    std::fs::write(&compose, text).unwrap();
    std::fs::copy(
        fixture("compose-multi/api/package.json"),
        r.root.join("api/package.json"),
    )
    .unwrap();
    r.draw();
    assert_eq!(original, r.xml());
}

#[test]
fn a_file_draw_io_resaved_is_read() {
    let r = repo();
    r.draw();
    // draw.io writes UserObject when placeholders are on, adds attributes,
    // drops a zero coordinate and keeps fractions from a drag.
    r.edit(|x| {
        let x = move_cell(x, "db-db", 0, 700)
            .replace(
                "<object id=\"db-db\"",
                "<UserObject placeholders=\"1\" id=\"db-db\"",
            )
            .replace(
                "<mxfile host=\"codeviz\" version=\"1\">",
                "<mxfile host=\"Electron\" agent=\"5.0\" version=\"24.7.17\">",
            );
        let at = x
            .find("<UserObject placeholders=\"1\" id=\"db-db\"")
            .unwrap();
        let end = at + x[at..].find("</object>").unwrap();
        let x = format!(
            "{}</UserObject>{}",
            &x[..end],
            &x[end + "</object>".len()..]
        );
        x.replacen("x=\"0\" y=\"700\"", "y=\"700.5\"", 1)
    });
    r.draw();
    let xml = r.xml();
    let g = geometry_of(&xml, "db-db");
    assert_eq!((attr(g, "x"), attr(g, "y")), ("0", "701"));
    check(&xml).unwrap();
}

#[test]
fn a_file_that_is_not_a_diagram_is_backed_up() {
    let r = repo();
    std::fs::write(&r.out, "not xml at all").unwrap();
    let v = r.draw();
    let mut bak = r.out.clone().into_os_string();
    bak.push(".bak");
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), "not xml at all");
    let warned = v["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|w| w.as_str().unwrap().contains(".bak"));
    assert!(warned, "{v}");
    check(&r.xml()).unwrap();
}

#[test]
fn a_new_box_beside_a_moved_one_stays_on_later_runs() {
    let r = repo();
    r.draw();
    r.edit(|x| move_cell(x, "svc-api", 1000, 600));
    // A new store the API depends on.
    let compose = r.root.join("docker-compose.yml");
    let text = std::fs::read_to_string(&compose).unwrap();
    let text = text
        .replace("      - mq\n", "      - mq\n      - search\n")
        .replace(
            "  adminer:\n",
            "  search:\n    image: elasticsearch:8.15.0\n\n  adminer:\n",
        );
    std::fs::write(&compose, text).unwrap();
    r.draw();
    let first = r.xml();
    let new_id = read_previous(&first)
        .unwrap()
        .cells
        .into_keys()
        .find(|k| k.contains("search") && !k.starts_with("e-"))
        .unwrap();
    let g = geometry_of(&first, &new_id);
    // Beside the moved API box (1000 + 160 + 48), on its row.
    assert_eq!((attr(g, "x"), attr(g, "y")), ("1208", "600"));
    r.draw();
    assert_eq!(first, r.xml());
}

/// A cell's whole `<object>` element.
fn cell_of<'a>(xml: &'a str, id: &str) -> &'a str {
    let at = xml.find(&format!("<object id=\"{id}\"")).unwrap();
    let end = at + xml[at..].find("</object>").unwrap() + "</object>".len();
    &xml[at..end]
}

/// Replace an edge's `<mxGeometry>` element.
fn set_geometry(xml: String, id: &str, geometry: &str) -> String {
    let cell = cell_of(&xml, id).to_string();
    let g0 = cell.find("<mxGeometry").unwrap();
    let g1 = match cell.find("</mxGeometry>") {
        Some(i) => i + "</mxGeometry>".len(),
        None => g0 + cell[g0..].find("/>").unwrap() + 2,
    };
    let new = format!("{}{geometry}{}", &cell[..g0], &cell[g1..]);
    xml.replacen(&cell, &new, 1)
}

/// The file as codeviz wrote it before it routed edges: no waypoints, no
/// pinned ends, no route record.
fn without_routes(xml: &str) -> String {
    let prev = read_previous(xml).unwrap();
    let mut out = xml.to_string();
    for (id, c) in prev.cells.iter().filter(|(_, c)| c.edge) {
        let _ = c;
        out = set_geometry(out, id, r#"<mxGeometry relative="1" as="geometry"/>"#);
        let cell = cell_of(&out, id).to_string();
        let mut new = cell.clone();
        if let Some(s) = new.find(" codeviz_auto_route=\"") {
            let e = s + 1 + new[s + 1..].find('"').unwrap();
            let e = e + 1 + new[e + 1..].find('"').unwrap();
            new.replace_range(s..=e, "");
        }
        let s = new.find("style=\"").unwrap() + 7;
        let e = s + new[s..].find('"').unwrap();
        let style: String = new[s..e]
            .split(';')
            .filter(|kv| !kv.is_empty() && !kv.starts_with("exit") && !kv.starts_with("entry"))
            .map(|kv| format!("{kv};"))
            .collect();
        new.replace_range(s..e, &style);
        out = out.replacen(&cell, &new, 1);
    }
    out
}

#[test]
fn an_arrow_the_user_bent_keeps_its_bends() {
    let r = repo();
    r.draw();
    let id = "e-svc-api-ext-stripe";
    r.edit(|x| {
        set_geometry(
            x,
            id,
            r#"<mxGeometry relative="1" as="geometry"><Array as="points"><mxPoint x="700" y="900"/><mxPoint x="1400.4" y="900"/></Array></mxGeometry>"#,
        )
    });
    r.draw();
    let xml = r.xml();
    let cell = cell_of(&xml, id);
    assert!(cell.contains(r#"<mxPoint x="700" y="900"/>"#), "{cell}");
    // draw.io picks the ends of a bent arrow.
    assert!(!cell.contains("exitX="), "{cell}");
    // Other arrows are still routed by codeviz.
    assert!(cell_of(&xml, "e-svc-api-db-db").contains("exitX="));
    r.draw();
    assert_eq!(xml, r.xml(), "a bent arrow stays bent");
}

#[test]
fn a_file_from_before_routing_gets_routes() {
    let r = repo();
    r.draw();
    let fresh = r.xml();
    let old = without_routes(&fresh);
    let page = old.split("<diagram id=\"legend\"").next().unwrap();
    assert!(!page.contains("exitX=") && !page.contains("<Array"));
    std::fs::write(&r.out, old).unwrap();
    r.draw();
    assert_eq!(r.xml(), fresh);
}

#[test]
fn moving_a_box_reroutes_its_arrows() {
    let r = repo();
    r.draw();
    let before = r.xml();
    r.edit(|x| move_cell(x, "svc-api", 1000, 600));
    r.draw();
    let after = r.xml();
    check(&after).unwrap();
    let prev = read_previous(&after).unwrap();
    let mut changed = 0;
    for (id, c) in prev.cells.iter().filter(|(_, c)| c.edge) {
        if c.source.as_deref() != Some("svc-api") && c.target.as_deref() != Some("svc-api") {
            continue;
        }
        // Routed by codeviz, not kept as if the user had bent it.
        assert!(!c.bent(), "{id}");
        assert!(cell_of(&after, id).contains("exitX="), "{id}");
        if cell_of(&after, id) != cell_of(&before, id) {
            changed += 1;
        }
    }
    assert!(
        changed >= 3,
        "only {changed} arrows of the moved box changed"
    );
}
