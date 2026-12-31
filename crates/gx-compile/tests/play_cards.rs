//! Compiling `Effect::PlayCards` (CR 608.2g, 608.2d, 118.9): fills `s0` from
//! the plain zone set and emits `CAST s0, #flags, #65535` with `ONE` (one
//! card, its caster's choice among the candidates). A `May` of the one step is
//! `ONE | MAY`, the pick list with none on it the only question (CR 608.2d);
//! the plain step has no `MAY`.

gx_alloc::install!();

use gx_compile::effects::{
    CAST_BY, CAST_EXILE_FILTER, CAST_FACE_FILTER, CAST_FREE, CAST_INSTANT_FACE, CAST_INTO_EXILE,
    CAST_MAY, CAST_ONE,
};
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::play::PlayCards;
use gx_ir::value::{Cmp, Value};
use gx_prog::op::{Arg, Instr, Opcode};

fn sorcery_with(effect: Effect) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![effect],
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn hand_mv5() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(vec![
            Filter::Card,
            Filter::Compare(Prop::ManaValue, Cmp::Le, Value::Fixed(5)),
        ]),
    }
}

#[test]
fn free_play_cards_compiles_to_set_fill_and_cast_free_one() {
    let card = sorcery_with(Effect::May(vec![Effect::PlayCards(Box::new(PlayCards {
        copies: None,
        by: PlayerRef::You,
        set: hand_mv5(),
        free: true,
        instead: None,
        count: 1,
        into_exile: None,
        plays: false,
        any_mana_type: false,
        spell_filter: None,
    }))]));
    let row = layout::compile(&card, &Subtypes::default()).expect("PlayCards compiles");
    let ops: Vec<Instr> = row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .collect();
    assert!(
        !ops.iter().any(|i| i.op == Opcode::ChooseMay),
        "no yes or no before the pick list"
    );
    assert!(ops.iter().any(|i| i.op == Opcode::SetOp));
    assert!(ops.iter().any(|i| i.op == Opcode::ForEachObj));
    assert!(ops.iter().any(|i| i.op == Opcode::SetAdd));
    let casts: Vec<&Instr> = ops.iter().filter(|i| i.op == Opcode::Cast).collect();
    assert_eq!(casts.len(), 1, "one CAST op: {ops:?}");
    assert_eq!(casts[0].args[0], Arg::Imm(0), "set s0");
    assert_eq!(
        casts[0].args[1],
        Arg::Imm(CAST_FREE | CAST_ONE | CAST_MAY),
        "FREE, ONE and MAY"
    );
    // CR 601.3e: the number is asked of the face being cast.
    assert_eq!(casts[0].args[2], Arg::Imm(5), "the mana value is the cap");
    assert!(
        row.regs >= 0x10,
        "at least one set register: {:#x}",
        row.regs
    );
}

#[test]
fn paid_play_cards_clears_free_flag() {
    let card = sorcery_with(Effect::PlayCards(Box::new(PlayCards {
        copies: None,
        by: PlayerRef::You,
        set: hand_mv5(),
        free: false,
        instead: None,
        count: 1,
        into_exile: None,
        plays: false,
        any_mana_type: false,
        spell_filter: None,
    })));
    let row = layout::compile(&card, &Subtypes::default()).expect("paid PlayCards compiles");
    let cast = row
        .ops
        .iter()
        .filter_map(|o| Instr::decode(*o).ok())
        .find(|i| i.op == Opcode::Cast)
        .expect("CAST op");
    assert_eq!(cast.args[1], Arg::Imm(CAST_ONE), "ONE only, no FREE");
}

/// CR 118.9: a cost that the effect names has the operand which else holds a mana value cap, so both refuse.
#[test]
fn a_named_cost_beside_a_mana_value_cap_refuses() {
    let card = sorcery_with(Effect::PlayCards(Box::new(PlayCards {
        copies: None,
        by: PlayerRef::You,
        set: hand_mv5(),
        free: false,
        instead: Some(gx_ir::change::GivenCost::LifeOfManaValue),
        any_mana_type: false,
        spell_filter: None,
        count: 1,
        into_exile: None,
        plays: false,
    })));
    assert_eq!(
        layout::compile(&card, &Subtypes::default()).err().as_deref(),
        Some("engine:play cards for another cost")
    );
}

#[test]
fn refuses_a_count_past_four_and_a_set_of_no_zone() {
    let bad_count = sorcery_with(Effect::PlayCards(Box::new(PlayCards {
        copies: None,
        by: PlayerRef::You,
        set: hand_mv5(),
        free: true,
        instead: None,
        count: 5,
        into_exile: None,
        plays: false,
        any_mana_type: false,
        spell_filter: None,
    })));
    assert_eq!(
        layout::compile(&bad_count, &Subtypes::default())
            .err()
            .as_deref(),
        Some("engine:play cards count")
    );

    // Cards of a zone or one card the text names; what the source is attached to is neither.
    let bad_set = sorcery_with(Effect::PlayCards(Box::new(PlayCards {
        copies: None,
        by: PlayerRef::You,
        set: ObjSet::One(ObjRef::AttachedToSource),
        free: true,
        instead: None,
        count: 1,
        into_exile: None,
        plays: false,
        any_mana_type: false,
        spell_filter: None,
    })));
    assert_eq!(
        layout::compile(&bad_set, &Subtypes::default())
            .err()
            .as_deref(),
        Some("engine:play cards set")
    );
}

/// The type asked for is that of the face being cast, not the card's (CR 601.3e, 712.8c).
#[test]
fn a_type_is_asked_of_the_face_being_cast() {
    use CardType::{Creature, Instant};
    let of = |filter: Filter| {
        let e = Effect::PlayCards(Box::new(PlayCards {
            set: ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter,
            },
            free: true,
            instead: None,
            count: 1,
            into_exile: None,
            plays: false,
        any_mana_type: false,
            copies: None,
            by: PlayerRef::You,
            spell_filter: None,
        }));
        let row = layout::compile(&sorcery_with(e), &Subtypes::default()).expect("compiles");
        let mut ops = row.ops.iter().filter_map(|o| Instr::decode(*o).ok());
        match ops.find(|i| i.op == Opcode::Cast).expect("CAST op").args[1] {
            Arg::Imm(flags) => flags & !(CAST_FREE | CAST_ONE),
            other => panic!("flags {other:?}"),
        }
    };
    let (instant, creature) = (Filter::Type(Instant), Filter::Type(Creature));
    let either = Filter::AnyOf(vec![instant.clone(), creature.clone()]);
    let beside = Filter::AllOf(vec![Filter::Zone(Zone::Hand), instant.clone()]);
    let not = Filter::Not(Box::new(creature));
    let not_land = Filter::Not(Box::new(Filter::Type(CardType::Land)));
    for (filter, flags) in [
        (either, CAST_FACE_FILTER),
        (not, CAST_FACE_FILTER),
        (beside, CAST_INSTANT_FACE),
        (instant, CAST_INSTANT_FACE),
        (not_land, 0),
    ] {
        assert_eq!(of(filter), flags);
    }
}

/// CR 608.2g: another player casts and is asked, named in the operand a cap would take, so the two
/// together are refused.
#[test]
fn another_player_casts_where_nothing_caps_the_spell() {
    let theirs = |filter, may: bool| {
        let set = ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::One(PlayerRef::ActivePlayer)),
            filter,
        };
        let play = PlayCards {
            copies: None,
            by: PlayerRef::ActivePlayer,
            set,
            free: true,
            instead: None,
            count: 1,
            into_exile: None,
            plays: false,
        any_mana_type: false,
            spell_filter: None,
        };
        let play = Effect::PlayCards(Box::new(play));
        let e = if may { Effect::May(vec![play]) } else { play };
        layout::compile(&sorcery_with(e), &Subtypes::default())
    };
    let row = theirs(Filter::Any, true).expect("compiles");
    let cast = row.ops.iter().filter_map(|o| Instr::decode(*o).ok());
    let cast = cast
        .into_iter()
        .find(|i| i.op == Opcode::Cast)
        .expect("CAST op");
    assert_eq!(
        cast.args[1],
        Arg::Imm(CAST_FREE | CAST_ONE | CAST_MAY | CAST_BY)
    );
    assert_eq!(cast.args[2], Arg::Ctx(gx_prog::op::Ctx::Active));
    let capped = theirs(Filter::Compare(Prop::ManaValue, Cmp::Le, Value::Fixed(5)), true);
    assert_eq!(capped.err().as_deref(), Some("engine:play cards actor"));
    // CR 118.3c: "they cast it if able".
    let forced = theirs(Filter::Any, false).err();
    assert_eq!(forced.as_deref(), Some("engine:forced cast of another player"));
}

/// CR 614.1a: "if an instant or sorcery spell cast this way" is a filter of its own, whose words stand behind
/// those of the filter of the face.
#[test]
fn a_cast_that_exiles_some_of_its_spells_has_two_filters() {
    let types = |all: &[CardType]| Filter::AnyOf(all.iter().map(|t| Filter::Type(*t)).collect());
    let some = [CardType::Instant, CardType::Sorcery];
    let play = |exiled: Filter| {
        let card = sorcery_with(Effect::PlayCards(Box::new(PlayCards {
            copies: None,
            by: PlayerRef::You,
            set: ObjSet::Zone {
                zone: Zone::Graveyard,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: types(&[CardType::Artifact, some[0], some[1]]),
            },
            free: true,
            instead: None,
            count: 1,
            plays: false,
        any_mana_type: false,
            into_exile: Some(exiled),
            spell_filter: None,
        })));
        let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
        let cast = (row.ops.iter())
            .filter_map(|o| Instr::decode(*o).ok())
            .find(|i| i.op == Opcode::Cast)
            .expect("CAST op");
        (row, cast)
    };
    let plain = CAST_FREE | CAST_ONE | CAST_FACE_FILTER | CAST_INTO_EXILE;
    assert_eq!(play(Filter::Any).1.args[1], Arg::Imm(plain));
    let (row, cast) = play(types(&some));
    assert_eq!(cast.args[1], Arg::Imm(plain | CAST_EXILE_FILTER));
    let Arg::Imm(at) = cast.args[2] else {
        panic!("a filter: {cast:?}");
    };
    let read = |at: usize| gx_prog::filter::Filter::decode(&row.words[at..]).expect("a filter");
    let face = read(usize::from(at));
    assert_eq!(face.n, 3, "an artifact, an instant or a sorcery");
    assert_eq!(read(usize::from(at) + face.words()).n, 2);
}
