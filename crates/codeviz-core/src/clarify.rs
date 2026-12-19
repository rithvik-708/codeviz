//! The clarify step: ask only what cannot be inferred, at most
//! [`MAX_QUESTIONS`] per run, each with a default.
//!
//! How a question reaches a person is up to the [`Clarifier`] (terminal
//! prompts in the CLI, elicitation or `needs_input` over MCP). This module
//! decides which questions to ask, checks the answers, and records where each
//! answer came from.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::error::{CoreError, StageError};
use crate::ir::{AnswerSource, AnswerValue, Answered, DiagramKind, Question, QuestionKind};

/// At most this many questions are asked per run.
pub const MAX_QUESTIONS: usize = 5;

/// Cache namespace for paused or defaulted runs, keyed by run id.
pub const RUNS_NAMESPACE: &str = "runs";

/// What a clarifier did with a batch of questions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clarified {
    /// Answers by question id. Missing ids fall back to their defaults.
    Answers(BTreeMap<String, AnswerValue>),
    /// Nobody can answer now; pause the run until `codeviz answer <RUN_ID>`.
    Pause,
}

pub trait Clarifier: Send + Sync {
    fn ask(&self, questions: &[Question]) -> Result<Clarified, StageError>;
}

/// Outcome of asking one batch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asked {
    /// Answers given during this run (valid ones only).
    pub given: BTreeMap<String, AnswerValue>,
    /// Questions that were not asked or not answered; their defaults apply.
    pub defaulted: Vec<Question>,
    /// The clarifier asked to pause.
    pub paused: bool,
}

/// Ask the questions that have no saved answer, up to `budget` of them.
///
/// With `non_interactive` or no clarifier nothing is asked and the defaults
/// apply. Questions past the budget always use their defaults.
pub fn ask(
    questions: &[Question],
    saved: &BTreeMap<String, AnswerValue>,
    clarifier: Option<&dyn Clarifier>,
    non_interactive: bool,
    budget: usize,
) -> Result<Asked, StageError> {
    let pending: Vec<Question> = questions
        .iter()
        .filter(|q| !saved.get(&q.id).is_some_and(|a| is_valid_answer(q, a)))
        .cloned()
        .collect();
    let mut out = Asked::default();
    if pending.is_empty() {
        return Ok(out);
    }
    let take = pending.len().min(budget);
    let (batch, rest) = pending.split_at(take);
    out.defaulted.extend(rest.iter().cloned());
    let clarifier = match clarifier {
        Some(c) if !non_interactive && !batch.is_empty() => c,
        _ => {
            out.defaulted.extend(batch.iter().cloned());
            return Ok(out);
        }
    };
    match clarifier.ask(batch)? {
        Clarified::Pause => {
            out.paused = true;
            out.defaulted.extend(batch.iter().cloned());
        }
        Clarified::Answers(answers) => {
            for q in batch {
                match answers.get(&q.id) {
                    Some(a) if is_valid_answer(q, a) => {
                        out.given.insert(q.id.clone(), a.clone());
                    }
                    _ => out.defaulted.push(q.clone()),
                }
            }
        }
    }
    Ok(out)
}

/// Does `answer` fit the question's kind and options?
pub fn is_valid_answer(q: &Question, answer: &AnswerValue) -> bool {
    let n = q.options.len() as u32;
    match (q.kind, answer) {
        (QuestionKind::SingleChoice, AnswerValue::Index(i)) => *i < n,
        (QuestionKind::MultiChoice, AnswerValue::Indices(is)) => is.iter().all(|i| *i < n),
        (QuestionKind::Text, AnswerValue::Text(_)) => true,
        (QuestionKind::Confirm, AnswerValue::Bool(_)) => true,
        _ => false,
    }
}

/// Accept option text for choice questions (handy in `--answers` files):
/// `primary-db: postgres` becomes the index of the matching option.
pub fn normalize(
    saved: &BTreeMap<String, AnswerValue>,
    questions: &[Question],
) -> BTreeMap<String, AnswerValue> {
    let mut out = saved.clone();
    for q in questions {
        let Some(AnswerValue::Text(t)) = saved.get(&q.id) else {
            continue;
        };
        let t = t.trim();
        let index = q.options.iter().position(|o| {
            o.eq_ignore_ascii_case(t)
                || o.split(" (")
                    .next()
                    .is_some_and(|head| head.eq_ignore_ascii_case(t))
        });
        match (q.kind, index) {
            (QuestionKind::SingleChoice, Some(i)) => {
                out.insert(q.id.clone(), AnswerValue::Index(i as u32));
            }
            (QuestionKind::MultiChoice, Some(i)) => {
                out.insert(q.id.clone(), AnswerValue::Indices(vec![i as u32]));
            }
            (QuestionKind::Confirm, _) => {
                let b = matches!(t.to_ascii_lowercase().as_str(), "yes" | "y" | "true");
                out.insert(q.id.clone(), AnswerValue::Bool(b));
            }
            _ => {}
        }
    }
    out
}

/// The answer used for each question, with its source, for the legend.
pub fn answered(
    questions: &[Question],
    saved: &BTreeMap<String, AnswerValue>,
    given: &BTreeMap<String, AnswerValue>,
) -> Vec<Answered> {
    questions
        .iter()
        .map(|q| {
            let (value, source) = match (given.get(&q.id), saved.get(&q.id)) {
                (Some(v), _) => (v, AnswerSource::User),
                (None, Some(v)) if is_valid_answer(q, v) => (v, AnswerSource::Saved),
                _ => (&q.default, AnswerSource::Default),
            };
            Answered {
                id: q.id.clone(),
                text: q.text.clone(),
                answer: q.describe_answer(value),
                source,
            }
        })
        .collect()
}

/// Add answers to `codeviz.toml` in `root`, keeping everything else in it.
///
/// The file is re-read first so edits made during the run are kept. It is
/// rewritten as plain TOML, so comments in it are lost.
pub fn save_answers(
    root: &Path,
    answers: &BTreeMap<String, AnswerValue>,
) -> Result<Option<PathBuf>, CoreError> {
    if answers.is_empty() {
        return Ok(None);
    }
    let mut config = Config::load(root)?;
    for (id, a) in answers {
        config.answers.insert(id.clone(), a.clone());
    }
    config.save(root).map(Some)
}

/// Separator between question and answer in a saved model-question answer.
const MODEL_ANSWER_SEP: &str = " → ";

/// How an answer to a model-raised question is saved: the question is not
/// saved anywhere else, so the text keeps both, readable by the next model.
pub fn model_answer_value(question: &str, answer: &str) -> AnswerValue {
    AnswerValue::Text(format!("{question}{MODEL_ANSWER_SEP}{answer}"))
}

/// Saved answers to model-raised questions from earlier runs (text answers
/// whose id is not one of this run's profile questions).
pub fn earlier_model_answers(
    saved: &BTreeMap<String, AnswerValue>,
    profile_questions: &[Question],
) -> Vec<Answered> {
    saved
        .iter()
        .filter(|(id, _)| !profile_questions.iter().any(|q| &q.id == *id))
        .filter_map(|(id, v)| match v {
            AnswerValue::Text(t) => {
                let (text, answer) = t.split_once(MODEL_ANSWER_SEP)?;
                Some(Answered {
                    id: id.clone(),
                    text: text.to_string(),
                    answer: answer.to_string(),
                    source: AnswerSource::Saved,
                })
            }
            _ => None,
        })
        .collect()
}

/// What `codeviz answer <RUN_ID>` needs to resume a run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    pub run_id: String,
    pub root: PathBuf,
    pub kind: DiagramKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    pub depth: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<PathBuf>,
    pub no_llm: bool,
    /// Provider spec used for the run, e.g. "anthropic:claude-opus-5-5".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Workflow: the `--flow` of the run (None when the flow was asked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
    /// Workflow: the candidate flow names, in the order of the flow
    /// question's options.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flows: Vec<String>,
    /// Questions still open (paused) or answered with their defaults.
    pub questions: Vec<Question>,
    /// Ids of the questions above that the model raised.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from_model: Vec<String>,
    /// The run paused instead of using the defaults.
    pub paused: bool,
}

/// The question asked when several flows were found and `--flow` was not given.
pub const FLOW_QUESTION: &str = "flow";

/// What answers to a recorded run's questions lead to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resume {
    /// Answers to save to `codeviz.toml` before drawing again.
    pub save: BTreeMap<String, AnswerValue>,
    /// Workflow: the flow to draw (the run's `--flow`, or the one picked).
    pub flow: Option<String>,
    /// Ids of answers that do not fit their question.
    pub ignored: Vec<String>,
}

impl RunRecord {
    /// Apply answers (indices, option text, or for the flow question a flow
    /// name) to this record's questions. Answers to unknown ids are dropped;
    /// the flow choice is never saved.
    pub fn resume(&self, given: &BTreeMap<String, AnswerValue>) -> Resume {
        let mut out = Resume {
            flow: self.flow.clone(),
            ..Resume::default()
        };
        let normalized = normalize(given, &self.questions);
        for q in &self.questions {
            let Some(a) = normalized.get(&q.id) else {
                continue;
            };
            if q.id == FLOW_QUESTION {
                // A bare flow name (`cart`) is not an option's text.
                let picked = self.flow_choice(a).or_else(|| match given.get(&q.id) {
                    Some(AnswerValue::Text(t)) => {
                        self.flow_choice(&AnswerValue::Text(t.trim().to_string()))
                    }
                    _ => None,
                });
                match picked {
                    Some(f) => out.flow = Some(f),
                    None => out.ignored.push(q.id.clone()),
                }
            } else if is_valid_answer(q, a) {
                let model = self.from_model.contains(&q.id);
                out.save.insert(q.id.clone(), self.saved_value(q, a, model));
            } else {
                out.ignored.push(q.id.clone());
            }
        }
        out
    }

    /// The flow an answer to the flow question picks.
    pub fn flow_choice(&self, answer: &AnswerValue) -> Option<String> {
        match answer {
            AnswerValue::Index(i) => self.flows.get(*i as usize).cloned(),
            AnswerValue::Text(t) => self.flows.iter().find(|f| *f == t).cloned(),
            _ => None,
        }
    }

    /// The value to save for an answer to one of this record's questions.
    /// Model-raised questions keep their text (see [`model_answer_value`]).
    pub fn saved_value(&self, q: &Question, answer: &AnswerValue, model: bool) -> AnswerValue {
        if model {
            model_answer_value(&q.text, &q.describe_answer(answer))
        } else {
            answer.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn q(id: &str) -> Question {
        Question {
            id: id.into(),
            text: format!("{id}?"),
            kind: QuestionKind::SingleChoice,
            options: vec!["a".into(), "b".into()],
            default: AnswerValue::Index(0),
            evidence: vec![],
        }
    }

    struct Fixed(Clarified, Mutex<Vec<String>>);

    impl Clarifier for Fixed {
        fn ask(&self, qs: &[Question]) -> Result<Clarified, StageError> {
            self.1
                .lock()
                .unwrap()
                .extend(qs.iter().map(|q| q.id.clone()));
            Ok(self.0.clone())
        }
    }

    #[test]
    fn saved_answers_are_not_asked_again() {
        let saved = BTreeMap::from([("a".to_string(), AnswerValue::Index(1))]);
        let c = Fixed(Clarified::Answers(BTreeMap::new()), Mutex::new(vec![]));
        let out = ask(&[q("a"), q("b")], &saved, Some(&c), false, 5).unwrap();
        assert_eq!(*c.1.lock().unwrap(), ["b"]);
        assert_eq!(out.defaulted.len(), 1, "unanswered b uses its default");
    }

    #[test]
    fn budget_caps_the_batch() {
        let qs: Vec<Question> = (0..7).map(|i| q(&format!("q{i}"))).collect();
        let c = Fixed(Clarified::Answers(BTreeMap::new()), Mutex::new(vec![]));
        let out = ask(&qs, &BTreeMap::new(), Some(&c), false, 5).unwrap();
        assert_eq!(c.1.lock().unwrap().len(), 5);
        assert_eq!(out.defaulted.len(), 7);
    }

    #[test]
    fn non_interactive_asks_nothing() {
        let c = Fixed(Clarified::Pause, Mutex::new(vec![]));
        let out = ask(&[q("a")], &BTreeMap::new(), Some(&c), true, 5).unwrap();
        assert!(c.1.lock().unwrap().is_empty());
        assert!(!out.paused);
        assert_eq!(out.defaulted.len(), 1);
    }

    #[test]
    fn invalid_answers_fall_back_to_defaults() {
        let given = BTreeMap::from([
            ("a".to_string(), AnswerValue::Index(9)),
            ("b".to_string(), AnswerValue::Index(1)),
        ]);
        let c = Fixed(Clarified::Answers(given), Mutex::new(vec![]));
        let out = ask(&[q("a"), q("b")], &BTreeMap::new(), Some(&c), false, 5).unwrap();
        assert_eq!(out.given.len(), 1);
        assert_eq!(out.defaulted[0].id, "a");
        let list = answered(&[q("a"), q("b")], &BTreeMap::new(), &out.given);
        assert_eq!(list[0].source, AnswerSource::Default);
        assert_eq!(list[1].source, AnswerSource::User);
        assert_eq!(list[1].answer, "b");
    }

    #[test]
    fn option_text_answers_become_indices() {
        let mut question = q("db");
        question.options = vec!["postgres (compose: db)".into(), "mysql".into()];
        let saved = BTreeMap::from([("db".to_string(), AnswerValue::Text("Postgres".into()))]);
        let out = normalize(&saved, &[question]);
        assert_eq!(out["db"], AnswerValue::Index(0));
    }

    #[test]
    fn pause_is_reported() {
        let c = Fixed(Clarified::Pause, Mutex::new(vec![]));
        let out = ask(&[q("a")], &BTreeMap::new(), Some(&c), false, 5).unwrap();
        assert!(out.paused);
    }

    #[test]
    fn save_merges_into_existing_config() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("codeviz.toml"), "output_dir = \"out\"\n").unwrap();
        let answers = BTreeMap::from([("a".to_string(), AnswerValue::Bool(true))]);
        save_answers(dir.path(), &answers).unwrap();
        let cfg = Config::load(dir.path()).unwrap();
        assert_eq!(cfg.output_dir(), "out");
        assert_eq!(cfg.answers["a"], AnswerValue::Bool(true));
    }
}
