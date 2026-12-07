// card-data: the pinned oracle-grammar release (the last test only; it skips, saying so, when absent)
//! Real Class enchantments: the level gates and level-up bars a lowered Class
//! face carries reach the engine through [`RealBook`]'s [`Program`] methods
//! (D-M2, CR 717.2a, 717.2d, 717.3).
//!
//! Invented rows only: no pool Class face in the pinned release lowers (its
//! level text parses as a trigger on gaining a level, which the front end
//! refuses), so the card is built the way `gx_front::lower` delivers one —
//! `Lowered::levels` beside a card whose abilities are the levels in order —
//! and enters through `RealBook::of`, the same door the bench uses. The
//! expected side is `gx_compile::class::compile_class` on that same card
//! (whose own test pins the compile); this test pins the program:
//! `has_class_levels`, every static's and trigger's minimum level, every
//! ability's `(min, up_to)` requirement, and the bars themselves (sorcery
//! speed, the bar's mana, `(0, N)`).

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::class::{ClassBar, compile_class};
use gx_compile::filter::Subtypes;
use gx_front::ir::ability::{Ability, Limits, Step, TriggerEvent};
use gx_front::ir::card::{Card, Layout};
use gx_front::ir::change::{Amount, Change};
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::statics::{Scope, StaticAbility};
use gx_front::ir::value::Value;
use gx_front::lower::{ClassLevel, Lowered};
use gx_prog::spell::{GENERIC, Pips, Timing};
use gx_view::derive::Program;

fn mana(generic: u8, pips: [u8; 6]) -> ManaCost {
    ManaCost {
        pips,
        generic,
        ..ManaCost::default()
    }
}

/// A mana cost as the compiled rows carry it (W, U, B, R, G, `{C}`, generic).
fn pips(m: &ManaCost) -> Pips {
    let mut p: Pips = [0; 8];
    for (d, s) in p.iter_mut().zip(m.pips) {
        *d = s;
    }
    if let Some(g) = p.get_mut(GENERIC) {
        *g = m.generic;
    }
    p
}

fn static_pump() -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        }),
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(0),
        }],
        cond: None,
    })
}

fn upkeep_gain(n: i32) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(n),
            )],
            ..Default::default()
        },
    }
}

fn activated_gain(generic: u8, n: i32) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Mana(mana(generic, [0; 6]))],
        },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(n),
            )],
            ..Default::default()
        },
    }
}

/// An invented three-level Class face: level 1 static, level 2 trigger, level 3
/// activated, with the level-2 and level-3 bars (CR 717.2a).
fn class_face() -> Lowered {
    let bars = [
        ClassBar {
            cost: mana(1, [0, 0, 0, 1, 0, 0]),
            first: 1,
        },
        ClassBar {
            cost: mana(2, [0, 0, 0, 1, 0, 0]),
            first: 2,
        },
    ];
    Lowered {
        card: Card {
            types: vec![CardType::Enchantment],
            cost: Some(mana(0, [0, 0, 0, 1, 0, 0])),
            abilities: vec![static_pump(), upkeep_gain(1), activated_gain(1, 2)],
            ..Card::default()
        },
        layout: Layout::Class,
        levels: bars
            .iter()
            .map(|b| ClassLevel {
                cost: b.cost,
                first: b.first,
            })
            .collect(),
        ..Lowered::default()
    }
}

#[test]
fn class_levels_reach_the_real_program() {
    let st = Subtypes::default();
    let l = class_face();
    let bars: Vec<ClassBar> = l
        .levels
        .iter()
        .map(|lv| ClassBar {
            cost: lv.cost,
            first: lv.first,
        })
        .collect();
    let expected = compile_class(&l.card, &bars, &st).expect("the class face compiles");
    let want = expected
        .class
        .clone()
        .expect("compile_class records the class rows");
    let book = RealBook::of(&[&l]).expect("the class face enters the program");

    assert!(
        book.has_class_levels(),
        "real_class: the program serves the face's class levels"
    );
    for (i, &min) in want.static_min.iter().enumerate() {
        let i = u8::try_from(i).expect("static index fits u8");
        assert_eq!(
            book.static_min_level(1, 0, i),
            min,
            "real_class: static {i} is gated at its compiled level"
        );
    }
    for (i, &min) in want.trigger_min.iter().enumerate() {
        let i = u8::try_from(i).expect("trigger index fits u8");
        assert_eq!(
            book.trigger_min_level(1, 0, i),
            min,
            "real_class: trigger {i} is gated at its compiled level"
        );
    }
    for (i, &req) in want.ability_req.iter().enumerate() {
        let i = u8::try_from(i).expect("ability index fits u8");
        let routine = book
            .ability(1, 0, i)
            .unwrap_or_else(|| panic!("real_class: ability {i} is in the program"))
            .effect
            .routine;
        assert_eq!(
            book.ability_level_req(routine),
            req,
            "real_class: ability {i} carries its compiled requirement"
        );
    }
    // CR 717.2a: one sorcery-speed level-up bar per level past the first,
    // costing that level's mana, `(0, N)` for level `N`.
    let first = expected.abilities.len() - l.levels.len();
    for (k, lv) in l.levels.iter().enumerate() {
        let idx = u8::try_from(first + k).expect("bar index fits u8");
        let bar = book
            .ability(1, 0, idx)
            .unwrap_or_else(|| panic!("real_class: bar {k} is in the program"));
        assert_eq!(
            bar.effect.timing,
            Timing::Sorcery,
            "real_class: bar {k} is activated at sorcery speed"
        );
        assert_eq!(
            bar.cost,
            pips(&lv.cost),
            "real_class: bar {k} costs its level's mana"
        );
        assert_eq!(
            book.ability_level_req(bar.effect.routine),
            (0, u8::try_from(k + 2).expect("level fits u8")),
            "real_class: bar {k} takes the object to level {}",
            k + 2
        );
    }
}

/// One real Class face of the pinned release whose level text is a "becomes
/// level N" trigger lowers, compiles and enters the program: its level-trigger
/// rows are `On::ClassLevel`, gated at the level they sit in (CR 717.2a, 603.2).
/// Prints counts only; skips, saying so, when the release is absent.
#[test]
fn a_real_class_face_serves_its_level_triggers() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("real_class: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = gx_front::census::Schema::new(&rel.schema).expect("schema types");
    let mut found = None;
    rel.faces(|f, _| {
        if found.is_some() || f.layout != "class" {
            return;
        }
        let Ok(l) = gx_front::lower::judge(&schema, f) else {
            return;
        };
        let has = l.card.abilities.iter().any(|a| {
            matches!(
                a,
                Ability::Triggered {
                    event: TriggerEvent::ClassLevel { .. },
                    ..
                }
            )
        });
        if has && RealBook::of(&[&l]).is_ok() {
            found = Some(l);
        }
    })
    .expect("the faces decode");
    let l = found.expect("a real Class face with a level trigger enters the program");
    let book = RealBook::of(&[&l]).expect("the class face enters the program");
    let mut rows = 0;
    for i in 0..gx_prog::spell::MAX_TRIGGERS {
        let Some(t) = book.trigger(1, 0, i) else {
            break;
        };
        if t.on == gx_prog::spell::On::ClassLevel {
            rows += 1;
            assert!(
                (2..=3).contains(&book.trigger_min_level(1, 0, i)),
                "real_class: a level trigger is gated at the level it sits in"
            );
        }
    }
    println!("real_class: level-trigger rows={rows}");
    assert!(rows > 0, "real_class: the program serves the level trigger");
}
