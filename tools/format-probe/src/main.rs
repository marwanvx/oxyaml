#![forbid(unsafe_code)]

use std::env;
use std::error::Error;
use std::fs;
use std::io::{self, Read};
use std::panic;
use std::path::Path;
use std::time::Instant;

use pretty_yaml::config::{FormatOptions, ProseWrap, Quotes};
use pretty_yaml::format_text;

fn main() -> Result<(), Box<dyn Error>> {
    let [corpus, output, indent_width, print_width, single_quote, bracket_spacing, prose_wrap, trailing_comma]: [String; 8] =
        env::args().skip(1).collect::<Vec<_>>().try_into().map_err(|_| {
            "expected corpus, output, indent width, print width, single quote, bracket spacing, prose wrap, trailing comma"
        })?;
    let mut options = FormatOptions::default();
    options.layout.indent_width = indent_width.parse()?;
    options.layout.print_width = print_width.parse()?;
    options.language.quotes = if single_quote.parse()? {
        Quotes::PreferSingle
    } else {
        Quotes::PreferDouble
    };
    // Prettier's bracketSpacing controls flow maps. Its flow sequences never pad brackets.
    options.language.brace_spacing = bracket_spacing.parse()?;
    options.language.prose_wrap = match prose_wrap.as_str() {
        "always" => ProseWrap::Always,
        "preserve" => ProseWrap::Preserve,
        _ => return Err("expected always or preserve".into()),
    };
    options.language.trailing_comma = match trailing_comma.as_str() {
        "all" => true,
        "none" => false,
        _ => return Err("expected all or none".into()),
    };
    options.language.ignore_comment_directive = "prettier-ignore".into();

    let mut paths = String::new();
    io::stdin().read_to_string(&mut paths)?;
    for path in paths.split_terminator('\0') {
        let text = fs::read_to_string(Path::new(&corpus).join(path))?;
        let start = Instant::now();
        let formatted = panic::catch_unwind(|| format_text(&text, &options));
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
