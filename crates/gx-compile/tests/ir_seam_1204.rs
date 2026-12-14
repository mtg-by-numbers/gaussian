//! Seam 12-04 (D-LABEL, D-LAY-1, D-LAY-20, D-FILT-1, D-AP2): the appended IR
//! variants of the wave are reachable, and each is refused by its own name
//! until the lane that builds it replaces the refusal (and this assertion).
//! The three counter kinds are correct at once: each compiles to its id.
//!
//! Sections follow the seam PR: Saga (LAY-S1), split (LAY-P1), double-faced
//! (LAY-T1), Layouts II (LAY-X1), the lowering seam (SEAM-LOW-1), the event
//! subject (SK-E1) and the enchant filter (D-FILT-1).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::counter as ids;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::ability::{Ability, CounterBand, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::{Card, Layout};
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Counter, Effect, Recipient, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;
use gx_ir::value::Value;

/// The refusal compiling `effect` alone produces, `None` when it compiles.
fn refusal(effect: Effect) -> Option<String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).err()
}

/// The refusal compiling a creature card with `ability` alone produces.
fn face(ability: Ability) -> Option<String> {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![ability],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).err()
}

/// A triggered ability on `event` that gains one life.
fn on(event: TriggerEvent) -> Ability {
    Ability::Triggered {
        event,
        body: Body {
            targets: Vec::new(),
            effects: vec![gain()],
            ..Default::default()
        },
    }
}

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))
}

fn this() -> ObjSet {
    ObjSet::One(ObjRef::Source)
}

fn kw(k: Keyword) -> Option<String> {
    face(Ability::Keyword(k))
}

fn want(s: &str) -> Option<String> {
    Some(s.to_owned())
}

/// A counter kind put on the source compiles to its id (CR 122.1).
fn counter_compiles(k: Counter, id: u8) {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::AddCounters {
            on: this(),
            counter: k,
            count: Value::Fixed(1),
        }],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("compiles");
    let w = assemble_text(&format!("ADD_COUNTERS ctx.self, #{id}, #1\nRET")).expect("ops");
    assert_eq!(format!("{:?}", c.ops), format!("{w:?}"), "{k:?}");
}

// --- Saga (LAY-S1): CR 715.2a-c, 702.155a, 122.1.

#[test]
fn saga_variants_compile() {
    // The chapter row is built since LAY-S4 and read ahead since LAY-S5: both compile.
    assert_eq!(face(on(TriggerEvent::Chapter(1))), None);
    assert_eq!(kw(Keyword::ReadAhead), None);
}

#[test]
fn lore_level_and_charge_counters_compile_to_their_ids() {
    assert_eq!((ids::LORE, ids::LEVEL, ids::CHARGE), (10, 11, 12));
    counter_compiles(Counter::Lore, ids::LORE);
    counter_compiles(Counter::Level, ids::LEVEL);
    counter_compiles(Counter::Charge, ids::CHARGE);
}

// --- Split (LAY-P1): CR 702.102a, 702.127a.

#[test]
fn split_keywords_refuse_by_name() {
    assert_eq!(kw(Keyword::Fuse), want("engine:fuse"));
    assert_eq!(kw(Keyword::Aftermath), want("engine:aftermath"));
}

#[test]
fn split_keywords_compile_on_a_split_card() {
    use gx_compile::layout::compile_card;
    let st = Subtypes::default();
    let with = |k| Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Keyword(k)],
        ..Card::default()
    };
    let (c, l, r) = (
        with(Keyword::Fuse),
        with(Keyword::Fuse),
        with(Keyword::Fuse),
    );
    assert!(compile_card(&[&c, &l, &r], Layout::Split, &st).is_ok());
    let (c, l, r) = (
        with(Keyword::Aftermath),
        Card::default(),
        with(Keyword::Aftermath),
    );
    let l = Card {
        types: vec![CardType::Instant],
        ..l
    };
    assert!(compile_card(&[&c, &l, &r], Layout::Split, &st).is_ok());
}

// --- Double-faced (LAY-T1): CR 204.2, 701.27, 701.28, 702.145a.

#[test]
fn double_faced_variants_refuse_by_name() {
    // LAY-T2: a colour indicator compiles; its colours are the face's (CR 204.2).
    assert_eq!(face(Ability::ColourIndicator(0b1)), None);
    // Transform, convert, the transforms trigger and the transformed filter
    // are built since LAY-T4 (`tests/transform_rows.rs`).
    assert_eq!(refusal(Effect::Transform(this())), None);
    assert_eq!(refusal(Effect::Convert(this())), None);
    assert_eq!(
        face(on(TriggerEvent::Transforms(Filter::SameObject(
            ObjRef::Source
        )))),
        None
    );
    let dies = Effect::Destroy(ObjSet::Zone {
        zone: gx_ir::filter::Zone::Battlefield,
        players: None,
        filter: Filter::Transformed,
    });
    assert_eq!(refusal(dies), None);
    // CR 702.145a: both keywords compile (the entry row carries them).
    assert_eq!(kw(Keyword::Daybound), None);
    assert_eq!(kw(Keyword::Nightbound), None);
}

// --- Layouts II (LAY-X1): CR 709.5f-i, 711.2, 722.2, 723.3, 702.140.

#[test]
fn layouts_two_variants_refuse_by_name() {
    // CR 709.5h, 709.5i: a Room's own door triggers compile; one that hears
    // another Room does not.
    assert_eq!(face(on(TriggerEvent::UnlocksThisDoor)), None);
    assert_eq!(
        face(on(TriggerEvent::FullyUnlocks(Filter::SameObject(
            ObjRef::Source
        )))),
        None
    );
    assert_eq!(
        face(on(TriggerEvent::FullyUnlocks(Filter::Any))),
        want("engine:room trigger")
    );
    assert_eq!(
        face(on(TriggerEvent::Mutates(Filter::Any))),
        want("engine:mutates trigger")
    );
    let band = CounterBand {
        counter: Counter::Level,
        min: 1,
        max: Some(3),
        pt: Some((2, 2)),
        creature: false,
        abilities: Vec::new(),
    };
    assert_eq!(
        face(Ability::CounterBand(Box::new(band))),
        want("engine:counter band")
    );
    // CR 723.3a: "enters prepared" compiles (the entry row carries it).
    assert_eq!(face(Ability::EntersPrepared), None);
    assert_eq!(
        refusal(Effect::UnlockDoor(this())),
        want("engine:door effect")
    );
    assert_eq!(
        refusal(Effect::LockOrUnlockDoor(this())),
        want("engine:door effect")
    );
    // CR 723.3a: "becomes prepared" of the source compiles; a set refuses by name.
    assert_eq!(refusal(Effect::Prepare(this())), None);
    assert_eq!(
        refusal(Effect::Prepare(ObjSet::EventGroup)),
        want("engine:prepare set")
    );
    assert_eq!(refusal(Effect::Unprepare(this())), want("engine:prepare"));
    assert_eq!(
        kw(Keyword::Mutate(ManaCost::default())),
        want("engine:mutate")
    );
    let n = Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Expr(Box::new(Expr::TimesMutated)),
    );
    assert_eq!(refusal(n), want("engine:times mutated"));
}

// --- Lowering seam (SEAM-LOW-1): CR 702.84a, 702.33g.

#[test]
fn unearth_compiles_and_kicked_only_targets_refuse_by_name() {
    // CEN-4c built unearth (`gx_compile::cycling::unearth`, tests/unearth.rs).
    assert_eq!(kw(Keyword::Unearth(ManaCost::default())), None);
    let body = Body {
        targets: vec![Target {
            kind: TargetKind::KickedOnly(TargetBase::Any),
            filter: Filter::Any,
            players: Default::default(),
        }],
        effects: vec![Effect::Damage {
            to: Recipient::Target(0),
            amount: Value::Fixed(1),
        }],
        ..Default::default()
    };
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(body)],
        ..Card::default()
    };
    // CHUNK-low-kick builds the slot: read outside a kicked branch it refuses.
    assert_eq!(
        layout::compile(&card, &Subtypes::default()).err(),
        want("compile:kicked target outside kick")
    );
}

// --- Event subject (SK-E1): CR 603.2, 608.2h.

#[test]
fn the_event_subject_refuses_by_name() {
    assert_eq!(
        refusal(Effect::Tap(ObjSet::One(ObjRef::EventSubject))),
        want("engine:event subject")
    );
}

// --- Enchant filter (D-FILT-1): CR 702.5a, 303.4a.

#[test]
fn an_enchant_filter_compiles_to_the_aura_target_and_the_served_filter() {
    let card = |abilities| Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Aura".into()],
        abilities,
        ..Card::default()
    };
    let tapped = card(vec![Ability::Keyword(Keyword::EnchantWhere(Box::new(
        Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Tapped]),
    )))]);
    let row = layout::compile(&tapped, &Subtypes::default()).unwrap();
    // CR 303.4a: the spell's one target is the filter; 702.5a: the same one is served.
    assert_eq!(row.targets.len(), 1);
    let served = row.enchant_filter.as_ref().unwrap();
    assert_eq!(&row.targets[0].filter, served);
    assert_eq!(row.mech.attach, gx_compile::mech::attach::AURA);
    // A restriction that is not an Aura's refuses by name.
    let mut not_aura = tapped;
    not_aura.subtypes.clear();
    assert_eq!(
        layout::compile(&not_aura, &Subtypes::default()).err(),
        want("engine:enchant filter")
    );
    // A filter reading the Aura's own source refuses by name.
    let own = card(vec![Ability::Keyword(Keyword::EnchantWhere(Box::new(
        Filter::SameObject(ObjRef::Source),
    )))]);
    assert!(layout::compile(&own, &Subtypes::default()).is_err());
}
