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
    Go,
    Java,
    Kotlin,
}

/// Grammars that share one set of query files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Family {
    Python,
    Js,
    Rust,
    Go,
    Java,
    Kotlin,
}

impl Grammar {
    pub const ALL: [Grammar; 8] = [
        Grammar::Python,
        Grammar::TypeScript,
        Grammar::Tsx,
        Grammar::JavaScript,
        Grammar::Rust,
        Grammar::Go,
        Grammar::Java,
        Grammar::Kotlin,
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
            "go" if !name.ends_with("_test.go") => Grammar::Go,
            "java" => Grammar::Java,
            "kt" => Grammar::Kotlin,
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
            Grammar::Go => tree_sitter_go::LANGUAGE.into(),
            Grammar::Java => tree_sitter_java::LANGUAGE.into(),
            Grammar::Kotlin => tree_sitter_kotlin_sg::LANGUAGE.into(),
        }
    }

    pub fn family(self) -> Family {
        match self {
            Grammar::Python => Family::Python,
            Grammar::TypeScript | Grammar::Tsx | Grammar::JavaScript => Family::Js,
            Grammar::Rust => Family::Rust,
            Grammar::Go => Family::Go,
            Grammar::Java => Family::Java,
            Grammar::Kotlin => Family::Kotlin,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Grammar::Python => "python",
            Grammar::TypeScript => "typescript",
            Grammar::Tsx => "tsx",
            Grammar::JavaScript => "javascript",
            Grammar::Rust => "rust",
            Grammar::Go => "go",
            Grammar::Java => "java",
            Grammar::Kotlin => "kotlin",
        }
    }
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Python => "python",
            Family::Js => "js",
            Family::Rust => "rust",
            Family::Go => "go",
            Family::Java => "java",
            Family::Kotlin => "kotlin",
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
        assert_eq!(Grammar::for_path("cmd/api/main.go"), Some(Grammar::Go));
        assert_eq!(Grammar::for_path("cmd/api/main_test.go"), None);
        assert_eq!(Grammar::for_path("src/A.java"), Some(Grammar::Java));
        assert_eq!(Grammar::for_path("src/A.kt"), Some(Grammar::Kotlin));
    }
}
