//! The lowering families' registry (`gx_front::lower::families`) and their
//! hooks: eight families, each with its own name, an empty kind list and
//! a version the lowered-faces cache key carries; every hook a stub that
//! returns `None`, so each hook site keeps today's refusal (CR 603.2,
//! 614.1c, 601.2f, 700.2a, 701.23, 903.4f, 107.1). No card data needed.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::families::{self, ALL, Family};
use gx_front::lower::{ability, anyof, arith, cmdr, costred, enter, filter, library, modal};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

#[test]
fn every_family_has_its_own_name_and_no_kinds_yet() {
    let names: Vec<&str> = ALL.iter().map(|f| f.name).collect();
    assert_eq!(
        names,
        [
            "flow", "enter", "cmdr", "anyof", "costred", "library", "modal", "arith"
        ]
    );
    for (i, f) in ALL.iter().enumerate() {
        assert!(
            ALL.iter().skip(i + 1).all(|g| g.name != f.name),
            "{} twice",
            f.name
        );
        assert!(f.kinds.is_empty(), "{} lowers kinds already", f.name);
        assert_eq!(f.version, format!("{}/0", f.name));
    }
    assert!(!families::lowered("Instruction::If"));
    assert!(!families::lowered("Ability::Replacement"));
}

#[test]
fn the_key_follows_every_version() {
    const A: &[&str] = &["Kind::A"];
    let one = [
        Family {
            name: "one",
            kinds: A,
            version: "one/0",
        },
        Family {
            name: "two",
            kinds: &[],
            version: "two/0",
        },
    ];
    let mut bumped = one;
    bumped[1].version = "two/1";
    assert_ne!(families::key_of(&one), families::key_of(&bumped));
    let mut more = one;
    more[1].kinds = A;
    assert_ne!(families::key_of(&one), families::key_of(&more));
    assert_eq!(families::key_of(&one), families::key_of(&one));
    let key = families::key();
    assert_eq!(key, families::key_of(&ALL));
    for f in &ALL {
        assert!(
            key.contains(f.version),
            "{} missing from the key",
            f.version
        );
    }
}

#[test]
fn every_hook_is_a_stub() {
    let v = json(r#"{"kind":"Triggered","args":{"event":{"AnyOf":[]}}}"#);
    assert!(anyof::abilities(&v).is_none());
    assert!(enter::ability(&v).is_none());
    assert!(costred::ability(&v).is_none());
    assert!(modal::spell(&v).is_none());
    assert!(library::effect("Search", &v).is_none());
    assert!(cmdr::mana(&v).is_none());
    assert!(cmdr::state(&v).is_none());
    assert!(arith::number(&v).is_none());
}

/// Each hook site refuses as it did before the hook: by the same kind
/// name, or by the arm the hook falls through to.
#[test]
fn hook_sites_keep_todays_refusals() {
    // An enters replacement (CR 614.1c): `Ability::Replacement`.
    let a = json(r#"{"kind":"Replacement","args":{}}"#);
    assert_eq!(refusal(ability::ability(&a)), "Ability::Replacement");
    // A modal spell (CR 700.2a): `ModeSelection`.
    let a = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":{"count":1},"targets":[]},
            "body":{"instructions":[]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "ModeSelection");
    // A spell with no modes takes today's path.
    let a = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
            "body":{"instructions":[]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "shape:empty body");
    // A search (CR 701.23): `Operation::Search`.
    let e = json(r#"{"kind":"Search","args":{}}"#);
    assert_eq!(refusal(ability::effect(&e)), "Operation::Search");
    // A move of selected objects onto the battlefield falls through to
    // today's `Move` arm and its refusal.
    let e = json(
        r#"{"kind":"Move","args":{"objects":{"kind":"Selected","args":0},
            "destination":{"Battlefield":{"arrival":{}}},"qualifiers":[]}}"#,
    );
    assert_eq!(refusal(ability::effect(&e)), "ObjectSet::Selected");
    // Commander identity mana (CR 903.4f): today's `ManaProduction::` refusal.
    let e = json(
        r#"{"kind":"AddMana","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
            "restriction":null,"mana":"CommanderIdentity"}}"#,
    );
    assert_eq!(refusal(ability::effect(&e)), "ManaProduction::?");
    // A computed number (CR 107.1): `Expr::` and its kind.
    let n = json(r#"{"kind":"Sum","args":[]}"#);
    assert_eq!(refusal(filter::number(&n)), "Expr::Sum");
    // An object state: `ObjectFilter::State`.
    let f = json(r#"{"kind":"State","args":"Commander"}"#);
    assert_eq!(refusal(filter::filter(&f)), "ObjectFilter::State");
}
