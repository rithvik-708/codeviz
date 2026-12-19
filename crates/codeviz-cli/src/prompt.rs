//! Clarifying questions in the terminal, and `--answers` files.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use codeviz_core::clarify::{Clarified, Clarifier};
use codeviz_core::error::StageError;
use codeviz_core::ir::{AnswerValue, Question, QuestionKind};
use dialoguer::console::Term;
use dialoguer::{Confirm, Input, MultiSelect, Select};

/// Asks with `dialoguer` prompts on stderr, showing evidence under each question.
pub struct TerminalClarifier;

fn err(e: dialoguer::Error) -> StageError {
    StageError::new("clarify", format!("prompt failed: {e}"))
}

impl Clarifier for TerminalClarifier {
    fn ask(&self, questions: &[Question]) -> Result<Clarified, StageError> {
        let term = Term::stderr();
        eprintln!(
            "\ncodeviz has {} question{} (answers are saved to codeviz.toml):",
            questions.len(),
            if questions.len() == 1 { "" } else { "s" }
        );
        let mut answers = BTreeMap::new();
        for q in questions {
            eprintln!();
            if !q.evidence.is_empty() {
                eprintln!("  evidence: {}", q.evidence.join(", "));
            }
            let answer = match q.kind {
                QuestionKind::SingleChoice => {
                    let default = match q.default {
                        AnswerValue::Index(i) => i as usize,
                        _ => 0,
                    };
                    let i = Select::new()
                        .with_prompt(&q.text)
                        .items(&q.options)
                        .default(default.min(q.options.len().saturating_sub(1)))
                        .interact_on(&term)
                        .map_err(err)?;
                    AnswerValue::Index(i as u32)
                }
                QuestionKind::MultiChoice => {
                    let mut checked = vec![false; q.options.len()];
                    if let AnswerValue::Indices(is) = &q.default {
                        for i in is {
                            if let Some(c) = checked.get_mut(*i as usize) {
                                *c = true;
                            }
                        }
                    }
                    let picked = MultiSelect::new()
                        .with_prompt(&q.text)
                        .items(&q.options)
                        .defaults(&checked)
                        .interact_on(&term)
                        .map_err(err)?;
                    AnswerValue::Indices(picked.into_iter().map(|i| i as u32).collect())
                }
                QuestionKind::Text => {
                    let default = match &q.default {
                        AnswerValue::Text(t) => t.clone(),
                        _ => String::new(),
                    };
                    let t: String = Input::new()
                        .with_prompt(&q.text)
                        .default(default)
                        .interact_text_on(&term)
                        .map_err(err)?;
                    AnswerValue::Text(t)
                }
                QuestionKind::Confirm => {
                    let default = matches!(q.default, AnswerValue::Bool(true));
                    let b = Confirm::new()
                        .with_prompt(&q.text)
                        .default(default)
                        .interact_on(&term)
                        .map_err(err)?;
                    AnswerValue::Bool(b)
                }
            };
            answers.insert(q.id.clone(), answer);
        }
        eprintln!();
        Ok(Clarified::Answers(answers))
    }
}

/// Read a YAML (or JSON) answers file: question id -> answer. Answers are an
/// option index or option text, a list of indices, `true`/`false`, or text.
pub fn load_answers(path: &Path) -> Result<BTreeMap<String, AnswerValue>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading answers file {}", path.display()))?;
    if text.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    serde_norway::from_str(&text).with_context(|| {
        format!(
            "parsing answers file {} (expected `id: answer` lines)",
            path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_file_kinds() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.yaml");
        std::fs::write(
            &p,
            "primary-db: 1\nwhat-is-acme: internal\nflows: [0, 2]\ninclude-tests: false\n",
        )
        .unwrap();
        let a = load_answers(&p).unwrap();
        assert_eq!(a["primary-db"], AnswerValue::Index(1));
        assert_eq!(a["what-is-acme"], AnswerValue::Text("internal".into()));
        assert_eq!(a["flows"], AnswerValue::Indices(vec![0, 2]));
        assert_eq!(a["include-tests"], AnswerValue::Bool(false));
    }
}
