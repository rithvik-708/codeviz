//! Deterministic line locators. The serde parsers give values but not line
//! numbers, so detectors parse with serde and then find the line here.

/// Characters that may appear inside a package name or identifier.
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '@')
}

/// True when `token` occurs in `line` with no name characters directly around it.
pub fn contains_token(line: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = line[start..].find(token) {
        let i = start + pos;
        let before = line[..i].chars().next_back();
        let after = line[i + token.len()..].chars().next();
        if !before.is_some_and(is_name_char) && !after.is_some_and(is_name_char) {
            return true;
        }
        start = i + token.len().max(1);
        if start >= line.len() {
            break;
        }
    }
    false
}

/// First 1-based line at or after `from` where `pred` holds.
pub fn find_line(text: &str, from: u32, pred: impl Fn(&str) -> bool) -> Option<u32> {
    text.lines()
        .enumerate()
        .skip(from.saturating_sub(1) as usize)
        .find(|(_, l)| pred(l))
        .map(|(i, _)| i as u32 + 1)
}

/// First line at or after `from` containing `token` as a whole name.
pub fn find_token_line(text: &str, token: &str, from: u32) -> Option<u32> {
    find_line(text, from, |l| contains_token(l, token))
}

/// First line containing the JSON key `"key":`, at or after `from`.
pub fn find_json_key_line(text: &str, key: &str, from: u32) -> Option<u32> {
    let quoted = format!("\"{key}\"");
    find_line(text, from, |l| {
        l.find(&quoted)
            .is_some_and(|i| l[i + quoted.len()..].trim_start().starts_with(':'))
    })
}

/// 1-based line of a byte offset.
pub fn line_of_offset(text: &str, offset: usize) -> u32 {
    let end = offset.min(text.len());
    text.as_bytes()[..end]
        .iter()
        .filter(|b| **b == b'\n')
        .count() as u32
        + 1
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn is_blank_or_comment(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || t.starts_with('#')
}

fn key_matches(trimmed: &str, key: &str) -> bool {
    for q in ["", "\"", "'"] {
        let k = format!("{q}{key}{q}");
        if let Some(rest) = trimmed.strip_prefix(&k)
            && rest.trim_start().starts_with(':')
        {
            return true;
        }
    }
    false
}

/// Line of the mapping key `key` that is a direct child of the key on
/// `parent` (or a top-level key when `parent` is `None`), in block-style YAML.
pub fn yaml_child_line(text: &str, parent: Option<u32>, key: &str) -> Option<u32> {
    let lines: Vec<&str> = text.lines().collect();
    let (start, parent_indent) = match parent {
        None => (0usize, None),
        Some(p) => {
            let idx = (p as usize).checked_sub(1)?;
            (idx + 1, Some(indent(lines.get(idx)?)))
        }
    };
    let mut child_indent: Option<usize> = None;
    for (i, line) in lines.iter().enumerate().skip(start) {
        if is_blank_or_comment(line) {
            continue;
        }
        let ind = indent(line);
        match parent_indent {
            None => {
                if ind == 0 && key_matches(line.trim(), key) {
                    return Some(i as u32 + 1);
                }
            }
            Some(p) => {
                if ind <= p {
                    return None;
                }
                let c = *child_indent.get_or_insert(ind);
                if ind == c && key_matches(line.trim(), key) {
                    return Some(i as u32 + 1);
                }
            }
        }
    }
    None
}

/// First line inside the YAML block that starts at `parent` (the parent line
/// itself included, for flow style) that contains `token`.
pub fn yaml_token_in_block(text: &str, parent: u32, token: &str) -> Option<u32> {
    let lines: Vec<&str> = text.lines().collect();
    let idx = (parent as usize).checked_sub(1)?;
    let parent_line = lines.get(idx)?;
    if contains_token(parent_line.split_once(':').map_or("", |(_, v)| v), token) {
        return Some(parent);
    }
    let p = indent(parent_line);
    for (i, line) in lines.iter().enumerate().skip(idx + 1) {
        if is_blank_or_comment(line) {
            continue;
        }
        if indent(line) <= p && !line.trim_start().starts_with('-') {
            return None;
        }
        if indent(line) < p {
            return None;
        }
        if contains_token(line, token) {
            return Some(i as u32 + 1);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_respect_boundaries() {
        assert!(contains_token(r#"    "express": "^4","#, "express"));
        assert!(!contains_token(r#"    "express-session": "1","#, "express"));
        assert!(contains_token(r#""fastapi>=0.110","#, "fastapi"));
        assert!(!contains_token(r#"name = "fastapi-demo""#, "fastapi"));
        assert!(contains_token("axum = \"0.8\"", "axum"));
        assert!(!contains_token("x", ""));
    }

    #[test]
    fn json_keys() {
        let t = "{\n  \"scripts\": {\"dev\": \"next dev\"},\n  \"dependencies\": {\n    \"next\": \"15\"\n  }\n}\n";
        assert_eq!(find_json_key_line(t, "next", 1), Some(4));
        assert_eq!(find_json_key_line(t, "dependencies", 1), Some(3));
    }

    #[test]
    fn yaml_children() {
        let t = "version: '3'\nservices:\n  api:\n    build: ./api\n    depends_on:\n      - db\n      - cache\n  db:\n    image: postgres:16\n    depends_on: [cache]\n";
        let services = yaml_child_line(t, None, "services").unwrap();
        assert_eq!(services, 2);
        let api = yaml_child_line(t, Some(services), "api").unwrap();
        assert_eq!(api, 3);
        let db = yaml_child_line(t, Some(services), "db").unwrap();
        assert_eq!(db, 8);
        let dep = yaml_child_line(t, Some(api), "depends_on").unwrap();
        assert_eq!(yaml_token_in_block(t, dep, "cache"), Some(7));
        let dep2 = yaml_child_line(t, Some(db), "depends_on").unwrap();
        assert_eq!(yaml_token_in_block(t, dep2, "cache"), Some(10));
        assert_eq!(yaml_child_line(t, Some(api), "image"), None);
    }

    #[test]
    fn offsets() {
        assert_eq!(line_of_offset("a\nb\nc", 0), 1);
        assert_eq!(line_of_offset("a\nb\nc", 2), 2);
        assert_eq!(line_of_offset("a\nb\nc", 99), 3);
    }
}
