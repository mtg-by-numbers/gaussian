//! Integration tests for `xengine`'s `--list-cards --facts-table`,
//! `--check --format F [--min-deck-size N]`, and `--resolve FILE`.
//!
//! No card names appear in source: every test card is selected dynamically
//! from the pinned oracle-grammar release by its compiled properties. Skips
//! with `ogram::ABSENT` when absent (panics under `GX_ORACLE_REQUIRE=1`).

gx_alloc::install!();

#[path = "../examples/xengine/card_facts.rs"]
mod card_facts;
#[path = "../examples/xengine/names_cache.rs"]
mod names_cache;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use gx_bench::real::{legalities, legality_of};
use gx_bench::real_cmdr::{link, names};
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_front::{lower, ogram};
use gx_prog::format::{LegalityField, Status};
use gx_prog::table::NameId;

use card_facts::{
    CheckOpts, FACTS_HEADER, check_decks, check_decks_with, facts_table_for,
    list_cards_facts_table, parse_format, resolve_file, resolve_text, validate_modes,
};

struct Loaded {
    pool: link::Pool,
    names: names::Names,
    all: Vec<lower::Lowered>,
    legal: std::sync::Arc<BTreeMap<String, [u8; 7]>>,
}

fn loaded() -> Option<&'static Loaded> {
    static LOADED: OnceLock<Option<Loaded>> = OnceLock::new();
    LOADED
        .get_or_init(|| {
            let rel = ogram::Release::open(&ogram::default_dir()?).expect("open release");
            Some(Loaded {
                pool: link::Pool::load().expect("pool"),
                names: names::Names::load().expect("names"),
                all: lower::cached(&rel).expect("lowered cache"),
                legal: legalities(&rel).expect("legalities"),
            })
        })
        .as_ref()
}

fn scratch(tag: &str) -> PathBuf {
    let base = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("TEST_TMPDIR").map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("xengine_facts").join(tag);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

fn skip() {
    println!("xengine_facts: SKIP: {}", ogram::ABSENT);
}

#[test]
fn facts_table_is_deterministic_and_matches_compiled_cards() {
    let Some(env) = loaded() else { return skip() };
    assert!(validate_modes([false, true, true, false, false, false, false]).is_ok());
    let sample: Vec<_> = env.all.iter().take(200).cloned().collect();
    let rev: Vec<_> = sample.iter().rev().cloned().collect();
    assert_eq!(
        facts_table_for(&sample, &env.legal),
        facts_table_for(&rev, &env.legal)
    );

    let table = list_cards_facts_table().expect("facts table");
    let mut lines = table.lines();
    assert_eq!(lines.next(), Some(FACTS_HEADER));
    let ncols = FACTS_HEADER.split('\t').count();
    let (mut by_id, mut prev) = (BTreeMap::new(), "");
    for line in lines {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), ncols, "{line}");
        assert!(cols[0] > prev, "unsorted: {} <= {prev}", cols[0]);
        prev = cols[0];
        by_id.insert(cols[0], cols);
    }
    assert!(by_id.len() > 1000);

    let compile = |l: &lower::Lowered| {
        l.faces
            .is_empty()
            .then(|| layout::compile(&l.card, &Subtypes::default()).ok())
            .flatten()
    };
    let basic = env
        .all
        .iter()
        .find(|l| {
            compile(l).is_some_and(|r| r.types & types::LAND != 0 && r.supertypes & 1 != 0)
                && !layout::deck_facts(NameId(0), &[&l.card])
                    .land_types
                    .is_empty()
        })
        .expect("compiled basic land");
    let bc = &by_id[basic.oracle_id.as_str()];
    let bdf = layout::deck_facts(NameId(0), &[&basic.card]);
    let bprod = bdf.produces.or(bdf.land_types.mana()).bits().to_string();
    let bleg = legality_of(env.legal.get(&basic.oracle_id)).0.to_string();
    assert_eq!(
        (bc[1], bc[2], bc[3], bc[4], bc[16], bc[27]),
        (basic.name.as_str(), "1", "normal", "0", "1", "row")
    );
    assert_eq!(
        (&bc[5..11], bc[19], bc[26], bc[28]),
        (
            &["0", "0", "0", "0", "0", "0"][..],
            bprod.as_str(),
            bleg.as_str(),
            ""
        )
    );
    assert!(!bc[29].is_empty(), "basic land subtypes");

    let (cr, _) = env
        .all
        .iter()
        .find_map(|l| {
            let r = compile(l)?;
            (r.types & types::CREATURE != 0 && r.cost[..5].iter().any(|&p| p > 0) && r.power > 0)
                .then_some((l, r))
        })
        .expect("compiled coloured creature");
    let one = facts_table_for(std::slice::from_ref(cr), &env.legal);
    assert_eq!(
        by_id[cr.oracle_id.as_str()].join("\t"),
        one.lines().nth(1).unwrap()
    );
    assert!(
        by_id.values().any(|c| !c[32].is_empty() && c[32] != "0"),
        "loyalty"
    );
    assert!(
        by_id.values().any(|c| !c[33].is_empty() && c[33] != "0"),
        "defense"
    );
    assert!(
        by_id
            .values()
            .any(|c| c[15] == "2" && c[28].contains("{X}{X}")),
        "double-X"
    );
}

#[test]
fn check_format_legacy_rejects_five_copies_not_legal_and_respects_min_size() {
    let Some(env) = loaded() else { return skip() };
    let legacy = parse_format("legacy").expect("legacy");
    let leg =
        |l: &lower::Lowered| legality_of(env.legal.get(&l.oracle_id)).get(LegalityField::Legacy);
    let ok_row = |l: &lower::Lowered| {
        (l.faces.is_empty() && env.pool.reasons(&l.oracle_id).is_empty())
            .then(|| layout::compile(&l.card, &Subtypes::default()).ok())
            .flatten()
    };
    let pick = |want_leg: bool, f: fn(&layout::Row) -> bool| {
        env.all
            .iter()
            .find(|l| {
                let s = leg(l);
                let leg_ok = if want_leg {
                    s == Status::Legal
                } else {
                    matches!(s, Status::NotLegal | Status::Banned)
                };
                leg_ok && ok_row(l).is_some_and(|r| f(&r))
            })
            .expect("matching card")
    };
    let basic = pick(true, |r| {
        r.types & types::LAND != 0 && r.supertypes & 1 != 0
    });
    let spell = pick(true, |r| r.supertypes & 1 == 0);
    let bad = pick(false, |_| true);
    let why = if leg(bad) == Status::Banned {
        "format:banned"
    } else {
        "format:not_legal"
    };

    let dir = scratch("legacy_check");
    let (sn, bn, lan) = (&spell.name, &bad.name, &basic.name);
    let v60 = dir.join("valid60.txt");
    std::fs::write(&v60, format!("4 {sn}\n56 {lan}\n")).expect("write");
    let opts = CheckOpts {
        format: Some(legacy),
        min_deck_size: None,
    };
    let (out, ok) = check_decks(&v60, opts).expect("check_decks");
    assert!(ok && out.is_empty(), "{out}");

    let check = |stem: &str, a: u32, an: &str, b: u32, min: Option<u16>, want: &str| {
        let p = dir.join(format!("{stem}.txt"));
        std::fs::write(&p, format!("{a} {an}\n{b} {lan}\n")).expect("write");
        let o = CheckOpts {
            format: Some(legacy),
            min_deck_size: min,
        };
        let (out, ok) = check_decks_with(&env.pool, &env.names, &p, o).expect("check");
        assert_eq!(ok, want.is_empty(), "{stem}: {out}");
        assert!(out.contains(want), "{stem}: {out}");
    };
    let c5 = format!("five\t{sn}\tformat:copies");
    let c40 = format!("five40\t{sn}\tformat:copies");
    let b60 = format!("bad\t{bn}\t{why}");
    let b40 = format!("bad40\t{bn}\t{why}");
    check("five", 5, sn, 55, None, &c5);
    check("bad", 1, bn, 59, None, &b60);
    check("d40a", 4, sn, 36, None, "d40a\t*\tformat:size:40");
    check("d40b", 4, sn, 36, Some(40), "");
    check("five40", 5, sn, 35, Some(40), &c40);
    check("bad40", 1, bn, 39, Some(40), &b40);
}

#[test]
fn synthetic_facts_row_and_resolve() {
    use gx_front::ir::{card::Card, cost::ManaCost};
    use gx_prog::card::{CopyLimit, DeckFacts, Identity, LandTypes};
    use gx_prog::format::Legality;
    use gx_prog::spell::{FlexPip, GENERIC, SNOW, Timing};
    let mut row = layout::Row::default();
    (row.types, row.supertypes, row.colours, row.keywords) = (types::CREATURE, 2, 0b0100_0101, 9);
    (row.power, row.toughness, row.mana_value, row.x, row.timing) = (4, 5, 9, 2, Timing::Instant);
    (row.cost[0], row.cost[2], row.cost[SNOW], row.cost[GENERIC]) = (1, 2, 1, 3);
    row.flex = vec![
        FlexPip::hybrid(0, 1),
        FlexPip::phyrexian(2),
        FlexPip::hybrid_phyrexian(3, 4),
    ];
    let mut mc = ManaCost::default();
    (mc.pips[0], mc.pips[2], mc.generic, mc.x) = (1, 2, 3, 2);
    let card = Card {
        cost: Some(mc),
        ..Card::default()
    };
    let l = lower::Lowered {
        oracle_id: "id-0".into(),
        name: "Synth".into(),
        card,
        ..Default::default()
    };
    let mut df = DeckFacts::new(NameId(1));
    (df.identity, df.produces, df.land_types, df.copy_limit) = (
        Identity::from_bits(31),
        Identity::W,
        LandTypes::FOREST,
        CopyLimit::UpTo(7),
    );
    let mstr = card_facts::format_mana_cost(false, row.cost, row.x, &row.flex);
    let vf = card_facts::ViewFacts {
        row,
        identity: 31,
        extra: [
            mstr.clone(),
            "Bear".into(),
            "4".into(),
            "5".into(),
            "".into(),
            "".into(),
        ],
    };
    let leg = Legality::NONE.with(LegalityField::Legacy, Status::Legal);
    let mut line = String::new();
    card_facts::format_facts_row(&l, &vf, &df, leg, &mut line);
    let t = types::CREATURE;
    let lw = leg.0;
    let want = format!(
        "id-0\tSynth\t1\tnormal\t9\t1\t0\t2\t0\t0\t0\t3\t1\t2\t2\t2\t0\t5\t31\t17\t{t}\t2\t4\t5\t9\tinstant\t{lw}\t7\t{mstr}\tBear\t4\t5\t\t\n"
    );
    assert_eq!(line, want);
    assert_eq!(mstr, "{X}{X}{3}{W}{B}{B}{S}{W/U}{B/P}{R/G/P}");
    let ns = names::Names::of(vec![("id-1".into(), 0, "Élan's Relic".into(), true)]);
    let got = resolve_text(&ns, "# hdr\n\n  ELAN\u{2019}S   RELIC  \nMissing\n");
    assert_eq!(got, "ELAN\u{2019}S   RELIC\tid-1\nMissing\t\n");
}

#[test]
fn resolve_maps_folded_names_to_oracle_ids() {
    let Some(env) = loaded() else { return skip() };
    let pick = |ch| {
        env.all
            .iter()
            .find(|l| l.name.contains(ch) && env.names.resolve(&l.name) == Ok(l.oracle_id.as_str()))
    };
    let card = pick('\'').or_else(|| pick(' ')).expect("resolvable card");
    let folded = card
        .name
        .to_ascii_uppercase()
        .replace('\'', "\u{2019}")
        .replace(' ', "   ");
    let unk = "Nonexistent Synthetic Card 9999";
    let input = format!("# comment\n\n  {folded}  \n{}\n{unk}\n", card.name);
    let out = resolve_text(&env.names, &input);
    assert_eq!(out, resolve_text(&env.names, &input));
    let file = scratch("resolve").join("names.txt");
    std::fs::write(&file, &input).expect("write");
    assert_eq!(resolve_file(&file).expect("resolve_file"), out);
    assert_eq!(
        out,
        format!(
            "{folded}\t{}\n{}\t{}\n{unk}\t\n",
            card.oracle_id, card.name, card.oracle_id
        )
    );
}
