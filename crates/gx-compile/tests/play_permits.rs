//! The three static play permissions (M1P-4) compile to player rules of the
//! face (CR 601.3, 118.9, 305.2, 401.5, 609.4b): the top of the library, a
//! free cast from the hand and a land plus a spell of each type from the
//! graveyard. Under an object scope they refuse as a player rule does.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes};
use gx_compile::layout::{self, Row};
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::change::Change;
use gx_front::ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_front::ir::statics::{Scope, StaticAbility};
use gx_prog::player_rule::{PlayerRule, kind, limited, permit};

/// An enchantment whose one static over `scope` makes `change`.
fn compile(scope: Scope, change: Change) -> Result<Row, String> {
    compile_all(scope, vec![change])
}

/// The same with several changes.
fn compile_all(scope: Scope, changes: Vec<Change>) -> Result<Row, String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Static(StaticAbility {
            scope,
            changes,
            cond: None,
        })],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

fn you() -> Scope {
    Scope::Players(PlayerSet::One(PlayerRef::You))
}

fn creature() -> Filter {
    Filter::Type(CardType::Creature)
}

fn prog(f: &Filter) -> gx_prog::filter::Filter {
    gx_compile::filter::compile(f, Site::Other, &Subtypes::default()).expect("filter compiles")
}

/// CR 601.3, 401.5, 609.4b: the look and any-mana bits ride in `n`.
#[test]
fn play_from_top_compiles_to_one_rule() {
    for (look, any, colour, bits) in [
        (true, true, false, permit::LOOK | permit::ANY_MANA),
        (true, false, false, permit::LOOK),
        (false, true, false, permit::ANY_MANA),
        (false, false, true, permit::ANY_COLOUR),
        (false, false, false, 0),
    ] {
        let row = compile(
            you(),
            Change::PlayFromTop {
                filter: Box::new(creature()),
                look,
                any_mana_type: any,
                any_colour: colour,
            },
        )
        .expect("compiles");
        assert_eq!(
            row.player_rules,
            vec![PlayerRule {
                kind: kind::PLAY_FROM_TOP,
                n: bits,
                filter: prog(&creature()),
            }]
        );
        assert!(row.statics.is_empty(), "no layer part");
    }
}

/// CR 611.2c: the granting permission is the top rule with the haste bit; any
/// other granted keyword refuses by name.
#[test]
fn a_granting_top_permission_compiles_with_the_haste_bit() {
    use gx_front::ir::keyword::Keyword;
    let grant = |k| Change::PlayFromTopGrant {
        filter: Box::new(creature()),
        look: true,
        any_mana_type: false,
        any_colour: false,
        grant: k,
    };
    let row = compile(you(), grant(Keyword::Haste)).expect("compiles");
    assert_eq!(
        row.player_rules,
        vec![PlayerRule {
            kind: kind::PLAY_FROM_TOP,
            n: permit::GRANT_HASTE | permit::LOOK,
            filter: prog(&creature()),
        }]
    );
    assert_eq!(
        compile(you(), grant(Keyword::Flying)).err(),
        Some("engine:play permission grants keyword".to_owned())
    );
}

/// CR 118.9, 601.3: the free cast keeps the spells it covers.
#[test]
fn cast_from_hand_free_compiles_to_one_rule() {
    let row = compile(you(), Change::CastFromHandFree(Box::new(Filter::Any))).expect("compiles");
    assert_eq!(
        row.player_rules,
        vec![PlayerRule {
            kind: kind::CAST_FROM_HAND_FREE,
            n: 0,
            filter: prog(&Filter::Any),
        }]
    );
}

/// CR 305.2, 601.3: one rule, no filter.
#[test]
fn play_from_graveyard_per_type_compiles_to_one_rule() {
    let row = compile(you(), Change::PlayFromGraveyardPerType).expect("compiles");
    assert_eq!(
        row.player_rules,
        vec![PlayerRule {
            kind: kind::PLAY_FROM_GRAVE_PER_TYPE,
            ..PlayerRule::NONE
        }]
    );
    assert!(kind::is_permit(kind::PLAY_FROM_GRAVE_PER_TYPE));
    assert!(!kind::is_permit(kind::FLASH_FOR));
}

/// CR 305.1, 305.2: one rule carrying the filter, a permit kind, no allowance.
#[test]
fn play_lands_from_graveyard_compiles_to_one_rule() {
    let f = Filter::Type(gx_front::ir::filter::CardType::Creature);
    let row = compile(you(), Change::PlayLandsFromGraveyard(Box::new(f.clone()))).expect("compiles");
    assert_eq!(
        row.player_rules,
        vec![PlayerRule {
            kind: kind::PLAY_LANDS_FROM_GRAVE,
            n: 0,
            filter: prog(&f),
        }]
    );
    assert!(kind::is_permit(kind::PLAY_LANDS_FROM_GRAVE));
}

/// CR 118.9, 601.3: one rule, its zone and terms in `n`, the filter in `filter`;
/// a zone the engine does not read refuses by name.
#[test]
fn play_limited_compiles_to_one_rule() {
    use gx_front::ir::filter::Zone;
    for (from, free, your_turn, lands, zone) in [
        (Zone::Graveyard, false, true, false, limited::GRAVE),
        (Zone::Graveyard, false, true, true, limited::GRAVE_LANDS),
        (Zone::Library, true, false, false, limited::TOP),
        (Zone::Hand, true, true, false, limited::HAND),
    ] {
        let row = compile(
            you(),
            Change::PlayLimited {
                from,
                filter: Box::new(creature()),
                free,
                your_turn,
                any_number: false,
                lands,
            },
        )
        .expect("compiles");
        assert_eq!(
            row.player_rules,
            vec![PlayerRule {
                kind: kind::PLAY_LIMITED,
                n: limited::bits(zone, free, your_turn),
                filter: prog(&creature()),
            }]
        );
        // The condition's bits stay free (CR 611.3a), and a land's use is no zone of its own.
        let n = row.player_rules[0].n;
        assert_eq!(gx_prog::player_rule::gate::index(n), None);
        assert_eq!(limited::lands(n), lands);
        assert_eq!(limited::zone(n), if lands { limited::GRAVE } else { zone });
    }
    assert!(kind::is_permit(kind::PLAY_LIMITED));
    let bad = compile(
        you(),
        Change::PlayLimited {
            from: Zone::Exile,
            filter: Box::new(creature()),
            free: false,
            your_turn: false,
            any_number: false,
            lands: false,
        },
    );
    assert_eq!(bad.err().as_deref(), Some("engine:play permission zone"));
}

/// A permission names its seat: under an object scope it refuses as a player
/// rule does, and another seat's permission has no reader either.
#[test]
fn a_permission_over_objects_or_other_seats_refuses() {
    for scope in [Scope::This, Scope::Players(PlayerSet::All)] {
        for change in [
            Change::PlayFromGraveyardPerType,
            Change::PlayLandsFromGraveyard(Box::new(Filter::Any)),
            Change::PlayLimited {
                from: gx_front::ir::filter::Zone::Graveyard,
                filter: Box::new(Filter::Any),
                free: false,
                your_turn: false,
                any_number: false,
                lands: false,
            },
            Change::CastFromHandFree(Box::new(Filter::Any)),
            Change::PlayFromTop {
                filter: Box::new(Filter::Any),
                look: true,
                any_mana_type: false,
                any_colour: false,
            },
        ] {
            assert_eq!(
                compile(scope.clone(), change).err(),
                Some("engine:player rule scope".to_owned()),
                "{scope:?}"
            );
        }
    }
}

/// A filter the engine cannot test refuses with its own reason.
#[test]
fn a_filter_refusal_passes_through() {
    let bad = Filter::SameObject(gx_front::ir::filter::ObjRef::EventDestination);
    let got = compile(you(), Change::CastFromHandFree(Box::new(bad)));
    assert_eq!(got.err(), Some("engine:filter same object atom".to_owned()));
}

/// CR 401.5, 402.3: one rule for revealed cards, its argument the players and the cards; a player set
/// it has no code for refuses.
#[test]
fn revealed_cards_compile_to_one_rule_for_each_subject() {
    use gx_prog::player_rule::{shown, whom};
    for (set, who) in [
        (PlayerSet::One(PlayerRef::You), whom::CONTROLLER),
        (PlayerSet::Opponents(PlayerRef::You), whom::OPPONENTS),
        (PlayerSet::All, whom::EACH),
    ] {
        let forms = [(false, false, 0), (true, false, shown::HAND), (false, true, shown::ALONE)];
        for (hand, alone, bit) in forms {
            let row = compile(Scope::Players(set), Change::PlayRevealed { hand, alone }).unwrap();
            let want = PlayerRule {
                kind: kind::SHOWN | who,
                n: bit,
                ..PlayerRule::NONE
            };
            assert_eq!(row.player_rules, [want]);
        }
    }
    let row = compile(you(), Change::LookFaceDown).unwrap();
    assert_eq!(row.player_rules.len(), 1);
    assert_eq!(row.player_rules[0].n, shown::FACE_DOWN | shown::ALONE);
    let odd = Scope::Players(PlayerSet::One(PlayerRef::ActivePlayer));
    assert_eq!(
        compile(odd, Change::PlayRevealed { hand: true, alone: false }).err(),
        Some("engine:revealed players".to_owned())
    );
}

/// CR 611.3a, 601.3: a permission under a condition names its place in the card's conditions in its top
/// bits; "during your turn" on a limited one is that rule's own bit; any other condition refuses.
#[test]
fn a_permission_under_a_condition_compiles_with_its_row() {
    use gx_front::ir::statics::StaticCond;
    use gx_prog::player_rule::gate;
    let from_top = || Change::PlayFromTop {
        filter: Box::new(creature()),
        look: false,
        any_mana_type: false,
        any_colour: false,
    };
    let limited = || Change::PlayLimited {
        from: gx_front::ir::filter::Zone::Library,
        filter: Box::new(creature()),
        free: false,
        your_turn: false,
        any_number: false,
        lands: false,
    };
    let compile = |cond, change| {
        let card = Card {
            types: vec![CardType::Enchantment],
            abilities: vec![Ability::Static(StaticAbility {
                scope: you(),
                changes: vec![change],
                cond: Some(cond),
            })],
            ..Card::default()
        };
        layout::compile(&card, &Subtypes::default())
    };
    let attacked = StaticCond::SourceMatches(Box::new(Filter::AttackedThisTurn));
    let row = compile(attacked, from_top()).unwrap();
    assert_eq!(gate::index(row.player_rules[0].n), Some(0));
    assert_eq!(row.repl_conds.len(), 1);
    assert_eq!(row.repl_conds[0].0.kind, gx_prog::spell::cond::SOURCE);
    let row = compile(StaticCond::DuringYourTurn, limited()).unwrap();
    assert_eq!(row.player_rules[0].n, limited::TOP | limited::YOUR_TURN);
    assert!(row.repl_conds.is_empty());
    let got = compile(StaticCond::Monarch, from_top());
    assert_eq!(got.err(), Some("engine:player rule scope".to_owned()));
}

/// The cards in exile that pass `f`, any player's.
fn in_exile(f: Filter) -> Box<gx_front::ir::filter::ObjSet> {
    Box::new(gx_front::ir::filter::ObjSet::Zone {
        zone: gx_front::ir::filter::Zone::Exile,
        players: None,
        filter: f,
    })
}

fn from_exile(f: Filter) -> Change {
    Change::PlayFromExile {
        cards: in_exile(f),
        spells: Box::new(Filter::Any),
        lands: true,
        casts: true,
        any_mana_type: true,
        flash: false,
    }
}

/// CR 305.1, 601.3, 607.2a: the cards exiled with the permanent are a rule with no filter, those with a
/// counter a rule whose filter says so; the link beside another test, and every card in exile, refuse.
#[test]
fn a_permission_over_exile_compiles_to_one_rule() {
    use gx_prog::player_rule::from_exile as bit;
    let linked = Filter::ExiledWith { link: 0 };
    let row = compile(you(), from_exile(linked.clone())).unwrap();
    let want = PlayerRule {
        kind: kind::PLAY_FROM_EXILE,
        n: bit::LANDS | bit::CASTS | bit::ANY_MANA,
        ..PlayerRule::NONE
    };
    assert_eq!(row.player_rules, [want]);
    // CR 406.3: a look at them is a rule over the same cards.
    let row = compile(you(), Change::LookExiled(in_exile(linked.clone()))).unwrap();
    use gx_prog::player_rule::shown;
    let want = PlayerRule {
        kind: kind::SHOWN,
        n: shown::EXILED | shown::ALONE,
        ..PlayerRule::NONE
    };
    assert_eq!(row.player_rules, [want]);
    let counted = Filter::Counters {
        kind: gx_ir::effect::Counter::EachKind,
        cmp: gx_front::ir::value::Cmp::Gt,
        value: gx_front::ir::value::Value::Fixed(0),
    };
    let row = compile(you(), from_exile(counted)).unwrap();
    assert!(!row.player_rules[0].filter.is_any());
    assert_eq!(
        compile(you(), from_exile(Filter::Any)).err(),
        Some("engine:play permission cards".to_owned())
    );
    // CR 607.2a: a filter beside `ExiledWith` compiles with `EXILED_WITH` (requiring an exiling
    // instruction on the face).
    assert_eq!(
        compile(you(), from_exile(Filter::AllOf(vec![creature(), linked]))).err(),
        Some("engine:exiled with the source by no instruction of its face".to_owned())
    );
}

/// CR 601.3e: a permission to cast some spells from among exiled cards is a rule of its own kind. It plays no land, and a
/// set of cards that has no filter to join the spells to refuses, so that they are never dropped.
#[test]
fn a_permission_for_some_exiled_spells_is_a_rule_of_its_own_or_refuses() {
    use gx_front::ir::filter::ObjSet;
    let some = |cards: Box<ObjSet>, lands: bool| {
        compile(
            you(),
            Change::PlayFromExile {
                cards,
                spells: Box::new(creature()),
                lands,
                casts: true,
                any_mana_type: false,
                flash: false,
            },
        )
    };
    let counted = Filter::Counters {
        kind: gx_ir::effect::Counter::EachKind,
        cmp: gx_front::ir::value::Cmp::Gt,
        value: gx_front::ir::value::Value::Fixed(0),
    };
    let row = some(in_exile(counted.clone()), false).unwrap();
    assert_eq!(row.player_rules[0].kind, kind::CAST_EXILED);
    let refused = Some("engine:play permission cards".to_owned());
    assert_eq!(some(in_exile(counted.clone()), true).err(), refused);
    let union = ObjSet::Union(vec![*in_exile(counted)]);
    assert_eq!(some(Box::new(union), false).err(), refused);
}

/// CR 611.3a: "during your turn" is a bit of the rule, alone or beside conditions, which are rows.
#[test]
fn a_permission_over_exile_holds_in_its_players_turn_and_under_conditions() {
    use gx_front::ir::statics::StaticCond;
    use gx_prog::player_rule::{from_exile as bit, gate};
    let compile = |cond| {
        let card = Card {
            types: vec![CardType::Enchantment],
            abilities: vec![Ability::Static(StaticAbility {
                scope: you(),
                changes: vec![from_exile(Filter::ExiledWith { link: 0 })],
                cond: Some(cond),
            })],
            ..Card::default()
        };
        layout::compile(&card, &Subtypes::default())
    };
    let history = || StaticCond::TurnHistory(gx_front::ir::arith::History::Attacked, 1);
    for (cond, turn, rows) in [
        (StaticCond::DuringYourTurn, true, 0),
        (history(), false, 1),
        (StaticCond::All(vec![StaticCond::DuringYourTurn, history()]), true, 1),
    ] {
        let row = compile(cond).unwrap();
        let n = row.player_rules[0].n;
        assert_eq!(n & bit::YOUR_TURN != 0, turn);
        assert_eq!(row.repl_conds.len(), rows);
        assert_eq!(gate::index(n), (rows == 1).then_some(0));
    }
    // Two conditions are three rows, the first of which says that both must hold.
    let two = StaticCond::All(vec![history(), StaticCond::LifeAtLeast(3)]);
    let row = compile(two).unwrap();
    let head = row.repl_conds[0].0;
    assert_eq!((head.kind, head.value), (gx_prog::spell::cond::ALL_OF, 2));
    assert_eq!(row.repl_conds.len(), 3);
    assert_eq!(gate::index(row.player_rules[0].n), Some(0));
}

/// A rule given for a turn packs a kind below 16 (`gx-core::marks::turn_rule`), so an effect that makes
/// this permission refuses by name instead of giving another rule.
#[test]
fn an_effect_gives_no_permission_over_exile_for_a_turn() {
    const { assert!(kind::PLAY_FROM_EXILE > 15) };
    let got = compile(Scope::This, from_exile(Filter::ExiledWith { link: 0 }));
    assert_eq!(got.err(), Some("engine:player rule scope".to_owned()));
}

/// CR 601.3e: flash goes with the one permission of its face; beside another one it refuses.
#[test]
fn flash_goes_with_one_permission_of_its_face() {
    use gx_prog::player_rule::enters;
    let top = Change::PlayFromTop {
        filter: Box::new(creature()),
        look: false,
        any_mana_type: false,
        any_colour: false,
    };
    let flash = Change::CastEnters {
        tapped: false,
        finality: false,
        plus: false,
        exiled: false,
        heard: false,
        flash: true,
    };
    let row = compile_all(you(), vec![top.clone(), flash.clone()]).expect("compiles");
    let got: Vec<_> = row.player_rules.iter().map(|r| (r.kind, r.n)).collect();
    let want = [(kind::PLAY_FROM_TOP, 0), (kind::PLAY_LIMITED_ENTERS, enters::FLASH)];
    assert_eq!(got, want);
    let two = compile_all(you(), vec![top.clone(), flash, top]);
    let why = two.err().unwrap_or_default();
    assert_eq!(why, "engine:flash beside another play permission");
}

/// Life as a cost of `n`.
fn life(n: i32) -> gx_front::ir::change::GivenCost {
    use gx_front::ir::cost::{Cost, CostPart};
    let parts = vec![CostPart::PayLife(gx_front::ir::value::Value::Fixed(n))];
    gx_front::ir::change::GivenCost::Parts(Box::new(Cost { parts }))
}

/// CR 118.8, 118.9: the rules of a face that name a cost, and the records with those costs, stand in one order: the
/// engine finds the record of a rule by counting the rules before it (`cast::origin::ruled`).
#[test]
fn a_rule_that_names_a_cost_finds_its_record_by_its_place() {
    use gx_front::ir::filter::Zone;
    let permit = Change::PlayLimited {
        from: Zone::Library,
        filter: Box::new(creature()),
        free: false,
        your_turn: false,
        any_number: true,
        lands: false,
    };
    let cost = |added, n| Change::CastCost { cost: life(n), added };
    let instead = |n| Change::CostInstead {
        cost: life(n),
        spells: Box::new(creature()),
        once: false,
        your_turn: false,
        first: false,
    };
    let row = compile_all(you(), vec![instead(1), permit.clone(), cost(true, 2), instead(3)]).expect("compiles");
    let rules = row.player_rules.iter().filter(|r| gx_prog::player_rule::names_cost(r));
    let kinds: Vec<_> = rules.map(|r| r.kind).collect();
    assert_eq!(kinds, [kind::COST_INSTEAD, kind::PLAY_LIMITED_ENTERS, kind::COST_INSTEAD]);
    let given = row.casting.records.iter().filter(|c| c.given());
    let costs: Vec<_> = given.map(|c| (c.alt.n, c.added())).collect();
    assert_eq!(costs, [(1, false), (2, true), (3, false)]);
    let refused = |changes| compile_all(you(), changes).err().unwrap_or_default();
    // CR 118.9: which of two permissions a cost belongs to is not said by the face.
    let two = refused(vec![permit.clone(), cost(true, 2), permit]);
    assert_eq!(two, "engine:cost of a play permission");
}
