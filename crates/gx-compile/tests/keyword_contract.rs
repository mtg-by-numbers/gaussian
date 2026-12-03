//! The keyword expansion contract table (`gx_compile::keyword::CONTRACT`)
//! stays honest against `Keyword::of`, `keyword_bit`, CR 702 ids, and the
//! citing scenarios under `scenarios/702/`.

gx_alloc::install!();

use std::path::{Path, PathBuf};

use gx_compile::keyword::CONTRACT;
use gx_compile::layout::keyword_bit;
use gx_ir::keyword::Keyword;

const FRONT_END_KEYWORDS: [&str; 26] = [
    "Flying",
    "Reach",
    "FirstStrike",
    "DoubleStrike",
    "Deathtouch",
    "Lifelink",
    "Trample",
    "Vigilance",
    "Haste",
    "Menace",
    "Defender",
    "Indestructible",
    "Infect",
    "Wither",
    "Fear",
    "Intimidate",
    "Shadow",
    "Horsemanship",
    "Skulk",
    "Flash",
    "Hexproof",
    "Shroud",
    "Devoid",
    "TrampleOverPlaneswalkers",
    "Exalted",
    "Flanking",
];

fn scenarios_702() -> PathBuf {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        cands.push(cwd.join("scenarios/702"));
    }
    if let Some(m) = option_env!("CARGO_MANIFEST_DIR") {
        cands.push(Path::new(m).join("../../scenarios/702"));
    }
    cands
        .into_iter()
        .find(|p| p.is_dir())
        .expect("scenarios/702 directory")
}

fn has_702_shape(cr: &str) -> bool {
    let Some(rest) = cr.strip_prefix("702.") else {
        return false;
    };
    let digits = rest
        .strip_suffix(|c: char| c.is_ascii_lowercase())
        .unwrap_or(rest);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

#[test]
fn every_keyword_the_front_end_accepts_has_a_row() {
    for kind in FRONT_END_KEYWORDS {
        assert!(
            Keyword::of(kind).is_some(),
            "Keyword::of({kind:?}) must be Some"
        );
        let count = CONTRACT.iter().filter(|row| row.kind == kind).count();
        assert_eq!(count, 1, "CONTRACT must have exactly one row for {kind}");
    }
    assert_eq!(CONTRACT.len(), FRONT_END_KEYWORDS.len());
}

#[test]
fn a_rows_bit_is_the_keywords_bit() {
    let mut used = 0u64;
    let mut bitless: Vec<&str> = Vec::new();
    for row in CONTRACT {
        let kw = Keyword::of(row.kind).expect("row.kind must be accepted by Keyword::of");
        assert_eq!(
            keyword_bit(kw),
            row.bit,
            "CONTRACT bit for {} disagrees with keyword_bit",
            row.kind
        );
        if row.bit == 0 {
            bitless.push(row.kind);
        } else {
            assert_eq!(
                row.bit.count_ones(),
                1,
                "CONTRACT bit for {} must set exactly one bit",
                row.kind
            );
            assert_eq!(
                used & row.bit,
                0,
                "CONTRACT bit for {} collides with another row",
                row.kind
            );
            used |= row.bit;
        }
    }
    assert_eq!(
        bitless,
        ["TrampleOverPlaneswalkers"],
        "only TrampleOverPlaneswalkers expands without its own signature bit"
    );
}

#[test]
fn a_rows_cr_id_has_the_702_shape() {
    for row in CONTRACT {
        assert!(
            has_702_shape(row.cr),
            "CONTRACT cr for {} ({:?}) does not have the 702.<digits>[a-z] shape",
            row.kind,
            row.cr
        );
    }
}

#[test]
fn a_rows_proof_scenario_exists_and_cites_the_rule() {
    let dir = scenarios_702();
    for row in CONTRACT {
        let Some(file) = row.proof else {
            continue;
        };
        let path = dir.join(file);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} proof {}: {e}", row.kind, path.display()));
        let cited = text.lines().any(|line| {
            let mut toks = line.split_whitespace();
            toks.next() == Some("cites") && toks.any(|t| t == row.cr)
        });
        assert!(
            cited,
            "{} proof {} does not cite {} as a whole token",
            row.kind, file, row.cr
        );
    }
}

#[test]
fn unproven_keywords_are_counted() {
    let unproven = CONTRACT.iter().filter(|row| row.proof.is_none()).count();
    eprintln!("unproven keywords: {unproven}/{}", CONTRACT.len());
    assert_eq!(
        unproven, 0,
        "every keyword in CONTRACT has a citing scenario"
    );
}
