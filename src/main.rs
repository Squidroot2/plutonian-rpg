use std::{ffi::OsString, path::PathBuf};

fn main() {
    let options = parse_args(std::env::args_os().skip(1)).unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(2);
    });
    plutonian_rpg::run(options);
}

fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<plutonian_rpg::Options, String> {
    let mut options = plutonian_rpg::Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--save-dir" {
            let value = args
                .next()
                .filter(|value| !value.is_empty() && !value.to_string_lossy().starts_with("--"))
                .ok_or("--save-dir requires a non-empty directory path")?;
            options.save_dir = Some(PathBuf::from(value));
        } else if arg == "--config-dir" {
            let value = args
                .next()
                .filter(|value| !value.is_empty() && !value.to_string_lossy().starts_with("--"))
                .ok_or("--config-dir requires a non-empty directory path")?;
            options.config_dir = Some(PathBuf::from(value));
        } else if arg == "--smoke-test" {
            options.arena = true;
        } else if arg == "--smoke-world" {
            options.world = true;
        } else if arg == "--smoke-nemi" {
            options.nemi = true;
        } else if arg == "--smoke-quest-tracking" {
            options.quest_tracking = true;
        } else if arg == "--smoke-bench" {
            options.bench = true;
        } else if arg == "--no-screenshots" {
            options.no_screenshots = true;
        } else if arg == "--no-vsync" {
            return Err("--no-vsync was removed; turn VSync off in Settings instead (vsync = false in config.toml)".into());
        } else if arg == "--windowed" {
            options.windowed = true;
        } else if cfg!(not(feature = "smoke")) && arg.to_string_lossy().starts_with("--smoke-") {
            return Err("smoke scenarios require building with --features smoke".into());
        }
    }
    let smoke_count = [
        options.arena,
        options.world,
        options.nemi,
        options.quest_tracking,
        options.bench,
    ]
    .into_iter()
    .filter(|mode| *mode)
    .count();
    if cfg!(not(feature = "smoke")) && smoke_count > 0 {
        return Err("smoke scenarios require building with --features smoke".into());
    }
    if smoke_count > 1 {
        return Err("choose one smoke mode".into());
    }
    if options.no_screenshots && smoke_count == 0 {
        return Err("--no-screenshots requires a smoke scenario".into());
    }
    if smoke_count == 0 {
        if let Some(path) = options.save_dir.take() {
            options.save_dir = Some(resolve_dir("--save-dir", path)?);
        }
        if let Some(path) = options.config_dir.take() {
            options.config_dir = Some(resolve_dir("--config-dir", path)?);
        }
    }
    Ok(options)
}

fn resolve_dir(flag: &str, path: PathBuf) -> Result<PathBuf, String> {
    std::path::absolute(path).map_err(|error| format!("Could not resolve {flag}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<plutonian_rpg::Options, String> {
        parse_args(args.iter().map(OsString::from))
    }

    #[test]
    fn save_dir_accepts_absolute_and_relative_paths() {
        let absolute = std::env::temp_dir().join("golden");
        assert_eq!(
            parse_args([
                OsString::from("--save-dir"),
                absolute.clone().into_os_string()
            ])
            .expect("absolute path")
            .save_dir,
            Some(absolute)
        );
        assert_eq!(
            parse(&["--save-dir", "golden-saves/test"])
                .expect("relative path")
                .save_dir,
            Some(
                std::env::current_dir()
                    .expect("working directory")
                    .join("golden-saves/test")
            )
        );
        assert!(parse(&[]).expect("no override").save_dir.is_none());
    }

    #[cfg(feature = "smoke")]
    #[test]
    fn smoke_flags_and_save_directory_are_parsed_independently() {
        let options = parse(&["--save-dir", "golden", "--smoke-world"]).expect("smoke options");
        assert!(options.world);
        assert_eq!(options.save_dir, Some(PathBuf::from("golden")));
    }

    #[cfg(feature = "smoke")]
    #[test]
    fn smoke_runs_leave_the_config_directory_unresolved() {
        let options = parse(&["--config-dir", "cfg", "--smoke-world"]).expect("smoke options");
        assert!(options.world);
        assert_eq!(options.config_dir, Some(PathBuf::from("cfg")));
    }

    #[cfg(feature = "smoke")]
    #[test]
    fn smoke_screenshots_are_enabled_unless_explicitly_disabled() {
        assert!(
            !parse(&["--smoke-test"])
                .expect("arena options")
                .no_screenshots
        );
        assert!(
            parse(&["--smoke-test", "--no-screenshots"])
                .expect("arena options without screenshots")
                .no_screenshots
        );
        assert!(parse(&["--no-screenshots"]).is_err());
    }

    #[test]
    fn removed_no_vsync_flag_errors_with_the_settings_remedy() {
        let message = parse(&["--no-vsync"])
            .err()
            .expect("the removed flag must be rejected");
        assert!(message.contains("--no-vsync was removed"), "{message}");
        assert!(message.contains("vsync = false"), "{message}");
    }

    #[test]
    fn save_dir_requires_a_nonempty_value() {
        for args in [
            &["--save-dir"][..],
            &["--save-dir", ""][..],
            &["--save-dir", "--windowed"][..],
        ] {
            assert!(
                parse(args)
                    .err()
                    .expect("invalid argument")
                    .contains("--save-dir requires")
            );
        }
    }

    #[test]
    fn config_dir_accepts_absolute_and_relative_paths() {
        let absolute = std::env::temp_dir().join("cfg");
        assert_eq!(
            parse_args([
                OsString::from("--config-dir"),
                absolute.clone().into_os_string()
            ])
            .expect("absolute path")
            .config_dir,
            Some(absolute)
        );
        assert_eq!(
            parse(&["--config-dir", "config/test"])
                .expect("relative path")
                .config_dir,
            Some(
                std::env::current_dir()
                    .expect("working directory")
                    .join("config/test")
            )
        );
        assert!(parse(&[]).expect("no override").config_dir.is_none());
    }

    #[test]
    fn config_dir_requires_a_nonempty_value() {
        for args in [
            &["--config-dir"][..],
            &["--config-dir", ""][..],
            &["--config-dir", "--windowed"][..],
        ] {
            assert!(
                parse(args)
                    .err()
                    .expect("invalid argument")
                    .contains("--config-dir requires")
            );
        }
    }

    #[cfg(feature = "smoke")]
    #[test]
    fn bench_flag_sets_option() {
        let options = parse(&["--smoke-bench"]).expect("bench option");
        assert!(options.bench);
    }

    #[cfg(feature = "smoke")]
    #[test]
    fn quest_tracking_flag_sets_option_and_rejects_second_smoke_mode() {
        let options = parse(&["--smoke-quest-tracking"]).expect("quest tracking option");
        assert!(options.quest_tracking);
        assert!(parse(&["--smoke-quest-tracking", "--smoke-world"]).is_err());
    }
}
