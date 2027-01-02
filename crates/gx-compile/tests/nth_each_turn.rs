//! A triggered ability's "the Nth time this turn" row (`TriggerEvent::
//! NthEachTurn`, CR 603.2): the inner event's row plus a trigger-time tally
//! condition (`gx_prog::spell::cond::TALLY_NTH`), and the shapes the engine
//! cannot count — life gained a second or later time in a turn (`engine:nth
//! life gain`) and an event whose occurrences it does not count
//! (`engine:nth each turn`).
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{On, cond, seat, tally, this};

/// "You gain 1 life."
fn you_gain_one() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

fn row_of(event: TriggerEvent) -> Result<gx_compile::layout::TriggerRow, String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event,
            body: you_gain_one(),
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|r| r.triggers[0].clone())
}

/// "Whenever you draw your second card each turn": the draw row, its seat
/// "you", and the tally condition counting the seat's second draw.
#[test]
fn a_second_draw_each_turn_compiles_to_the_draw_row_and_its_count() {
    let row = row_of(TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::Draws(PlayerSet::One(PlayerRef::You))),
        2,
    ))
    .expect("the trigger compiles");
    assert_eq!(row.on, On::Draw);
    assert_eq!(row.seat, seat::YOU);
    assert_eq!(row.cond.kind, cond::TALLY_NTH);
    assert_eq!(row.cond.tally_id(), Some(tally::DRAWS));
    assert_eq!(row.cond.value, 2);
}

/// "Whenever you create your second token each turn" (CR 111.2, 603.2): the
/// token-creation row with the tokens-created tally counting 2; a token of one
/// kind has no tally of its own and refuses.
#[test]
fn a_second_token_created_each_turn_compiles_to_the_tokens_tally() {
    use gx_ir::filter::Filter;
    let made = |objects, n| {
        row_of(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::CreatesToken {
                players: PlayerSet::One(PlayerRef::You),
                objects,
            }),
            n,
        ))
    };
    for n in [1, 2, 3] {
        let row = made(Filter::Any, n).expect("the trigger compiles");
        assert_eq!(row.on, On::CreatesToken);
        assert_eq!(row.seat, seat::YOU);
        assert_eq!(row.cond.kind, cond::TALLY_NTH);
        assert_eq!(row.cond.tally_id(), Some(tally::TOKENS_CREATED));
        assert_eq!(row.cond.value, i16::from(n));
    }
    let kind = Filter::Subtype("Blood".into());
    assert!(made(kind, 2).is_err());
}

/// "Whenever you gain life for the first time each turn": count one, on the
/// life tally, which counts points rather than events (CR 119.9).
#[test]
fn a_first_life_gain_each_turn_compiles_to_the_gain_row_and_its_count() {
    let row = row_of(TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::GainsLife(PlayerSet::One(PlayerRef::You))),
        1,
    ))
    .expect("the trigger compiles");
    assert_eq!(row.on, On::GainLife);
    assert_eq!(row.cond.kind, cond::TALLY_NTH);
    assert_eq!(row.cond.tally_id(), Some(tally::LIFE_GAINED));
    assert_eq!(row.cond.value, 1);
}

/// "Whenever you cast your second spell each turn" and "whenever a player casts
/// their second spell each turn": the cast row with `tally::CASTS`; a
/// kind of spell counts a watch, as `CASTS` counts every cast spell (CR 603.2).
#[test]
fn a_second_cast_each_turn_compiles_to_the_cast_row_and_its_count() {
    use gx_ir::filter::Filter;
    let you = row_of(TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::Any,
        }),
        2,
    ))
    .expect("unfiltered cast nth compiles");
    assert_eq!(you.on, On::Cast);
    assert_eq!(you.seat, seat::YOU);
    assert_eq!(you.cond.kind, cond::TALLY_NTH);
    assert_eq!(you.cond.tally_id(), Some(tally::CASTS));
    assert_eq!(you.cond.value, 2);

    let all = row_of(TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::Cast {
            players: PlayerSet::All,
            spells: Filter::Any,
        }),
        2,
    ))
    .expect("any-player cast nth compiles");
    assert_eq!(all.on, On::Cast);
    assert_eq!(all.seat, seat::ANY);
    assert_eq!(all.cond.kind, cond::TALLY_NTH);
    assert_eq!(all.cond.tally_id(), Some(tally::CASTS));
    assert_eq!(all.cond.value, 2);

    // Another kind of spell is a watch of the row's own list (`edge::CAST`), never `CASTS`.
    let kind = row_of(TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::Type(CardType::Creature),
        }),
        2,
    ))
    .expect("a kind of spell compiles");
    assert_eq!(kind.cond.kind, cond::TALLY_NTH);
    assert_eq!(kind.cond.tally_id(), Some(tally::watch_local(0)));
    assert_eq!(kind.cond.value, 2);
    assert_eq!(kind.watches.len(), 1);
    assert_eq!(kind.watches[0].edge, tally::edge::CAST);
    // What the count cannot test as a spell is cast refuses by name.
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Cast {
                players: PlayerSet::One(PlayerRef::You),
                spells: Filter::SameObject(gx_ir::filter::ObjRef::Source),
            }),
            2,
        ))
        .err(),
        Some("engine:watched filter reads SameObject".to_owned())
    );
}

/// CR 119.9: the life tally counts points, so "the second time you gain life
/// this turn" is not the tally's `2`: the engine refuses it rather than fire
/// on the wrong event.
#[test]
fn a_second_life_gain_each_turn_refuses() {
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::GainsLife(PlayerSet::One(PlayerRef::You))),
            2,
        ))
        .err(),
        Some("engine:nth life gain".to_owned())
    );
}

/// CR 603.2: only the events whose occurrences the engine counts, one per
/// card or one per gain, carry a count past one.
#[test]
fn another_event_each_turn_refuses() {
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::LosesLife(PlayerSet::One(PlayerRef::You))),
            2,
        ))
        .err(),
        Some("engine:nth life loss".to_owned())
    );
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Draws(PlayerSet::One(PlayerRef::You))),
            0,
        ))
        .err(),
        Some("engine:nth each turn".to_owned())
    );
}

/// CR 603.2h: "whenever another creature dies, ... This ability triggers only
/// once each turn" is the plain dies row plus the once-each-turn mark, with no
/// tally condition; a row without the limit has no mark.
#[test]
fn a_once_each_turn_trigger_carries_the_mark() {
    let dies = || TriggerEvent::ZoneChange {
        from: Some(gx_ir::filter::Zone::Battlefield),
        to: gx_ir::filter::Zone::Graveyard,
        objects: gx_ir::filter::Filter::Type(CardType::Creature),
    };
    let row = row_of(TriggerEvent::NthEachTurn(Box::new(dies()), 1)).expect("compiles");
    assert_eq!(row.on, On::Die);
    assert_eq!(row.this & this::ONCE_EACH_TURN, this::ONCE_EACH_TURN);
    assert_eq!(row.cond.kind, cond::NONE);
    let plain = row_of(dies()).expect("compiles");
    assert_eq!(plain.this & this::ONCE_EACH_TURN, 0);
}

/// CR 603.2h: "whenever you gain life, ... This ability triggers only once
/// each turn" and its draw twin are the plain gain and draw rows plus the
/// once-each-turn mark, never the "first time each turn" tally: a permanent
/// that arrives after its controller gained life or drew that turn still
/// triggers once.
#[test]
fn a_once_each_turn_life_gain_or_draw_is_the_mark_not_the_tally() {
    let you = || PlayerSet::One(PlayerRef::You);
    for (ev, on) in [
        (TriggerEvent::GainsLife(you()), On::GainLife),
        (TriggerEvent::Draws(you()), On::Draw),
    ] {
        let row = row_of(TriggerEvent::OnceEachTurn(Box::new(ev))).expect("compiles");
        assert_eq!(row.on, on);
        assert_eq!(row.this & this::ONCE_EACH_TURN, this::ONCE_EACH_TURN);
        assert_eq!(row.cond.kind, cond::NONE, "no tally for {on:?}");
    }
}

/// The two compiled cards with "triggers only once each turn" on a life gain
/// or a draw (Oracle ids below) lower to the limit and compile to the mark,
/// with no "first time each turn" tally (CR 603.2h).
#[test]
fn the_compiled_once_each_turn_gain_and_draw_cards_carry_the_mark() {
    use gx_front::census::Schema;
    use gx_front::{lower, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("nth_each_turn: SKIP: {}", ogram::ABSENT);
        return;
    };
    const IDS: [&str; 2] = [
        "b7040175-7411-43a8-9b46-dba1d7c2135d",
        "75810ce7-328c-4512-8e36-fd3badbd3997",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let st = Subtypes::default();
    let mut seen = 0;
    rel.faces(|f, _| {
        if !IDS.contains(&f.oracle_id.as_str()) {
            return;
        }
        seen += 1;
        let card = lower::judge(&schema, f)
            .unwrap_or_else(|r| panic!("{} refuses: {r:?}", f.oracle_id))
            .card;
        let r = layout::compile(&card, &st).unwrap_or_else(|e| panic!("{}: {e}", f.oracle_id));
        let rows: Vec<_> = r
            .triggers
            .iter()
            .filter(|t| matches!(t.on, On::GainLife | On::Draw))
            .collect();
        assert!(!rows.is_empty(), "{}: a gain or draw row", f.oracle_id);
        for t in rows {
            assert_eq!(
                t.this & this::ONCE_EACH_TURN,
                this::ONCE_EACH_TURN,
                "{}",
                f.oracle_id
            );
            assert_eq!(t.cond.kind, cond::NONE, "{}: no tally", f.oracle_id);
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 2, "both cards are in the release");
}

/// `Attacks(this)` as the release writes "this creature attacks".
fn attacks_self() -> TriggerEvent {
    TriggerEvent::Attacks(gx_ir::filter::Filter::SameObject(gx_ir::filter::ObjRef::Source))
}

/// The row of a card whose one trigger is `event` with body `body`.
fn row_with(event: TriggerEvent, body: Body) -> Result<gx_compile::layout::TriggerRow, String> {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered { event, body }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|r| r.triggers[0].clone())
}

/// CR 603.2, 508.1, 508.4, 603.2h: "whenever this creature attacks for the
/// first time each turn" is the attack row with the count of the object's own
/// declared attacks equal to one (`cond::OBJ_TURN_NTH` on the link id), never
/// the once-each-turn mark: an attack before the source arrived still counts.
#[test]
fn a_first_attack_each_turn_counts_the_objects_own_attacks() {
    let row = row_of(TriggerEvent::NthEachTurn(Box::new(attacks_self()), 1)).expect("compiles");
    assert_eq!(row.on, On::Attacks);
    assert_eq!(row.cond.kind, cond::OBJ_TURN_NTH);
    assert_eq!(row.cond.link_id(), Some(gx_prog::spell::ATTACKS_TURN));
    assert_eq!(row.cond.tally_id(), None);
    assert_eq!(row.cond.value, 1);
    assert_eq!(row.this & this::ONCE_EACH_TURN, 0);
    // The other form, "this triggers only once each turn", keeps its mark.
    let once = row_of(TriggerEvent::OnceEachTurn(Box::new(attacks_self()))).expect("compiles");
    assert_eq!(once.this & this::ONCE_EACH_TURN, this::ONCE_EACH_TURN);
    assert_eq!(once.cond.kind, cond::NONE);
}

/// CR 603.2, 603.4, 702.105a: with the attacked player's most life as the
/// body's intervening "if", the row is both tests, the attack count and the
/// defender's life, tested when the attack is declared; the routine tests
/// the second again as it resolves.
#[test]
fn a_first_attack_at_the_leader_is_two_members() {
    use gx_ir::flow::Cond;
    let body = Body {
        effects: vec![
            Effect::Intervening(Cond::DefenderHasMostLife),
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
        ],
        ..Body::default()
    };
    let row = row_with(TriggerEvent::NthEachTurn(Box::new(attacks_self()), 1), body.clone())
        .expect("compiles");
    assert_eq!(row.cond.kind, cond::ALL_OF);
    let [count, leader] = row.members;
    assert_eq!(count.kind, cond::OBJ_TURN_NTH);
    assert_eq!(count.link_id(), Some(gx_prog::spell::ATTACKS_TURN));
    assert_eq!(leader.kind, cond::DEFENDER_MOST_LIFE);
    assert!(!row.ops.is_empty(), "the routine re-tests the condition");
    // Dethrone's own event-time test stays one condition.
    let at_event = Body {
        effects: vec![
            Effect::Intervening(Cond::OnEvent(Box::new(Cond::DefenderHasMostLife))),
            body.effects[1].clone(),
        ],
        ..Body::default()
    };
    let row = row_with(attacks_self(), at_event).expect("compiles");
    assert_eq!(row.cond.kind, cond::DEFENDER_MOST_LIFE);
}

/// A second attack of the turn, or another creature's attack, has no count.
#[test]
fn a_second_attack_each_turn_refuses() {
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(Box::new(attacks_self()), 2)).err(),
        Some("engine:nth each turn".to_owned())
    );
}

/// CR 601.2i, 205.2a: "the first noncreature spell" and "the first instant or
/// sorcery" each read their own seat tally; any other kind a watch.
#[test]
fn a_first_noncreature_spell_reads_its_own_tally() {
    use gx_ir::filter::Filter;
    let cast = |spells: Filter, players: PlayerSet| {
        row_of(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::Cast { players, spells }),
            1,
        ))
    };
    let not_creature = Filter::Not(Box::new(Filter::Type(CardType::Creature)));
    let row = cast(not_creature, PlayerSet::Opponents(PlayerRef::You)).expect("compiles");
    assert_eq!(row.on, On::Cast);
    assert_eq!(row.cond.tally_id(), Some(tally::NONCREATURE_SPELLS_CAST));
    assert_eq!(row.cond.value, 1);
    let spells = Filter::AnyOf(vec![
        Filter::Type(CardType::Instant),
        Filter::Type(CardType::Sorcery),
    ]);
    let row = cast(spells, PlayerSet::All).expect("compiles");
    assert_eq!(row.cond.tally_id(), Some(tally::INSTANT_SORCERY_SPELLS_CAST));
    let row = cast(Filter::Type(CardType::Enchantment), PlayerSet::All).expect("compiles");
    assert_eq!(row.cond.tally_id(), Some(tally::watch_local(0)));
}

/// CR 121.2: an opponent's second draw counts the drawing seat's tally (the
/// row's seat is "an opponent").
#[test]
fn an_opponents_second_draw_compiles() {
    let opp = PlayerSet::Opponents(PlayerRef::You);
    let row = row_of(TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::Draws(opp)),
        2,
    ))
    .expect("compiles");
    assert_eq!(row.seat, seat::OPPONENT);
    assert_eq!(row.cond.tally_id(), Some(tally::DRAWS));
}

/// The real cards with "the Nth time each turn" on another player's draw, a
/// noncreature spell and a first loss of life (Oracle ids below) lower and
/// compile (a card of a prepare layout stays refused by that layout, not
/// by the count), the card of enchantment spells with a watch (CR 603.2, 121.2, 601.2i, 119.3).
#[test]
fn the_real_nth_event_cards_compile_and_the_refused_one_stays_refused() {
    use gx_front::census::Schema;
    use gx_front::{lower, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("nth_each_turn: SKIP: {}", ogram::ABSENT);
        return;
    };
    const OK: [&str; 14] = [
        "12712419-a2a9-483d-a65a-2b727ae404ae",
        "a984db23-40ea-428d-829f-e944267280f8",
        "df7abfb0-21df-4359-be81-0f3c09e1425e",
        "27c366cf-00d7-47d4-9577-736bfc4a3b81",
        "c5a1516a-5e01-48c5-88c7-2178f4b2ad24",
        "c01aeaa5-1d3b-4493-9575-30175dcd780d",
        "fe00278d-4385-4e3f-919c-12a794fd86f5",
        "6d3469dd-d39e-463b-9b41-2f6215a41feb",
        "89931cf0-f20b-49b5-88c6-2a92aee8c50c",
        "9b0abb58-4e2c-45dc-99b1-61a4cb79354b",
        "5401439c-4068-4490-8d53-8ffd0026dd7d",
        "be3dd4f6-794d-4bce-b71e-4b3477d5d388",
        // One count for all players (CR 603.2).
        "7b175a33-a05c-49fa-802a-36f7013c892a",
        "d83bb32d-f409-421a-9d93-bd7ea3240b47",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let st = Subtypes::default();
    let (mut ok, mut compiled) = (0, 0);
    rel.faces(|f, _| {
        let id = f.oracle_id.as_str();
        if OK.contains(&id) {
            ok += 1;
            // A prepare or a modal layout refuses by its own layout, never by
            // the count.
            match lower::judge(&schema, f) {
                Ok(l) => {
                    layout::compile(&l.card, &st).unwrap_or_else(|e| panic!("{id}: {e}"));
                    compiled += 1;
                }
                Err(r) => assert!(r.iter().all(|k| k.starts_with("Layout::")), "{id}: {r:?}"),
            }
        }
    })
    .expect("faces decode");
    assert!(ok >= OK.len(), "every card is in the release");
    assert!(compiled >= 11, "{compiled} of {} compile", OK.len());
}

/// CR 119.3, 603.2: a first loss of life counts the life-lost tally of the
/// event's player, never the once-each-turn mark; a second loss has no count.
#[test]
fn a_first_life_loss_compiles_to_the_loss_tally_and_a_second_refuses() {
    let opp = PlayerSet::Opponents(PlayerRef::You);
    let row = row_of(TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::LosesLife(opp)),
        1,
    ))
    .expect("compiles");
    assert_eq!(row.on, On::LoseLife);
    assert_eq!(row.this & this::ONCE_EACH_TURN, 0);
    assert_eq!(row.cond.tally_id(), Some(tally::LIFE_LOST));
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::LosesLife(opp)),
            2,
        ))
        .err(),
        Some("engine:nth life loss".to_owned())
    );
}

/// CR 102.1, 119.3: a first loss of life whose body leads with "the event's
/// player is the active player" carries the event-turn flag on the tally id.
#[test]
fn a_first_loss_in_their_turn_carries_the_event_turn_flag() {
    use gx_ir::flow::Cond;
    let event = TriggerEvent::NthEachTurn(
        Box::new(TriggerEvent::LosesLife(PlayerSet::Opponents(PlayerRef::You))),
        1,
    );
    let mut body = you_gain_one();
    body.effects.insert(
        0,
        Effect::Intervening(Cond::OnEvent(Box::new(Cond::ActivePlayerIs(
            PlayerRef::EventSubject,
        )))),
    );
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered { event, body }],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles").triggers[0].clone();
    assert_eq!(row.cond.kind, cond::TALLY_NTH);
    assert_eq!(
        row.cond.tally_id(),
        Some(tally::LIFE_LOST | tally::EVENT_TURN)
    );
}

/// The rows of one printed "or" trigger with "only once each turn" share one
/// limit (CR 603.2h, 603.2c): each row after the first says it has the limit of
/// the row before it. Another body, a plain row between them, or a first row
/// does not.
#[test]
fn the_rows_of_one_limited_or_trigger_share_the_limit() {
    let once = |ev: TriggerEvent, body: Body| Ability::Triggered {
        event: TriggerEvent::OnceEachTurn(Box::new(ev)),
        body,
    };
    let gain = TriggerEvent::GainsLife(PlayerSet::One(PlayerRef::You));
    let draw = TriggerEvent::Draws(PlayerSet::One(PlayerRef::You));
    let mut other = you_gain_one();
    other.effects.push(Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Fixed(2),
    ));
    let flags = |abilities: Vec<Ability>| -> Vec<bool> {
        let card = Card {
            types: vec![CardType::Enchantment],
            abilities,
            ..Card::default()
        };
        let r = layout::compile(&card, &Subtypes::default()).expect("compiles");
        r.triggers.iter().map(|t| t.once_with_prev).collect()
    };
    let plain = Ability::Triggered {
        event: gain.clone(),
        body: you_gain_one(),
    };
    assert_eq!(
        flags(vec![
            once(gain.clone(), you_gain_one()),
            once(draw.clone(), you_gain_one()),
            once(gain.clone(), other.clone()),
        ]),
        [false, true, false]
    );
    assert_eq!(
        flags(vec![
            once(gain.clone(), you_gain_one()),
            plain,
            once(draw, you_gain_one()),
        ]),
        [false, false, false]
    );
}

/// "Whenever you cast your first spell during each opponent's turn" (CR 603.2, 102.1) asks two
/// things of one event: the count, and whose turn it is. "Each spell other than your first" is the
/// count from the second on, and only spells are counted that way.
#[test]
fn a_count_beside_whose_turn_it_is_and_a_count_from_the_second_on() {
    use gx_ir::filter::Filter;
    use gx_ir::flow::Cond;
    use gx_prog::filter::cmp;
    let you = PlayerSet::One(PlayerRef::You);
    let cast_of = |spells| {
        Box::new(TriggerEvent::Cast {
            players: you,
            spells,
        })
    };
    let cast = || cast_of(Filter::Any);
    let mut body = you_gain_one();
    let theirs = Cond::Not(Box::new(Cond::ActivePlayerIs(PlayerRef::You)));
    let when = Effect::Intervening(Cond::OnEvent(Box::new(theirs)));
    body.effects.insert(0, when);
    let row = row_with(TriggerEvent::NthEachTurn(cast(), 1), body.clone()).expect("compiles");
    assert_eq!(row.cond.kind, cond::ALL_OF);
    let [count, turn] = row.members;
    assert_eq!((count.kind, count.cmp, count.value), (cond::TALLY_NTH, cmp::EQ, 1));
    assert_eq!((turn.kind, turn.value), (cond::ACTIVE, 0));
    // A kind of spell is a watch of the row's list, named in the member.
    let instant = cast_of(Filter::Type(CardType::Instant));
    let row = row_with(TriggerEvent::NthEachTurn(instant, 1), body).expect("compiles");
    assert_eq!(row.members[0].tally_id(), Some(tally::watch_local(0)));
    assert_eq!(row.watches.len(), 1);

    // CR 603.2: "of a turn" is the sum of every seat's row.
    let of_turn = row_of(TriggerEvent::NthOfTurn(cast(), 2)).expect("compiles");
    let each = row_of(TriggerEvent::NthEachTurn(cast(), 2)).expect("compiles");
    let id = each.cond.tally_id().expect("a tally row");
    assert_eq!(of_turn.cond.tally_id(), Some(id | gx_prog::spell::tally::EVERY_SEAT));
    let drawn = TriggerEvent::NthOfTurn(Box::new(TriggerEvent::Draws(you)), 2);
    assert_eq!(row_of(drawn).err().as_deref(), Some("engine:nth of a turn"));
    let later = row_of(TriggerEvent::FromNthEachTurn(cast(), 2)).expect("compiles");
    assert_eq!(later.cond.kind, cond::TALLY_NTH);
    assert_eq!((later.cond.cmp, later.cond.value), (cmp::GE, 2));
    let draws = TriggerEvent::FromNthEachTurn(Box::new(TriggerEvent::Draws(you)), 2);
    assert_eq!(row_of(draws).err().as_deref(), Some("engine:nth each turn and later"));
}

/// CR 603.2, 603.2c, 404.1, 701.9a: the first time each turn of "one or more" cards discarded or put
/// into your graveyard is a count of batches, never the once-each-turn mark; the watch leaves out what
/// its edge says already (whose graveyard, no token). Another player's graveyard refuses.
#[test]
fn a_first_batch_each_turn_counts_batches() {
    use gx_ir::filter::{Filter, Relation, Zone};
    let first = |ev| TriggerEvent::NthEachTurn(Box::new(TriggerEvent::Batch(Box::new(ev))), 1);
    let discards = TriggerEvent::Discarded {
        players: PlayerSet::One(PlayerRef::You),
        cards: Filter::Any,
        cycled: false, by_player: false,
    };
    let yard = |whose| TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Graveyard,
        objects: Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Owner(whose),
            Filter::Not(Box::new(Filter::Token)),
        ]),
    };
    for (ev, edge) in [
        (discards, tally::edge::DISCARDED),
        (yard(Relation::You), tally::edge::PUT_INTO_GRAVEYARD),
    ] {
        let row = row_of(first(ev)).expect("compiles");
        assert_eq!(row.this & this::ONCE_EACH_TURN, 0);
        assert_eq!((row.cond.kind, row.cond.value), (cond::TALLY_NTH, 1));
        assert_eq!(row.cond.tally_id(), Some(tally::watch_local(0)));
        assert_eq!(row.watches.len(), 1);
        assert!(row.watches[0].batches && row.watches[0].edge == edge);
    }
    assert_eq!(
        row_of(first(yard(Relation::Opponent))).err().as_deref(),
        Some("engine:first time each turn of a batch")
    );
}

/// CR 603.2, 122.6: "for the first time each turn" of counters put on a permanent asks for no earlier note of
/// that kind of counter on it, and has no once-each-turn mark. Who puts them and other kinds are refused.
#[test]
fn the_first_counters_on_a_permanent_compile_to_what_is_noted_on_it() {
    use gx_ir::effect::Counter;
    use gx_ir::filter::Filter;
    use gx_prog::spell::{DONE_THIS_TURN, GOT_CHARGE, GOT_COUNTER, GOT_PLUS_ONE};
    let first = |counter, by| {
        let ev = TriggerEvent::CountersPut {
            objects: Filter::Any,
            counter,
            by,
        };
        row_of(TriggerEvent::NthEachTurn(Box::new(ev), 1))
    };
    for (counter, bit) in [
        (None, GOT_COUNTER),
        (Some(Counter::PlusOne), GOT_PLUS_ONE),
        (Some(Counter::Charge), GOT_CHARGE),
    ] {
        let row = first(counter, None).expect("compiles");
        assert_eq!(row.this & (this::ONCE_EACH_TURN | this::BATCH), 0, "{counter:?}");
        assert_eq!(row.cond.link_id(), Some(DONE_THIS_TURN));
        assert_eq!(row.cond.value, bit as i16);
    }
    let err = |r: Result<_, String>| r.map(|_| ()).expect_err("refused");
    let you = Some(PlayerSet::One(PlayerRef::You));
    assert_eq!(err(first(None, you)), "engine:first counters of a player");
    let minus = first(Some(Counter::MinusOne), None);
    assert_eq!(err(minus), "engine:first counters of another kind");
}

/// "You may cast the first creature spell you cast each turn as though it had flash" is the rule for creature
/// spells while its controller has cast none this turn (CR 601.3e); the second one refuses by name.
#[test]
fn flash_for_the_first_spell_is_a_rule_under_a_count() {
    use gx_ir::change::Change;
    use gx_ir::filter::Filter;
    use gx_ir::statics::{Scope, StaticAbility};
    use gx_prog::player_rule::{gate, kind};
    let face = |n: u8| {
        let first = Filter::NthCast(Box::new(Filter::Type(CardType::Creature)), n);
        let rule = StaticAbility {
            scope: Scope::Players(PlayerSet::One(PlayerRef::You)),
            changes: vec![Change::FlashFor(Box::new(first))],
            cond: None,
        };
        let card = Card {
            types: vec![CardType::Enchantment],
            abilities: vec![Ability::Static(rule)],
            ..Card::default()
        };
        layout::compile(&card, &Subtypes::default())
    };
    let row = face(1).expect("compiles");
    let [r] = row.player_rules.as_slice() else {
        panic!("one rule");
    };
    assert_eq!((r.what(), gate::index(r.n)), (kind::FLASH_FOR, Some(0)));
    let (c, _) = row.repl_conds[0];
    assert_eq!((c.kind, c.value), (cond::TURN_HISTORY, 0));
    assert_eq!(c.tally_id(), Some(tally::watch_local(0)));
    assert_eq!(row.cost_mods.watches.len(), 1);
    assert_eq!(face(2).err().as_deref(), Some("engine:nth spell cast"));
}
