//! Print the syntax tree of a file, for writing query files.
//! Usage: cargo run -p codeviz-extract --example sexp -- <python|ts|tsx|js|rust|go|java|kotlin> <file>

#![allow(clippy::unwrap_used)]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let lang: tree_sitter::Language = match args[1].as_str() {
        "python" => tree_sitter_python::LANGUAGE.into(),
        "ts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "tsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "js" => tree_sitter_javascript::LANGUAGE.into(),
        "rust" => tree_sitter_rust::LANGUAGE.into(),
        "go" => tree_sitter_go::LANGUAGE.into(),
        "java" => tree_sitter_java::LANGUAGE.into(),
        "kotlin" => tree_sitter_kotlin_sg::LANGUAGE.into(),
        other => panic!("unknown language {other}"),
    };
    let text = std::fs::read_to_string(&args[2]).unwrap();
    let mut p = tree_sitter::Parser::new();
    p.set_language(&lang).unwrap();
    let tree = p.parse(&text, None).unwrap();
    print(tree.root_node(), &text, 0, None);
}

fn print(n: tree_sitter::Node, src: &str, depth: usize, field: Option<&str>) {
    if !n.is_named() {
        return;
    }
    let leaf = n.named_child_count() == 0;
    let text = if leaf {
        format!(" {:?}", &src[n.byte_range()])
    } else {
        String::new()
    };
    let f = field.map(|f| format!("{f}: ")).unwrap_or_default();
    println!("{}{f}({}){text}", "  ".repeat(depth), n.kind());
    let mut c = n.walk();
    for (i, child) in n.children(&mut c).enumerate() {
        let fname = n.field_name_for_child(i as u32);
        print(child, src, depth + 1, fname);
    }
}
