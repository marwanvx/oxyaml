use oxyaml_ide::formatting::ast::parse;
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("usage: yaml_ast <file>")?;
    let text = std::fs::read(path)?;
    match parse(&String::from_utf8_lossy(&text)) {
        Ok(ast) => println!("{}", ast.to_json()),
        Err(error) => println!("{}", json!({ "error": error.to_string() })),
    }
    Ok(())
}
