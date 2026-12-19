//! Print the facts the extractor finds in one file, every query enabled:
//! `cargo run -p codeviz-extract --example facts -- <file>`

use codeviz_extract::grammar::Grammar;
use codeviz_extract::queries::{Compiled, QuerySet};
use tree_sitter::Parser;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: facts <file>")?;
    let src = std::fs::read_to_string(&path)?;
    let g = Grammar::for_path(&path).ok_or("unsupported file type")?;
    let set = QuerySet::compile()?;
    let enabled: Vec<&Compiled> = set.for_grammar(g).iter().collect();
    let mut parser = Parser::new();
    parser.set_language(&g.language())?;
    for f in codeviz_extract::extract_source(&mut parser, &path, &src, &enabled) {
        println!("{}\t{}", f.span.line_start, serde_json::to_string(&f.kind)?);
    }
    Ok(())
}
