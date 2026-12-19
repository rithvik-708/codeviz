//! Which tree-sitter grammar parses which file.

use tree_sitter::Language;

/// A tree-sitter grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Grammar {
    Python,
    TypeScript,
    Tsx,
    JavaScript,
    Rust,
}

/// Grammars that share one set of query files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Family {
    Python,
    Js,
    Rust,
}

impl Grammar {
    pub const ALL: [Grammar; 5] = [
        Grammar::Python,
        Grammar::TypeScript,
        Grammar::Tsx,
        Grammar::JavaScript,
        Grammar::Rust,
    ];

    /// The grammar for a repo-relative path, by extension.
    pub fn for_path(path: &str) -> Option<Grammar> {
        let name = path.rsplit('/').next().unwrap_or(path);
        if name.ends_with(".d.ts") {
            return None;
        }
        let ext = name.rsplit_once('.')?.1;
        Some(match ext {
            "py" => Grammar::Python,
            "ts" | "mts" | "cts" => Grammar::TypeScript,
            "tsx" => Grammar::Tsx,
            "js" | "mjs" | "cjs" | "jsx" => Grammar::JavaScript,
            "rs" => Grammar::Rust,
            _ => return None,
        })
    }

    pub fn language(self) -> Language {
        match self {
            Grammar::Python => tree_sitter_python::LANGUAGE.into(),
            Grammar::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Grammar::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Grammar::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Grammar::Rust => tree_sitter_rust::LANGUAGE.into(),
        }
    }

    pub fn family(self) -> Family {
        match self {
            Grammar::Python => Family::Python,
            Grammar::TypeScript | Grammar::Tsx | Grammar::JavaScript => Family::Js,
            Grammar::Rust => Family::Rust,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Grammar::Python => "python",
            Grammar::TypeScript => "typescript",
            Grammar::Tsx => "tsx",
            Grammar::JavaScript => "javascript",
            Grammar::Rust => "rust",
        }
    }
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Python => "python",
            Family::Js => "js",
            Family::Rust => "rust",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grammar_by_extension() {
        assert_eq!(Grammar::for_path("app/main.py"), Some(Grammar::Python));
        assert_eq!(Grammar::for_path("src/a.tsx"), Some(Grammar::Tsx));
        assert_eq!(Grammar::for_path("src/a.mjs"), Some(Grammar::JavaScript));
        assert_eq!(Grammar::for_path("types/x.d.ts"), None);
        assert_eq!(Grammar::for_path("README.md"), None);
        assert_eq!(Grammar::for_path("Makefile"), None);
    }
}
