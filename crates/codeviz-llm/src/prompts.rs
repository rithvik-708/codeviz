//! Versioned prompts. The version and a hash of the text are part of the
//! response cache key, so editing a prompt never reuses stale answers.

pub const SYSTEM_VERSION: &str = "system_v1";
pub const SYSTEM: &str = include_str!("../prompts/system_v1.md");
pub const REPAIR_VERSION: &str = "repair_v1";
pub const REPAIR: &str = include_str!("../prompts/repair_v1.md");
/// For workflow diagrams (phase 4); not used by system synthesis.
pub const WORKFLOW_VERSION: &str = "workflow_v1";
pub const WORKFLOW: &str = include_str!("../prompts/workflow_v1.md");

/// Fill the repair prompt with validation errors, one per line.
pub fn repair(errors: &[String]) -> String {
    let list: Vec<String> = errors.iter().map(|e| format!("- {e}")).collect();
    REPAIR.replace("{errors}", &list.join("\n"))
}

/// Hash of every prompt's text, for cache keys.
pub fn fingerprint() -> String {
    let mut h = blake3::Hasher::new();
    for (v, t) in [
        (SYSTEM_VERSION, SYSTEM),
        (REPAIR_VERSION, REPAIR),
        (WORKFLOW_VERSION, WORKFLOW),
    ] {
        h.update(v.as_bytes());
        h.update(&[0x1f]);
        h.update(t.as_bytes());
        h.update(&[0x1e]);
    }
    h.finalize().to_hex()[..16].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_state_the_rules() {
        for needle in [
            "evidence",
            "external_api",
            "40 characters",
            "deployment",
            "questions",
        ] {
            assert!(SYSTEM.contains(needle), "system prompt lacks {needle}");
        }
        let r = repair(&["edge `e1` to unknown node `x`".into()]);
        assert!(r.contains("- edge `e1` to unknown node `x`"));
        assert!(!r.contains("{errors}"));
        assert_eq!(fingerprint().len(), 16);
    }
}
