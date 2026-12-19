//! `.env.example` and friends. Real `.env` files are never read: they hold secrets.

use codeviz_core::facts::Span;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::Signal;

use super::{Detector, dir_scope, env};

pub struct DotenvDetector;

/// Example env files only.
pub fn is_example_env(name: &str) -> bool {
    matches!(
        name,
        ".env.example"
            | ".env.sample"
            | ".env.template"
            | ".env.dist"
            | ".env.defaults"
            | "example.env"
            | "sample.env"
    )
}

/// `(key, value, line)` triples from dotenv text.
pub fn parse_dotenv(text: &str) -> Vec<(String, String, u32)> {
    let mut out = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let l = raw.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let l = l.strip_prefix("export ").unwrap_or(l);
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        let k = k.trim();
        if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let v = v
            .split(" #")
            .next()
            .unwrap_or(v)
            .trim()
            .trim_matches(['"', '\'']);
        out.push((k.to_string(), v.to_string(), i as u32 + 1));
    }
    out
}

impl Detector for DotenvDetector {
    fn name(&self) -> &'static str {
        "dotenv"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        for f in index.files_where(|f| is_example_env(f.name())) {
            let Ok(text) = index.read_to_string(&f.path) else {
                continue;
            };
            let scope = dir_scope(f.dir());
            for (k, v, line) in parse_dotenv(&text) {
                out.extend(env::interpret(&k, &v, Span::line(&f.path, line), &scope));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::testutil::{brief, repo};

    #[test]
    fn example_env() {
        let (_d, idx) = repo(&[
            (
                ".env.example",
                "# db\nDATABASE_URL=\"postgresql://u:p@localhost:5432/app\"\nexport REDIS_URL=redis://cache:6379\nOPENAI_API_KEY=sk-xxx # set me\nACME_API_KEY=\nDEBUG=true\n",
            ),
            (".env", "OPENAI_API_KEY=real-secret\n"),
        ]);
        let s = DotenvDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "env_host postgresql://localhost [DATABASE_URL] @.env.example:2",
                "env_host redis://cache [REDIS_URL] @.env.example:3",
                "external_service OpenAI [OPENAI_API_KEY] @.env.example:4",
                "external_service Acme [ACME_API_KEY] @.env.example:5",
            ]
        );
    }
}
