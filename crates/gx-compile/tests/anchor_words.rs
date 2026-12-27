//! An ability preceded by a word (CR 607.2m, 614.12b) as a program row: the
//! entry choice flag, the trigger-time condition kind and its value, the two
//! refusals, and how many of the pool's two-word cards reach a program row.
//! Hand-built IR, and the pinned release for the reach.

gx_alloc::install!();

use gx_compile::anchor::anchored_cond;
use gx_compile::enter::{Rows, row};
use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::effect::{Body, Effect};
use gx_ir::enter::{Choose, Entry};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value;
use gx_prog::chosen::kind;
use gx_prog::spell::cond;

/// CR 614.12b, 607.2f: a choice between two words sets one entry flag.
#[test]
fn the_word_entry_sets_its_flag() {
    let mut rows = Rows::default();
    row(
        &Entry {
            choose: Some(Choose::Word(2)),
            ..Entry::default()
        },
        &Subtypes::default(),
        &mut rows,
    )
    .expect("the entry compiles");
    assert_eq!(rows.entry().choose, [kind::WORD, kind::NONE]);
    // A face that chooses a word and a colour is refused by name.
    assert_eq!(
        row(
            &Entry {
                choose: Some(Choose::Colour),
                ..Entry::default()
            },
            &Subtypes::default(),
            &mut rows
        )
        .unwrap_err(),
        "engine:enter choices"
    );
}

/// A triggered ability at the end step, gaining 2, optionally behind an
/// intervening "if" (CR 603.4).
fn at_the_end(intervening: bool) -> Ability {
    let mut effects = vec![Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Fixed(2),
    )];
    if intervening {
        // "if you control a creature": a count, which `routine::flow` folds
        // into the trigger's own condition (CR 603.4).
        effects.insert(
            0,
            Effect::Intervening(Cond::Compare(
                Value::Count(Box::new(ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::Type(CardType::Creature),
                })),
                gx_ir::value::Cmp::Ge,
                Value::Fixed(1),
            )),
        );
    }
    Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::End,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
    }
}

fn card(a: Ability) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        abilities: vec![a],
        ..Card::default()
    }
}

/// CR 607.2m, 614.12b: an anchored trigger carries the word's index as its
/// trigger-time condition, and the row is otherwise the trigger's own.
#[test]
fn an_anchored_trigger_carries_the_word_condition() {
    let st = Subtypes::default();
    let plain = compile(&card(at_the_end(false)), &st).expect("compiles");
    let a = Ability::Anchored {
        word: 1,
        ability: Box::new(at_the_end(false)),
    };
    let r = compile(&card(a), &st).expect("compiles");
    let (p, t) = (
        plain.triggers.first().expect("one trigger"),
        r.triggers.first().expect("one trigger"),
    );
    // The row is the trigger's own, with the word's condition in place of the
    // intervening "if" it does not have (CR 607.2m).
    assert_eq!(p.cond.kind, cond::NONE);
    assert_eq!(t.on, p.on);
    assert_eq!(t.this, p.this);
    assert_eq!(t.cond.kind, cond::CHOSEN_WORD);
    assert_eq!(t.cond.value, 1);
    assert_eq!(anchored_cond(0).value, 0);
    assert_eq!(anchored_cond(1).kind, cond::CHOSEN_WORD);
}

/// CR 607.2m: an anchored ability that is not a triggered ability, and an
/// anchored trigger that already tests a condition of its own, are refused by
/// name — never lowered as an approximation.
#[test]
fn the_two_anchor_refusals() {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
        cond: None,
    };
    let a = Ability::Anchored {
        word: 0,
        ability: Box::new(Ability::Static(s)),
    };
    assert_eq!(
        compile(&card(a), &Subtypes::default()).unwrap_err(),
        "shape:anchor word on Static"
    );
    let a = Ability::Anchored {
        word: 0,
        ability: Box::new(at_the_end(true)),
    };
    assert_eq!(
        compile(&card(a), &Subtypes::default()).unwrap_err(),
        "shape:anchor word with a trigger condition"
    );
}

/// The pool's two-word cards that the front lowers: the one whose two anchors
/// are triggered abilities compiles, and the one that anchors a static ability
/// refuses by name (CR 607.2m). The rest never reach the compiler: each keeps
/// the refusal of a kind its own body still needs (measured at the pinned
/// release, `the_two_word_cards_of_the_pool_lower` in `gx-front`).
#[test]
fn the_lowered_two_word_cards_compile() {
    use gx_front::census::Schema;
    use gx_front::lower;
    use gx_front::ogram;
    let Some(dir) = ogram::default_dir() else {
        println!("anchor_words: SKIP: {}", ogram::ABSENT);
        return;
    };
    // The two the front lowers; every other card of the fourteen is refused
    // before the compiler sees it.
    const LOWERED: [&str; 2] = [
        "4d819d35-5cd3-48f1-a77a-b7c3ff82c62e",
        "e7af31ff-fa1b-4225-b3bc-fde80ac72d0a",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let st = Subtypes::default();
    let mut seen = 0;
    let mut compiled = 0;
    rel.faces(|f, _| {
        if !LOWERED.contains(&f.oracle_id.as_str()) {
            return;
        }
        seen += 1;
        let card = lower::judge(&schema, f)
            .unwrap_or_else(|r| panic!("{} refuses: {r:?}", f.oracle_id))
            .card;
        match compile(&card, &st) {
            Ok(_) => compiled += 1,
            Err(r) => assert_eq!(r, "shape:anchor word on Static", "{}", f.oracle_id),
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 2, "both lowered cards are in the release");
    assert_eq!(compiled, 1, "one anchors only triggered abilities");
}
