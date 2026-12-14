//! A word of targeted cards put onto the battlefield as one (CR 608.2b, 400.6, 115.1):
//! "return two target creature cards from your graveyard to the battlefield". The word is
//! a `Library::Put` of the union of its targets; the routine loops the put over them in one
//! batch instead of refusing `compile:one object as a set`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::library::{Chosen, Dest, Library};

/// A spell with `n` creature-card targets in a graveyard and `put` as its only instruction.
fn body(n: u8, to: Dest, set: ObjSet) -> Body {
    let t = Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    Body {
        targets: vec![t; usize::from(n)],
        effects: vec![Effect::Library(Box::new(Library::Put {
            from: Chosen::Set(set),
            to,
            tapped: true,
            controller: PlayerRef::You,
        }))],
        ..Body::default()
    }
}

fn word(n: u8) -> ObjSet {
    ObjSet::Union((0..n).map(|i| ObjSet::One(ObjRef::Target(i))).collect())
}

/// Whether the routine holds op `code` (`FOR_EACH_IN` is 0x0C).
fn has(c: &routine::Compiled, code: u8) -> bool {
    c.ops.iter().any(|o| o.opcode == code)
}

/// Two and three targets put onto the battlefield, under their controller or their owner.
#[test]
fn a_word_of_targets_put_onto_the_battlefield_compiles() {
    for n in [2u8, 3] {
        for to in [Dest::Battlefield, Dest::BattlefieldUnderOwner] {
            let c = routine::compile(&body(n, to, word(n)), &Subtypes::default())
                .unwrap_or_else(|e| panic!("word of {n} to {to:?}: {e}"));
            assert_eq!(c.targets, n);
            assert!(has(&c, 0x0C), "one loop over the word's set");
        }
    }
}

/// A put of one target keeps its plain routine: no set, no loop.
#[test]
fn a_put_of_one_target_has_no_loop() {
    let c = routine::compile(
        &body(1, Dest::Battlefield, ObjSet::One(ObjRef::Target(0))),
        &Subtypes::default(),
    )
    .expect("one target");
    assert!(!has(&c, 0x0C));
}

/// A put into a zone other than the battlefield of a word keeps its refusal by name.
#[test]
fn a_word_put_into_another_zone_keeps_its_refusal() {
    let err = routine::compile(&body(2, Dest::Zone(Destination::Hand), word(2)), &Subtypes::default())
        .expect_err("refused");
    assert_eq!(err, "engine:put of a set");
}
