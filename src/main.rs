use plutonian_rpg::SmokeScenario;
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
    let mut conflicting_smoke = false;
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
        } else if let Some(scenario) = smoke_scenario(&arg) {
            conflicting_smoke |= options
                .smoke
                .replace(scenario)
                .is_some_and(|previous| previous != scenario);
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
    if cfg!(not(feature = "smoke")) && options.smoke.is_some() {
        return Err("smoke scenarios require building with --features smoke".into());
    }
    if conflicting_smoke {
        return Err("choose one smoke mode".into());
    }
    if options.no_screenshots && options.smoke.is_none() {
        return Err("--no-screenshots requires a smoke scenario".into());
    }
    if options.smoke.is_none() {
        if let Some(path) = options.save_dir.take() {
            options.save_dir = Some(resolve_dir("--save-dir", path)?);
        }
        if let Some(path) = options.config_dir.take() {
            options.config_dir = Some(resolve_dir("--config-dir", path)?);
        }
    }
    Ok(options)
}

fn smoke_scenario(arg: &std::ffi::OsStr) -> Option<SmokeScenario> {
    Some(match arg.to_str()? {
        "--smoke-test" => SmokeScenario::Arena,
        "--smoke-world" => SmokeScenario::World,
        "--smoke-nemi" => SmokeScenario::Nemi,
        "--smoke-quest-tracking" => SmokeScenario::QuestTracking,
        "--smoke-drill" => SmokeScenario::Drill,
        "--smoke-statuses" => SmokeScenario::Statuses,
        "--smoke-audio" => SmokeScenario::Audio,
        "--smoke-console" => SmokeScenario::Console,
        "--smoke-bench" => SmokeScenario::Bench,
        "--smoke-residency" => SmokeScenario::Residency,
        "--smoke-population" => SmokeScenario::Population,
        _ => return None,
    })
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
    fn dir_flags_accept_absolute_and_relative_paths() {
        fn field(o: &plutonian_rpg::Options, is_config: bool) -> &Option<PathBuf> {
            if is_config {
                &o.config_dir
            } else {
                &o.save_dir
            }
        }
        for (flag, is_config) in [("--save-dir", false), ("--config-dir", true)] {
            let absolute = std::env::temp_dir().join("golden");
            let options = parse_args([OsString::from(flag), absolute.clone().into_os_string()])
                .expect("absolute path");
            assert_eq!(field(&options, is_config), &Some(absolute));
            let options = parse(&[flag, "golden-saves/test"]).expect("relative path");
            assert_eq!(
                field(&options, is_config),
                &Some(
                    std::env::current_dir()
                        .expect("working directory")
                        .join("golden-saves/test")
                )
            );
            assert!(field(&parse(&[]).expect("no override"), is_config).is_none());
        }
    }

    #[cfg(feature = "smoke")]
    #[test]
    fn smoke_runs_leave_directory_overrides_unresolved() {
        let options = parse(&[
            "--save-dir",
            "golden",
            "--config-dir",
            "cfg",
            "--smoke-world",
        ])
        .expect("smoke options");
        assert_eq!(options.smoke, Some(SmokeScenario::World));
        assert_eq!(options.save_dir, Some(PathBuf::from("golden")));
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
    fn dir_flags_require_a_nonempty_value() {
        for flag in ["--save-dir", "--config-dir"] {
            for args in [&[flag][..], &[flag, ""][..], &[flag, "--windowed"][..]] {
                assert!(
                    parse(args)
                        .err()
                        .expect("invalid argument")
                        .contains(&format!("{flag} requires"))
                );
            }
        }
    }

    const SMOKE_FLAGS: [(&str, SmokeScenario); 11] = [
        ("--smoke-test", SmokeScenario::Arena),
        ("--smoke-world", SmokeScenario::World),
        ("--smoke-nemi", SmokeScenario::Nemi),
        ("--smoke-quest-tracking", SmokeScenario::QuestTracking),
        ("--smoke-drill", SmokeScenario::Drill),
        ("--smoke-statuses", SmokeScenario::Statuses),
        ("--smoke-audio", SmokeScenario::Audio),
        ("--smoke-console", SmokeScenario::Console),
        ("--smoke-bench", SmokeScenario::Bench),
        ("--smoke-residency", SmokeScenario::Residency),
        ("--smoke-population", SmokeScenario::Population),
    ];

    #[test]
    fn ordinary_startup_selects_no_smoke_scenario() {
        for args in [&[][..], &["--windowed"][..], &["--unrelated"][..]] {
            assert_eq!(parse(args).expect("ordinary options").smoke, None);
        }
    }

    #[cfg(feature = "smoke")]
    #[test]
    fn each_smoke_flag_selects_its_scenario_and_may_repeat() {
        for (flag, scenario) in SMOKE_FLAGS {
            for args in [&[flag][..], &[flag, flag][..]] {
                let options = parse(args).expect("one smoke scenario");
                assert_eq!(options.smoke, Some(scenario), "{args:?}");
            }
        }
    }

    #[cfg(feature = "smoke")]
    #[test]
    fn two_distinct_smoke_flags_are_rejected_in_either_order() {
        for (first, _) in SMOKE_FLAGS {
            for (second, _) in SMOKE_FLAGS {
                if first == second {
                    continue;
                }
                for args in [&[first, second][..], &[first, second, first][..]] {
                    assert_eq!(
                        parse(args).err().as_deref(),
                        Some("choose one smoke mode"),
                        "{args:?}"
                    );
                }
            }
        }
    }

    #[cfg(not(feature = "smoke"))]
    #[test]
    fn smoke_flags_require_the_smoke_feature() {
        for (flag, _) in SMOKE_FLAGS {
            let message = parse(&[flag]).err().expect("smoke is not built");
            assert!(message.contains("--features smoke"), "{message}");
        }
    }

    #[test]
    fn only_benchmarks_run_uncapped_and_only_two_fix_the_window() {
        for (flag, scenario) in SMOKE_FLAGS {
            let bench = flag == "--smoke-bench";
            let fixed = matches!(flag, "--smoke-residency" | "--smoke-population");
            assert_eq!(scenario.is_uncapped(), bench || fixed, "{flag}");
            assert_eq!(scenario.has_fixed_window(), fixed, "{flag}");
            assert_eq!(scenario.takes_screenshots(), !bench, "{flag}");
        }
    }
}
