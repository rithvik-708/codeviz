//! Turning syntax nodes into plain values: string literals, SQL, ORM ops, paths.

use tree_sitter::Node;

/// Text of a node, or `""` if it is not valid UTF-8.
pub fn text<'s>(node: Node<'_>, src: &'s [u8]) -> &'s str {
    node.utf8_text(src).unwrap_or("")
}

/// The value of a string literal, with interpolations written as `{}`.
/// `None` when the node is not a string literal.
pub fn literal(node: Node<'_>, src: &[u8]) -> Option<String> {
    match node.kind() {
        // Python: string_start, string_content*, interpolation*, string_end.
        "string" if has_child(node, "string_start") => {
            let mut out = String::new();
            let mut cursor = node.walk();
            for c in node.named_children(&mut cursor) {
                match c.kind() {
                    "string_content" | "escape_sequence" => out.push_str(text(c, src)),
                    "interpolation" => out.push_str("{}"),
                    _ => {}
                }
            }
            Some(out)
        }
        // Python implicit concatenation: "a" "b".
        "concatenated_string" => {
            let mut out = String::new();
            let mut cursor = node.walk();
            for c in node.named_children(&mut cursor) {
                out.push_str(&literal(c, src)?);
            }
            Some(out)
        }
        // JS string: quotes around string_fragment / escape_sequence.
        "string" => Some(strip_quotes(text(node, src))),
        "template_string" => {
            let mut out = String::new();
            let mut cursor = node.walk();
            for c in node.named_children(&mut cursor) {
                match c.kind() {
                    "string_fragment" | "escape_sequence" => out.push_str(text(c, src)),
                    "template_substitution" => out.push_str("{}"),
                    _ => {}
                }
            }
            // Older grammars expose no fragment nodes: fall back to the raw text.
            if out.is_empty() && node.named_child_count() == 0 {
                return Some(strip_quotes(text(node, src)));
            }
            Some(out)
        }
        // Kotlin: string_content and interpolations ("$base/x", "${id}").
        "string_literal"
            if has_child(node, "string_content")
                || has_child(node, "interpolated_identifier")
                || has_child(node, "interpolated_expression") =>
        {
            let mut out = String::new();
            let mut cursor = node.walk();
            for c in node.named_children(&mut cursor) {
                match c.kind() {
                    "string_content" | "escape_sequence" | "character_escape_seq" => {
                        out.push_str(text(c, src))
                    }
                    "interpolated_identifier" | "interpolated_expression" => out.push_str("{}"),
                    _ => {}
                }
            }
            Some(out)
        }
        "string_literal" => Some(strip_quotes(text(node, src))),
        // Go: "double quoted".
        "interpreted_string_literal" => Some(strip_quotes(text(node, src))),
        "raw_string_literal" => {
            let t = text(node, src).trim_start_matches('r');
            let hashes = t.len() - t.trim_start_matches('#').len();
            let t = &t[hashes..t.len().saturating_sub(hashes)];
            Some(strip_quotes(t))
        }
        _ => None,
    }
}

fn has_child(node: Node<'_>, kind: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| c.kind() == kind)
}

fn strip_quotes(s: &str) -> String {
    let s = s.trim();
    for q in ["\"\"\"", "'''", "\"", "'", "`"] {
        if s.len() >= 2 * q.len() && s.starts_with(q) && s.ends_with(q) {
            return s[q.len()..s.len() - q.len()].to_string();
        }
    }
    s.to_string()
}

/// A literal, or the first string literal inside the node (for `format!(...)`,
/// `text("SELECT ...")`, `` sql`...` ``). Depth-limited.
pub fn literal_deep(node: Node<'_>, src: &[u8]) -> Option<String> {
    fn go(node: Node<'_>, src: &[u8], depth: u32) -> Option<String> {
        if let Some(l) = literal(node, src) {
            return Some(l);
        }
        if depth == 0 {
            return None;
        }
        let mut cursor = node.walk();
        let children: Vec<Node<'_>> = node.named_children(&mut cursor).collect();
        children.into_iter().find_map(|c| go(c, src, depth - 1))
    }
    go(node, src, 3)
}

/// A literal if the node is one, else its source text on one line, capped.
pub fn value(node: Node<'_>, src: &[u8]) -> String {
    literal(node, src).unwrap_or_else(|| one_line(text(node, src), 60))
}

/// Collapse whitespace and cap at `max` chars.
pub fn one_line(s: &str, max: usize) -> String {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > max {
        let mut t: String = s.chars().take(max - 1).collect();
        t.push('…');
        t
    } else {
        s
    }
}

/// `read`/`write` and the first table from a SQL statement; `None` if the
/// string does not look like SQL.
pub fn parse_sql(sql: &str) -> Option<(&'static str, Option<String>)> {
    // Words with their parenthesis depth: only top-level keywords count, so
    // `extract(epoch from x)` or a subquery never supplies the table.
    let mut words: Vec<(String, u32)> = Vec::new();
    let mut depth = 0u32;
    let mut cur = String::new();
    let flush = |cur: &mut String, depth: u32, words: &mut Vec<(String, u32)>| {
        if !cur.is_empty() {
            words.push((std::mem::take(cur), depth));
        }
    };
    for c in sql.chars() {
        match c {
            '(' => {
                flush(&mut cur, depth, &mut words);
                depth += 1;
            }
            ')' => {
                flush(&mut cur, depth, &mut words);
                depth = depth.saturating_sub(1);
            }
            c if c.is_whitespace() || c == ',' || c == ';' => flush(&mut cur, depth, &mut words),
            c => cur.push(c),
        }
    }
    flush(&mut cur, depth, &mut words);
    let top: Vec<&str> = words
        .iter()
        .filter(|(_, d)| *d == 0)
        .map(|(w, _)| w.as_str())
        .collect();
    let first = top.first()?.to_ascii_uppercase();
    let (op, after) = match first.as_str() {
        "SELECT" | "WITH" => ("read", "FROM"),
        "INSERT" | "REPLACE" | "UPSERT" => ("write", "INTO"),
        "UPDATE" => ("write", "UPDATE"),
        "DELETE" => ("write", "FROM"),
        "MERGE" => ("write", "INTO"),
        _ => return None,
    };
    // The word right after the top-level keyword, if it is itself top-level
    // (`FROM (subquery)` names no table).
    let table = words
        .iter()
        .position(|(w, d)| *d == 0 && w.eq_ignore_ascii_case(after))
        .and_then(|i| words.get(i + 1))
        .filter(|(_, d)| *d == 0)
        .map(|(t, _)| t.trim_matches(|c| c == '"' || c == '`' || c == '[' || c == ']'))
        .filter(|t| {
            !t.is_empty()
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                && !t.eq_ignore_ascii_case("select")
        })
        .map(str::to_string);
    Some((op, table))
}

/// `read`, `write` or `use` for an ORM / client method name.
pub fn classify_op(name: &str) -> &'static str {
    let n = name.to_ascii_lowercase();
    const WRITE: &[&str] = &[
        "create",
        "insert",
        "update",
        "delete",
        "remove",
        "save",
        "upsert",
        "destroy",
        "add",
        "put",
        "set",
        "bulk",
        "merge",
        "replace",
        "increment",
        "decrement",
        "persist",
        "execute",
        "hset",
        "lpush",
        "rpush",
        "sadd",
        "zadd",
        "incr",
        "expire",
        "del",
    ];
    const READ: &[&str] = &[
        "find",
        "get",
        "select",
        "query",
        "filter",
        "all",
        "first",
        "count",
        "aggregate",
        "exists",
        "fetch",
        "values",
        "scan",
        "list",
        "retrieve",
        "search",
        "exclude",
        "load",
        "group",
        "hget",
        "lrange",
        "smembers",
        "zrange",
        "mget",
    ];
    if WRITE.iter().any(|w| n.starts_with(w)) {
        "write"
    } else if READ.iter().any(|r| n.starts_with(r)) {
        "read"
    } else {
        "use"
    }
}

/// Uppercase HTTP method; framework spellings of "any method" become `ANY`.
pub fn normalize_method(m: &str) -> String {
    // Go `http.MethodDelete`, Java `RequestMethod.PUT`, `HttpMethod.POST`.
    let m = m
        .trim()
        .rsplit('.')
        .next()
        .unwrap_or(m)
        .to_ascii_uppercase();
    let m = match m.strip_prefix("METHOD") {
        Some(rest) if !rest.is_empty() => rest.to_string(),
        _ => m,
    };
    // Spring RestTemplate `postForObject`, `getForEntity`; Go `http.PostForm`.
    let m = ["FOROBJECT", "FORENTITY", "FORLOCATION", "FORM"]
        .iter()
        .find_map(|sfx| {
            m.strip_suffix(sfx)
                .filter(|r| !r.is_empty())
                .map(str::to_string)
        })
        .unwrap_or(m);
    // Spring `@GetMapping`.
    let m = match m.strip_suffix("MAPPING") {
        Some(rest) if !rest.is_empty() => rest.to_string(),
        _ => m,
    };
    match m.as_str() {
        "ALL" | "ROUTE" | "ANY" | "API_ROUTE" | "API_VIEW" => "ANY".into(),
        "DEL" => "DELETE".into(),
        _ => m,
    }
}

/// Whether a call target looks like a URL or a path (not a cache key or a name).
pub fn looks_like_url(t: &str) -> bool {
    t.starts_with('/')
        || t.starts_with("http://")
        || t.starts_with("https://")
        || t.starts_with("grpc://")
        || t.starts_with("ws://")
        || t.starts_with("wss://")
        || (t.starts_with("{}") && t.len() > 2 && t[2..].starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql() {
        assert_eq!(
            parse_sql("SELECT id, total FROM orders WHERE id = $1"),
            Some(("read", Some("orders".into())))
        );
        assert_eq!(
            parse_sql("insert into \"order_items\" (a) values ($1)"),
            Some(("write", Some("order_items".into())))
        );
        assert_eq!(
            parse_sql("UPDATE users SET x=1"),
            Some(("write", Some("users".into())))
        );
        assert_eq!(
            parse_sql("DELETE FROM sessions"),
            Some(("write", Some("sessions".into())))
        );
        assert_eq!(parse_sql("hello world"), None);
        assert_eq!(
            parse_sql(
                "select avg(extract(epoch from (a - b))) as d, count(*) from routing_sessions"
            ),
            Some(("read", Some("routing_sessions".into())))
        );
        assert_eq!(
            parse_sql("select x from (select y from inner_t) as sub"),
            Some(("read", None))
        );
        assert_eq!(parse_sql("SELECT 1"), Some(("read", None)));
    }

    #[test]
    fn ops_and_methods() {
        assert_eq!(classify_op("findMany"), "read");
        assert_eq!(classify_op("get_or_create"), "read");
        assert_eq!(classify_op("bulk_create"), "write");
        assert_eq!(classify_op("deleteOne"), "write");
        assert_eq!(classify_op("connect"), "use");
        assert_eq!(normalize_method("get"), "GET");
        assert_eq!(normalize_method("all"), "ANY");
        assert_eq!(normalize_method("PostForm"), "POST");
        assert_eq!(normalize_method("postForObject"), "POST");
        assert_eq!(normalize_method("http.MethodDelete"), "DELETE");
    }

    #[test]
    fn urls() {
        assert!(looks_like_url("/api/orders"));
        assert!(looks_like_url("{}/orders"));
        assert!(looks_like_url("https://api.stripe.com"));
        assert!(!looks_like_url("user:1"));
        assert!(!looks_like_url("{}"));
    }
}
