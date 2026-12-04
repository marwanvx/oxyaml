use std::collections::BTreeSet;
use std::env;
use std::error::Error;
use std::fs;
use std::io::{self, Read};
use std::panic;
use std::path::Path;
use std::time::Instant;

use oxyaml_ide::formatting::{FormatOptions, ProseWrap, TrailingComma, format};
use oxyaml_syntax::{ParseOptions, parse_with};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let mut paths = String::new();
    io::stdin().read_to_string(&mut paths)?;
    if let [mode, corpus] = args.as_slice()
        && mode == "--syntax-errors"
    {
        return syntax_errors(Path::new(corpus), &paths);
    }

    let [
        corpus,
        output,
        tab_width,
        print_width,
        single_quote,
        bracket_spacing,
        prose_wrap,
        trailing_comma,
    ]: [String; 8] = args.try_into().map_err(|_| {
        "expected corpus, output, tab width, print width, single quote, bracket spacing, prose wrap, trailing comma"
    })?;
    let options = FormatOptions {
        tab_width: tab_width.parse()?,
        print_width: print_width.parse()?,
        single_quote: single_quote.parse()?,
        preserve_quotes: false,
        bracket_spacing: bracket_spacing.parse()?,
        prose_wrap: match prose_wrap.as_str() {
            "always" => ProseWrap::Always,
            "never" => ProseWrap::Never,
            "preserve" => ProseWrap::Preserve,
            _ => return Err("expected always, never or preserve".into()),
        },
        trailing_comma: match trailing_comma.as_str() {
            "all" => TrailingComma::All,
            "none" => TrailingComma::None,
            _ => return Err("expected all or none".into()),
        },
    };

    for path in paths.split_terminator('\0') {
        let text = fs::read_to_string(Path::new(&corpus).join(path))?;
        let start = Instant::now();
        let formatted = panic::catch_unwind(|| format(&text, &options));
        let nanos = start.elapsed().as_nanos();
        let status = match formatted {
            Ok(Ok(formatted)) if formatted == text => "unchanged",
            Ok(Ok(formatted)) => {
                let destination = Path::new(&output).join(path);
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(destination, formatted)?;
                "changed"
            }
            Ok(Err(_)) => "syntax-error",
            Err(_) => "panic",
        };
        println!("{status}\t{nanos}");
    }
    Ok(())
}

fn syntax_errors(corpus: &Path, paths: &str) -> Result<(), Box<dyn Error>> {
    let options = ParseOptions::default();
    for path in paths.split_terminator('\0') {
        let source = fs::read_to_string(corpus.join(path))?;
        let parsed = parse_with(&source, &options, Some(&source));
        let codes: BTreeSet<_> = parsed
            .documents
            .iter()
            .flat_map(|doc| &doc.errors)
            .map(|error| error.code.as_str())
            .collect();
        println!("{}", codes.into_iter().collect::<Vec<_>>().join(","));
    }
    Ok(())
}
