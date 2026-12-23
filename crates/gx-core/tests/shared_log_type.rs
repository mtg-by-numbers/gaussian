//! The engine is generic over the log it writes to, so the compiler builds it again for
//! every log type the tests give it. With a type per file, this test program took 16 GB to
//! compile; with `dyn FullLog` for all of them it takes 5. This reads the test sources and
//! fails when a file gives the engine a log type of its own.

gx_alloc::install!();

use std::path::{Path, PathBuf};

/// The files that still do. The list only gets shorter: a new file names `dyn FullLog`
/// (tests/main.rs), and a file that no longer does it leaves the list.
const OWN_TYPE: &[&str] = &[
    "attached_to.rs",
    "candidate_scan_pulls.rs",
    "choose_random.rs",
    "commander_filter.rs",
    "common/view_stall.rs",
    "entry_grant_controller.rs",
    "entry_grants.rs",
    "entry_grants_cost.rs",
    "entry_grants_face_down.rs",
    "put_battlefield_counters.rs",
    "put_under_control.rs",
    "token_edge_cases.rs",
    "turn_tallies_core.rs",
    "w10_library2/log.rs",
    "w11_cycling.rs",
];

/// The types `src` implements `FullLog` for.
fn log_types(src: &str) -> Vec<&str> {
    let ends = |c: char| !c.is_alphanumeric() && c != '_';
    src.split("FullLog for ")
        .skip(1)
        .filter_map(|rest| rest.split(ends).next())
        .filter(|name| !name.is_empty())
        .collect()
}

/// Why `src` compiles an engine of its own, if it does: it names its log type after a
/// journal in a list of type arguments, or has a log type and never says `dyn FullLog`.
fn own_engine(src: &str) -> Option<String> {
    let types = log_types(src);
    let flat: String = src.split_whitespace().collect();
    for t in &types {
        for journal in ["Full", "Undo", "NoJournal", "J"] {
            // The engine takes the store type after the log's; a test's own `World<J, L>` ends there.
            if ['<', ',', ':'].iter().any(|open| flat.contains(&format!("{open}{journal},{t},"))) {
                return Some(format!("`{journal}, {t}` in type arguments"));
            }
        }
    }
    let shares = ["dynFullLog", "dyngx_state::journal::FullLog"];
    (!types.is_empty() && !shares.iter().any(|d| flat.contains(d)))
        .then(|| format!("`{}` and no `dyn FullLog`", types[0]))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("tests dir") {
        let p = e.expect("dir entry").path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn a_new_test_file_shares_the_engines_log_type() {
    // Cargo reads the tree; Bazel gets the sources as data (BUILD.bazel).
    let tests = match (std::env::var_os("TEST_SRCDIR"), std::env::var_os("TEST_WORKSPACE")) {
        (Some(dir), Some(ws)) => Path::new(&dir).join(ws).join("crates/gx-core/tests"),
        _ => Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"),
    };
    let mut files = Vec::new();
    rust_files(&tests, &mut files);
    files.sort();
    let (mut own, mut new) = (Vec::new(), Vec::new());
    for p in &files {
        let rel = p.strip_prefix(&tests).expect("under tests");
        let rel = rel.to_string_lossy().replace('\\', "/");
        if rel == "shared_log_type.rs" {
            continue;
        }
        if let Some(why) = own_engine(&std::fs::read_to_string(p).expect("read source")) {
            if !OWN_TYPE.contains(&rel.as_str()) {
                new.push(format!("{rel}: {why}"));
            }
            own.push(rel);
        }
    }
    println!("{} test sources, {} with an engine of their own", files.len(), own.len());
    assert!(files.len() > 400, "the test sources are here: {}", files.len());
    assert!(
        new.is_empty(),
        "name the log `dyn FullLog` where the engine takes its type:\n  {}",
        new.join("\n  ")
    );
    let gone: Vec<_> = OWN_TYPE.iter().filter(|f| !own.iter().any(|o| o == *f)).collect();
    assert!(gone.is_empty(), "these share the type now, take them off the list: {gone:?}");
}

#[test]
fn both_ways_to_compile_an_engine_are_seen() {
    let log = "struct Log;\nimpl FullLog for Log {}\n";
    let cases = [
        ("Ctx::<Full, dyn FullLog, St, StoreRng>::new(g)", false),
        ("Ctx::<Full, Log, St, StoreRng>::new(g); emit::<J, dyn FullLog, St>(g)", true),
        ("act::<\n    Undo,\n    Log,\n    St,\n>(g, dyn FullLog)", true),
        ("act(g, d, &mut Log)", true),
        ("World::<Full, Log>::new(); emit::<J, dyn FullLog, St>(g)", false),
    ];
    for (call, own) in cases {
        assert_eq!(own_engine(&format!("{log}{call}")).is_some(), own, "{call}");
    }
    assert_eq!(own_engine("Ctx::<Full, L, St, C>::new(g)"), None, "no log type of its own");
}
