//! Versioned prompts. The version and a hash of the text are part of the
//! response cache key, so editing a prompt never reuses stale answers.

use codeviz_core::ir::DiagramKind;

pub const SYSTEM_VERSION: &str = "system_v1";
pub const SYSTEM: &str = include_str!("../prompts/system_v1.md");
pub const REPAIR_VERSION: &str = "repair_v1";
pub const REPAIR: &str = include_str!("../prompts/repair_v1.md");
pub const WORKFLOW_VERSION: &str = "workflow_v1";
pub const WORKFLOW: &str = include_str!("../prompts/workflow_v1.md");

/// The system prompt for a diagram kind, with its version.
pub fn for_kind(kind: DiagramKind) -> (&'static str, &'static str) {
    match kind {
        DiagramKind::System => (SYSTEM_VERSION, SYSTEM),
        DiagramKind::Workflow => (WORKFLOW_VERSION, WORKFLOW),
    }
}

/// Fill the repair prompt with validation errors, one per line.
pub fn repair(errors: &[String]) -> String {
    let list: Vec<String> = errors.iter().map(|e| format!("- {e}")).collect();
    REPAIR.replace("{errors}", &list.join("\n"))
}

/// Hash of the text of the prompts a diagram kind uses, for cache keys.
pub fn fingerprint(kind: DiagramKind) -> String {
    let mut h = blake3::Hasher::new();
    let (version, text) = for_kind(kind);
    for (v, t) in [(version, text), (REPAIR_VERSION, REPAIR)] {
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
        for needle in ["evidence", "40 characters", "lane", "decision", "questions"] {
            assert!(WORKFLOW.contains(needle), "workflow prompt lacks {needle}");
        }
        assert_eq!(for_kind(DiagramKind::Workflow).0, WORKFLOW_VERSION);
        let r = repair(&["edge `e1` to unknown node `x`".into()]);
        assert!(r.contains("- edge `e1` to unknown node `x`"));
        assert!(!r.contains("{errors}"));
        assert_eq!(fingerprint(DiagramKind::System).len(), 16);
        assert_ne!(
            fingerprint(DiagramKind::System),
            fingerprint(DiagramKind::Workflow)
        );
    }
}
