//! Route path helpers shared by extractors and (later) route matching.

/// Normalize a route path so that the same route written in different
/// frameworks compares equal: every parameter becomes `{}`.
///
/// `:id`, `{id}`, `{id:int}`, `<int:pk>`, `<pk>`, `[id]`, `[...slug]` and `${expr}`
/// are all parameters. A leading slash is added, duplicate and trailing slashes
/// are removed, and a query string is dropped.
pub fn normalize_path(raw: &str) -> String {
    let path = raw.split(['?', '#']).next().unwrap_or("");
    let mut segs: Vec<String> = Vec::new();
    for seg in path.split('/') {
        if seg.is_empty() {
            continue;
        }
        segs.push(normalize_segment(seg));
    }
    format!("/{}", segs.join("/"))
}

fn normalize_segment(seg: &str) -> String {
    let is_param = seg.starts_with(':')
        || (seg.starts_with('{') && seg.ends_with('}'))
        || (seg.starts_with('<') && seg.ends_with('>'))
        || (seg.starts_with('[') && seg.ends_with(']'))
        || seg == "*"
        || (seg.starts_with("${") && seg.ends_with('}'));
    if is_param {
        return "{}".to_string();
    }
    // Parameters embedded in a segment, e.g. `v{version}` or `file.${ext}`.
    let mut out = String::new();
    let mut depth = 0usize;
    let mut chars = seg.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '$' if chars.peek() == Some(&'{') => {}
            '{' | '<' | '[' => {
                if depth == 0 {
                    out.push_str("{}");
                }
                depth += 1;
            }
            '}' | '>' | ']' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Join a router prefix and a route path with exactly one slash between them.
pub fn join_paths(prefix: &str, path: &str) -> String {
    let p = prefix.trim_end_matches('/');
    let q = path.trim_start_matches('/');
    match (p.is_empty(), q.is_empty()) {
        (true, true) => "/".into(),
        (true, false) => format!("/{q}"),
        (false, true) => {
            if p.starts_with('/') {
                p.to_string()
            } else {
                format!("/{p}")
            }
        }
        (false, false) => {
            let joined = format!("{p}/{q}");
            if joined.starts_with('/') {
                joined
            } else {
                format!("/{joined}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_param_style_normalizes_the_same() {
        for raw in [
            "/orders/:id",
            "/orders/{id}",
            "/orders/{id:int}",
            "orders/<int:pk>/",
            "/orders/<pk>",
            "/orders/[id]",
            "/orders/${order.id}",
            "/orders/{id}?expand=1",
            "//orders//:id/",
        ] {
            assert_eq!(normalize_path(raw), "/orders/{}", "{raw}");
        }
        assert_eq!(normalize_path("/files/[...slug]"), "/files/{}");
        assert_eq!(normalize_path("/v{n}/x"), "/v{}/x");
        assert_eq!(normalize_path(""), "/");
    }

    #[test]
    fn joining() {
        assert_eq!(join_paths("/api/", "/orders"), "/api/orders");
        assert_eq!(join_paths("api", "orders"), "/api/orders");
        assert_eq!(join_paths("", "orders"), "/orders");
        assert_eq!(join_paths("/api", ""), "/api");
        assert_eq!(join_paths("", ""), "/");
    }
}
