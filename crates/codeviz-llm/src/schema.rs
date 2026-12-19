//! Reduce a `schemars` schema to the subset structured-output APIs accept.
//!
//! Anthropic's structured outputs (and OpenAI's) reject numeric and string
//! constraints, `oneOf`, unknown `format`s and objects that allow extra
//! properties. The rules below are applied recursively:
//!
//! - drop `$schema`, `title`, `default`, `minimum`, `maximum`, `exclusive*`,
//!   `multipleOf`, `minLength`, `maxLength`, `pattern`, `minItems`, `maxItems`
//!   and any `format` outside the supported list;
//! - `oneOf` becomes `anyOf` (our `oneOf`s come from enums, whose branches
//!   never overlap);
//! - `"type": [T, "null"]` becomes `anyOf` of the single types;
//! - a `$ref` keeps no sibling keywords;
//! - every object gets `additionalProperties: false`.

use serde_json::{Map, Value};

const DROP: &[&str] = &[
    "$schema",
    "title",
    "default",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "minLength",
    "maxLength",
    "pattern",
    "minItems",
    "maxItems",
    "uniqueItems",
];

const FORMATS: &[&str] = &[
    "date-time",
    "time",
    "date",
    "duration",
    "email",
    "hostname",
    "uri",
    "ipv4",
    "ipv6",
    "uuid",
];

/// The diagram schema, ready to send.
pub fn diagram_schema() -> Value {
    for_structured_output(&codeviz_core::ir::diagram_json_schema())
}

pub fn for_structured_output(schema: &Value) -> Value {
    let mut v = schema.clone();
    clean(&mut v);
    v
}

fn clean(v: &mut Value) {
    match v {
        Value::Object(map) => clean_object(map),
        Value::Array(items) => items.iter_mut().for_each(clean),
        _ => {}
    }
}

fn clean_object(map: &mut Map<String, Value>) {
    if map.contains_key("$ref") {
        map.retain(|k, _| k == "$ref");
        return;
    }
    for k in DROP {
        map.remove(*k);
    }
    if let Some(Value::String(f)) = map.get("format")
        && !FORMATS.contains(&f.as_str())
    {
        map.remove("format");
    }
    if let Some(one_of) = map.remove("oneOf") {
        map.insert("anyOf".into(), one_of);
    }
    if let Some(Value::Array(types)) = map.get("type").cloned() {
        map.remove("type");
        let branches: Vec<Value> = types
            .into_iter()
            .map(|t| {
                let mut b = Map::new();
                b.insert("type".into(), t);
                Value::Object(b)
            })
            .collect();
        map.insert("anyOf".into(), Value::Array(branches));
    }
    let is_object =
        map.get("type").and_then(Value::as_str) == Some("object") || map.contains_key("properties");
    if is_object {
        map.insert("additionalProperties".into(), Value::Bool(false));
    }
    // Recurse into everything, including `properties` maps, whose values are
    // schemas keyed by property name.
    for (k, child) in map.iter_mut() {
        if k == "properties" || k == "$defs" || k == "definitions" {
            if let Value::Object(props) = child {
                for s in props.values_mut() {
                    clean(s);
                }
            }
        } else if k != "enum" && k != "const" && k != "required" {
            clean(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk<'a>(v: &'a Value, out: &mut Vec<&'a Map<String, Value>>) {
        match v {
            Value::Object(m) => {
                out.push(m);
                for (k, c) in m {
                    match (k.as_str(), c) {
                        // Maps of name -> schema: walk the schemas, not the map.
                        ("properties" | "$defs", Value::Object(named)) => {
                            named.values().for_each(|s| walk(s, out))
                        }
                        _ => walk(c, out),
                    }
                }
            }
            Value::Array(a) => a.iter().for_each(|c| walk(c, out)),
            _ => {}
        }
    }

    #[test]
    fn diagram_schema_uses_only_supported_keywords() {
        let s = diagram_schema();
        let mut objs = vec![];
        walk(&s, &mut objs);
        for m in objs {
            for bad in ["oneOf", "minimum", "$schema", "default"] {
                assert!(!m.contains_key(bad), "{bad} left in {m:?}");
            }
            if let Some(f) = m.get("format").and_then(Value::as_str) {
                assert!(FORMATS.contains(&f), "format {f}");
            }
            assert!(
                !m.get("type").is_some_and(Value::is_array),
                "type array in {m:?}"
            );
            if m.get("type").and_then(Value::as_str) == Some("object") {
                assert_eq!(m.get("additionalProperties"), Some(&Value::Bool(false)));
            }
            if m.contains_key("$ref") {
                assert_eq!(m.len(), 1, "{m:?}");
            }
        }
    }

    #[test]
    fn property_names_that_look_like_keywords_survive() {
        let s = serde_json::json!({
            "type": "object",
            "properties": {
                "title": {"type": "string"},
                "default": {"type": ["string", "null"]}
            },
            "required": ["title"]
        });
        let out = for_structured_output(&s);
        assert!(out["properties"]["title"].is_object());
        assert!(out["properties"]["default"]["anyOf"].is_array());
        assert_eq!(out["additionalProperties"], false);
    }

    #[test]
    fn diagram_schema_still_describes_the_diagram() {
        let s = diagram_schema();
        assert_eq!(s["required"], serde_json::json!(["kind", "title", "nodes"]));
        assert!(s["$defs"]["EdgeKind"]["anyOf"].is_array());
        assert!(s["$defs"]["NodeKind"]["enum"].is_array());
    }
}
