//! Command-line parsing and help for `plutonian-shots`.
//! Parsing has no side effects.

use super::{
    arbitrary,
    catalog::{ARBITRARY, DOCUMENTATION, Descriptor, NAMED},
};
use std::{ffi::OsString, fmt::Write, path::PathBuf};

/// A parsed capture request.
#[derive(Debug, PartialEq)]
pub(super) struct ShotOptions {
    pub(super) out_dir: PathBuf,
    pub(super) suite: &'static Descriptor,
    pub(super) views: Vec<arbitrary::ArbitraryView>,
    pub(super) save: Option<PathBuf>,
}

/// The full help text.
pub(super) fn usage() -> String {
    let flags: Vec<_> = NAMED.iter().filter_map(|suite| suite.flag).collect();
    let mut usage = format!(
        "Usage: plutonian-shots [{} | [--save <fixture.json>] --view <spec>...] --out <dir>\n    \
         (no suite flag)  {}",
        flags.join(" | "),
        DOCUMENTATION.description
    );
    for suite in NAMED.iter().chain([&ARBITRARY]) {
        if let Some(flag) = suite.flag {
            // Writing to a `String` cannot fail.
            let _ = write!(usage, "\n    {flag}  {}", suite.description);
        }
    }
    usage.push_str(
        "\n    --save <fixture.json>  Start --view runs from a save in the `plutonian-save inspect --json` format instead of a new game. The fixture is not modified.",
    );
    usage
}

/// Parses the process arguments, returning `None` when help was requested.
pub(super) fn parse_args(
    args: impl IntoIterator<Item = OsString>,
) -> Result<Option<ShotOptions>, String> {
    let mut out_dir: Option<PathBuf> = None;
    let mut selected: Option<&'static Descriptor> = None;
    let mut views: Vec<arbitrary::ArbitraryView> = Vec::new();
    let mut save: Option<PathBuf> = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            return Ok(None);
        } else if let Some(suite) = NAMED
            .iter()
            .find(|suite| suite.flag.is_some_and(|flag| arg == *flag))
        {
            select(&mut selected, suite)?;
        } else if ARBITRARY.flag.is_some_and(|flag| arg == *flag) {
            select(&mut selected, &ARBITRARY)?;
            let spec = value_of(&mut args).ok_or("--view requires a view specification")?;
            let spec = spec.to_str().ok_or_else(|| {
                format!(
                    "--view {} is not valid UTF-8\n{}",
                    spec.to_string_lossy(),
                    usage()
                )
            })?;
            push_view(&mut views, spec)?;
        } else if arg == "--save" {
            if save.is_some() {
                return Err(format!("--save may be given only once\n{}", usage()));
            }
            let value = value_of(&mut args)
                .ok_or_else(|| format!("--save requires a fixture path\n{}", usage()))?;
            save = Some(PathBuf::from(value));
        } else if arg == "--out" {
            let value = value_of(&mut args).ok_or("--out requires a non-empty directory path")?;
            out_dir = Some(PathBuf::from(value));
        } else {
            return Err(format!(
                "Unknown argument: {}\n{}",
                arg.to_string_lossy(),
                usage()
            ));
        }
    }
    let suite = selected.unwrap_or(&DOCUMENTATION);
    if save.is_some() && suite != &ARBITRARY {
        return Err(format!("--save requires --view\n{}", usage()));
    }
    let out_dir = out_dir.ok_or_else(|| format!("--out is required\n{}", usage()))?;
    Ok(Some(ShotOptions {
        out_dir,
        suite,
        views,
        save,
    }))
}

/// Records a suite flag; repeating one is fine, mixing two is not.
fn select(
    selected: &mut Option<&'static Descriptor>,
    requested: &'static Descriptor,
) -> Result<(), String> {
    if selected.is_some_and(|suite| suite != requested) {
        return Err(format!("Select one screenshot suite\n{}", usage()));
    }
    *selected = Some(requested);
    Ok(())
}

/// The next argument, unless it is missing, empty, or another flag.
fn value_of(args: &mut impl Iterator<Item = OsString>) -> Option<OsString> {
    args.next()
        .filter(|value| !value.is_empty() && !value.to_string_lossy().starts_with("--"))
}

fn push_view(views: &mut Vec<arbitrary::ArbitraryView>, spec: &str) -> Result<(), String> {
    let view = arbitrary::parse_view(spec)?;
    // On Windows the two captures would land on the same file
    // even when their names differ only by case.
    let duplicate = views.iter().any(|existing| {
        existing.file == view.file
            || (cfg!(windows) && existing.file.eq_ignore_ascii_case(&view.file))
    });
    if duplicate {
        return Err(format!(
            "Invalid --view '{spec}': duplicate output file '{}'",
            view.file
        ));
    }
    views.push(view);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shots::shots::ShotSuite;

    const VIEW_A: &str = "file=a.png;spot=0,0;bearing=0";
    const VIEW_B: &str = "file=b.png;spot=0,0;bearing=0";

    fn parse(args: &[&str]) -> Result<Option<ShotOptions>, String> {
        parse_args(args.iter().map(OsString::from))
    }

    fn capture(args: &[&str]) -> ShotOptions {
        parse(&[args, &["--out", "shots"]].concat())
            .expect("arguments should parse")
            .expect("a capture was requested")
    }

    #[test]
    fn no_suite_flag_selects_documentation() {
        assert_eq!(capture(&[]).suite.key, ShotSuite::Documentation);
    }

    #[test]
    fn each_named_flag_selects_its_own_suite() {
        for (index, suite) in NAMED.iter().enumerate() {
            let flag = suite.flag.expect("named suites have a flag");
            assert_eq!(capture(&[flag, flag]).suite, suite, "{flag}");
            assert!(
                NAMED[index + 1..]
                    .iter()
                    .all(|other| other.flag != suite.flag && other.key != suite.key),
                "{flag} is not unique"
            );
        }
        assert_eq!(capture(&["--crafting"]).suite.key, ShotSuite::Crafting);
    }

    #[test]
    fn invalid_selections_are_rejected() {
        for args in [
            &["--nonsense"][..],
            &["--map", "--cast"],
            &["--cast", "--map"],
            &["--map", "--view", VIEW_A],
            &["--view", VIEW_A, "--map"],
            &["--save", "a.json"],
            &["--save", "a.json", "--map"],
            &["--save", "a.json", "--save", "a.json", "--view", VIEW_A],
            &["--view", VIEW_A, "--view", VIEW_A],
        ] {
            let args = [args, &["--out", "shots"]].concat();
            assert!(parse(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn views_keep_their_order_and_save_may_precede_them() {
        let options = capture(&["--save", "a.json", "--view", VIEW_B, "--view", VIEW_A]);
        assert_eq!(options.suite, &ARBITRARY);
        assert_eq!(options.save, Some(PathBuf::from("a.json")));
        let files: Vec<_> = options.views.iter().map(|view| &view.file).collect();
        assert_eq!(files, ["b.png", "a.png"]);
    }
}
