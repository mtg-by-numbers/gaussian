//! An ability preceded by a word (CR 607.2m, 614.12b) as a program row: the
//! entry choice flag, the trigger-time condition kind and its value, the
//! refusal, and how many of the pool's two-word cards reach a program row.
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
    // CR 614.12: a word and a colour are two choices of one entry; there is no third.
    let mut then = |c: Choose| {
        let entry = Entry {
            choose: Some(c),
            ..Entry::default()
        };
        row(&entry, &Subtypes::default(), &mut rows)
    };
    then(Choose::Colour).expect("a second choice of another kind");
    assert_eq!(then(Choose::Player).unwrap_err(), "engine:enter choices");
    assert_eq!(rows.entry().choose, [kind::WORD, kind::COLOUR]);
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

/// CR 607.2m: an anchored ability that is not a triggered ability is refused by
/// name, never lowered as an approximation; an anchored trigger with a condition of
/// its own tests both.
#[test]
fn an_anchored_static_is_refused_and_a_condition_is_kept() {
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
    // CR 603.4: the trigger's own condition stands beside the word's.
    let a = Ability::Anchored {
        word: 1,
        ability: Box::new(at_the_end(true)),
    };
    let row = compile(&card(a), &Subtypes::default()).expect("one condition beside the word's");
    let t = &row.triggers[0];
    assert_eq!(t.cond.kind, cond::ALL_OF);
    assert_eq!(t.members[0].kind, cond::CHOSEN_WORD);
    assert_eq!((t.members[0].value, t.members[1].kind), (1, cond::COUNT));
}

/// The pool's two-word cards that the front lowers: the one whose two anchors
/// are triggered abilities compiles, and so do those that anchor a static
/// ability or a permission (CR 607.2m, 611.3a). The rest never reach the compiler: each keeps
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
    // The three the front lowers; every other card of the fourteen is refused
    // before the compiler sees it.
    const LOWERED: [&str; 3] = [
        "295a831c-490e-42ba-afc1-dab3524a4f0c",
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
            Err(r) => panic!("{} refuses: {r}", f.oracle_id),
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 3, "the lowered cards are in the release");
    assert_eq!(compiled, 3, "anchored triggers, static abilities and permissions");
}

/// CR 607.2m, 611.2a: each trigger row holds the effects of its own text, an anchored one and
/// the plain one printed after it. A row that adds an effect it does not hold is a compile error
/// (`routine::validate`), so the pool's digest shows any such card as refused.
#[test]
fn an_anchored_trigger_holds_its_own_effects() {
    use gx_ir::continuous::{Continuous, Duration};
    use gx_ir::effect::Recipient;
    use gx_ir::filter::ObjRef;
    let grants = |k| {
        let on = Recipient::Objects(ObjSet::One(ObjRef::Source));
        let changes = vec![Change::GrantKeyword(k)];
        let duration = Duration::EndOfTurn;
        let Ability::Triggered { event, mut body } = at_the_end(false) else {
            panic!("a trigger");
        };
        body.effects = vec![Effect::Continuous(Continuous {
            duration,
            changes,
            on,
        })];
        Ability::Triggered { event, body }
    };
    use gx_ir::keyword::Keyword::{Haste, Menace};
    let mut c = card(Ability::Anchored {
        word: 0,
        ability: Box::new(grants(Menace)),
    });
    c.abilities.push(grants(Haste));
    let row = compile(&c, &Subtypes::default()).expect("both compile");
    let [first, second] = &row.effects.triggers[..] else {
        panic!("two tables: {:?}", row.effects.triggers);
    };
    assert_eq!((first.len(), second.len()), (1, 1));
    assert_ne!(first, second);
}

/// CR 607.2m, 603.2d: an anchored ability that makes others trigger again is that row with the word.
#[test]
fn an_anchored_extra_trigger_row_carries_the_word() {
    let again = Ability::TriggersAgain(Box::new(gx_ir::again::TriggersAgain {
        sources: Filter::Type(CardType::Creature),
        causes: vec![TriggerEvent::Attacks(Filter::Type(CardType::Creature))],
        condition: None,
        never: false,
        granted: false,
    }));
    let st = Subtypes::default();
    let plain = compile(&card(again.clone()), &st).expect("compiles");
    let a = Ability::Anchored {
        word: 1,
        ability: Box::new(again),
    };
    let r = compile(&card(a), &st).expect("compiles");
    assert_eq!(plain.again[0].word, None);
    let want = gx_prog::again::Again {
        word: Some(1),
        ..plain.again[0]
    };
    assert_eq!(r.again, [want]);
    assert!(r.triggers.is_empty());
}
