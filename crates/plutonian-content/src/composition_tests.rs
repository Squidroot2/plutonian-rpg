use super::*;
use crate::test_support::TempDataRoot;

/// A minimal catalog: named definitions that must be unique across files.
#[derive(Debug, Deserialize)]
#[serde(transparent)]
struct Names {
    definitions: Vec<String>,
    #[serde(skip)]
    sources: Vec<SourcePath>,
}

impl ModularCatalog for Names {
    const PATH: &'static str = "names/catalog.name.ron";
    const EXTENSION: &'static str = "name.ron";

    fn set_source(&mut self, source: &SourcePath) {
        self.sources = vec![source.clone(); self.definitions.len()];
    }

    fn append(&mut self, later: Self) {
        self.definitions.extend(later.definitions);
        self.sources.extend(later.sources);
    }

    fn validate_assembled(&self) -> Result<(), String> {
        let mut seen = std::collections::BTreeMap::new();
        for (name, source) in self.definitions.iter().zip(&self.sources) {
            if let Some(first) = seen.insert(name, source) {
                return Err(format!("{source}: {name} is already defined in {first}"));
            }
        }
        Ok(())
    }
}

fn root_with(name: &str, files: &[(&str, &str)]) -> TempDataRoot {
    let root = TempDataRoot::empty(name);
    std::fs::create_dir_all(root.path().join("names")).expect("catalog folder creates");
    for (path, contents) in files {
        std::fs::write(root.path().join(path), contents).expect("fixture file writes");
    }
    root
}

#[test]
fn whole_files_and_modules_assemble_in_authored_order() {
    let whole = root_with("whole", &[(Names::PATH, r#"["b", "a"]"#)]);
    let split = root_with(
        "split",
        &[
            (Names::PATH, r#"Modules(["z.name.ron", "./a.name.ron"])"#),
            ("names/z.name.ron", r#"["b"]"#),
            ("names/a.name.ron", r#"["a"]"#),
            ("names/unlisted.name.ron", "("),
        ],
    );
    // `./a.name.ron` is rejected: only plain relative names are accepted.
    let error = compose_from_root::<Names>(split.path()).expect_err("a leading ./ is rejected");
    assert!(error.contains("./a.name.ron"), "{error}");
    std::fs::write(
        split.path().join(Names::PATH),
        r#"Modules(["z.name.ron", "a.name.ron"])"#,
    )
    .expect("manifest rewrites");

    for (root, source) in [(&whole, Names::PATH), (&split, "names/z.name.ron")] {
        let names = compose_from_root::<Names>(root.path()).expect("names compose");
        assert_eq!(names.definitions, ["b", "a"]);
        assert_eq!(names.sources[0].as_str(), source);
    }
}

#[test]
fn broken_entries_and_modules_fail_and_name_their_files() {
    const A: (&str, &str) = ("names/a.name.ron", r#"["a"]"#);
    let cases: [(&str, &str, &[&str]); 11] = [
        (
            "recursive",
            r#"Modules(["nested.name.ron"])"#,
            &["names/nested.name.ron: 1:"],
        ),
        ("empty", "Modules([])", &[Names::PATH, "no files"]),
        (
            "empty-name",
            r#"Modules([""])"#,
            &[Names::PATH, "Invalid module"],
        ),
        (
            "parent",
            r#"Modules(["../a.name.ron"])"#,
            &[Names::PATH, "../a.name.ron"],
        ),
        (
            "absolute",
            r#"Modules(["/a.name.ron"])"#,
            &[Names::PATH, "/a.name.ron"],
        ),
        (
            "backslash",
            r#"Modules(["x\\a.name.ron"])"#,
            &[Names::PATH, "Invalid module"],
        ),
        (
            "self",
            r#"Modules(["catalog.name.ron"])"#,
            &[Names::PATH, "Invalid module"],
        ),
        (
            "repeated",
            r#"Modules(["a.name.ron", "a.name.ron"])"#,
            &[Names::PATH, "listed twice"],
        ),
        (
            "misspelled",
            r#"Module(["a.name.ron"])"#,
            &["names/catalog.name.ron: 1:", "Modules"],
        ),
        (
            "missing",
            r#"Modules(["gone.name.ron"])"#,
            &["names/gone.name.ron: ", "listed in names/catalog.name.ron"],
        ),
        (
            "duplicate",
            r#"Modules(["a.name.ron", "copy.name.ron"])"#,
            &["names/copy.name.ron: ", "defined in names/a.name.ron"],
        ),
    ];
    for (name, manifest, expected) in cases {
        let root = root_with(
            name,
            &[
                (Names::PATH, manifest),
                A,
                ("names/copy.name.ron", A.1),
                ("names/nested.name.ron", r#"Modules(["a.name.ron"])"#),
            ],
        );
        let error = compose_from_root::<Names>(root.path()).expect_err(name);
        for part in expected {
            assert!(error.contains(part), "{name}: {error}");
        }
    }
}
