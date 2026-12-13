// --------------------------------------------------------------------------------------------------------------------
// Command line: open the editor, or render a document straight to PNG without a window.

use std::path::PathBuf;

use anyhow::{bail, Context};

pub const USAGE: &str = "usage:
  border_line [doc.json]                                    open the editor
  border_line render <doc.json> <out.png> [--scale N] [--transparent]   render to PNG, no window";

/// What the command line asked for.
#[derive(Debug, PartialEq)]
pub enum Command {
    Edit { doc: Option<PathBuf> },
    Render { doc: PathBuf, out: PathBuf, scale: f32, transparent: bool },
    Help,
}

/// Parses the arguments after the program name.
pub fn parse(args: &[String]) -> anyhow::Result<Command> {
    match args.first().map(String::as_str) {
        None => Ok(Command::Edit { doc: None }),
        Some("-h" | "--help" | "help") => Ok(Command::Help),
        Some("render") => {
            let mut positional = Vec::new();
            let mut scale = 1.0;
            let mut transparent = false;
            let mut rest = args[1..].iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--scale" => {
                        let text = rest.next().context("--scale needs a number")?;
                        scale = text.parse().with_context(|| format!("--scale '{text}' is not a number"))?;
                        if !(scale > 0.0 && scale <= 16.0) {
                            bail!("--scale must be in (0, 16]");
                        }
                    }
                    "--transparent" => transparent = true,
                    flag if flag.starts_with("--") => bail!("unknown option {flag}"),
                    _ => positional.push(PathBuf::from(arg)),
                }
            }
            let [doc, out] = <[PathBuf; 2]>::try_from(positional).map_err(|_| anyhow::anyhow!("render needs <doc.json> <out.png>"))?;
            Ok(Command::Render { doc, out, scale, transparent })
        }
        Some(flag) if flag.starts_with('-') => bail!("unknown option {flag}"),
        Some(path) if args.len() == 1 => Ok(Command::Edit { doc: Some(PathBuf::from(path)) }),
        Some(_) => bail!("too many arguments"),
    }
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn bare_and_path_open_the_editor() {
        assert_eq!(parse(&[]).unwrap(), Command::Edit { doc: None });
        assert_eq!(parse(&args(&["a.json"])).unwrap(), Command::Edit { doc: Some("a.json".into()) });
    }

    #[test]
    fn render_takes_options_anywhere() {
        let cmd = parse(&args(&["render", "--scale", "2", "a.json", "b.png", "--transparent"])).unwrap();
        assert_eq!(cmd, Command::Render { doc: "a.json".into(), out: "b.png".into(), scale: 2.0, transparent: true });
    }

    #[test]
    fn bad_command_lines_are_errors() {
        assert!(parse(&args(&["render", "a.json"])).is_err());
        assert!(parse(&args(&["render", "a.json", "b.png", "--scale", "0"])).is_err());
        assert!(parse(&args(&["--bogus"])).is_err());
        assert!(parse(&args(&["a.json", "b.json"])).is_err());
    }
}
