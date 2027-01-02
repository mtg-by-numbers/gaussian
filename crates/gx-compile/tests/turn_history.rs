//! "An opponent was dealt N or more damage this turn" compiles (M1P-5c; CR
//! 102.2, 120.3a, 500.4): `Cond::OpponentHistory` becomes a loop over the
//! controller's opponents reading each seat's damage tally (`GET_TALLY`) and
//! comparing it with the number, 1 when some opponent passes. A this-turn
//! tally over every seat ("a creature died this turn", CR 700.4), some opponent's
//! life loss and whose turn it is (CR 102.1) compile as branch reads and as
//! trigger rows (CR 603.2, 603.4); "attacked" keeps the raid lane's refusal by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{compile, trigger_cond};
use gx_ir::arith::{Expr, History, WatchEdge};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::cmp as gxcmp;
use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_prog::spell::{self, tally};

/// A body gaining 1 life when some opponent's tally `h` is at least 7.
fn body(h: History) -> Body {
    test(h, Cmp::Ge, 7)
}

/// The same body for the test `cmp` of the number `n`.
fn test(h: History, cmp: Cmp, n: i32) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: Cond::OpponentHistory(h, cmp, Value::Fixed(n)),
            then: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    }
}

/// CR 120.3a, 102.2, 800.4i: the damage tally of each opponent is read, one who left included.
#[test]
fn the_damage_history_reads_each_opponents_tally() {
    let c = compile(&body(History::DamageTaken), &Subtypes::default()).expect("compiles");
    // `GET_TALLY` (0x2D) of tally id 6, `DAMAGE_TAKEN`, inside the seat loop
    // `FOR_EACH_SEAT` (0x08) over every opponent there was (`seats::EVERY_OPPONENT`, `#2`).
    let at = |code: u16, b: Option<u8>, c6: bool| {
        c.ops
            .iter()
            .any(|o| o.code() == code && b.is_none_or(|b| o.b == b.into()) && (!c6 || o.c == 6))
    };
    assert!(at(0x2D, None, true), "{:?}", c.ops);
    assert!(at(0x08, Some(2), false), "{:?}", c.ops);
}

/// CR 800.4i: a loop over those who left too asks only for what a player did. "An opponent who lost no
/// life" is a player still in the game, so any other test than "at least one" refuses by name.
#[test]
fn a_count_of_those_who_did_not_refuses() {
    for (cmp, n) in [(Cmp::Eq, 0), (Cmp::Lt, 3), (Cmp::Ge, 0)] {
        let r = compile(&test(History::LifeLost, cmp, n), &Subtypes::default());
        assert_eq!(
            r.err().as_deref(),
            Some("engine:m1p history of those who did not"),
            "{cmp:?} {n}"
        );
    }
    compile(&test(History::LifeLost, Cmp::Ge, 1), &Subtypes::default()).expect("compiles");
}

/// "Attacked" is no tally: it keeps the raid lane's refusal by name.
#[test]
fn the_attacked_history_refuses_by_name() {
    let got = compile(&body(History::Attacked), &Subtypes::default()).err();
    assert_eq!(got.as_deref(), Some("engine:m1p raid not built"));
}

/// A body gaining 1 life when `cond` holds.
fn branch(cond: Cond) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond,
            then: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    }
}

/// A body whose leading intervening "if" is `cond`, then a gain of 1 life.
fn intervening(cond: Cond) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Intervening(cond),
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
        ],
        ..Default::default()
    }
}

/// "A creature died this turn": the died tally over the players `p`, at least one.
fn died(p: PlayerSet) -> Cond {
    let e = Expr::TurnHistory(p, History::CreaturesDied);
    Cond::Compare(Value::Expr(Box::new(e)), Cmp::Ge, Value::Fixed(1))
}

/// Whether some op is `GET_TALLY` (0x2D) with tally id `id`.
fn reads(c: &gx_compile::routine::Compiled, id: u16) -> bool {
    c.ops.iter().any(|o| o.code() == 0x2D && o.c == id)
}

/// CR 700.4, 800.4a: "a creature died this turn" reads every seat's died
/// tally (`EVERY_SEAT`), as a branch and as an intervening "if"'s row.
#[test]
fn a_death_this_turn_reads_every_seats_tally() {
    let st = Subtypes::default();
    let every = tally::CREATURES_DIED | tally::EVERY_SEAT;
    let c = compile(&branch(died(PlayerSet::All)), &st).expect("compiles");
    assert!(reads(&c, every), "{:?}", c.ops);
    let row = trigger_cond(&intervening(died(PlayerSet::All)), &st).expect("row");
    assert_eq!(row, spell::turn_history(every, gxcmp::GE, 1));
    // CR 404.1: the tally counts by owner: "creatures put into your graveyard".
    let one = compile(&branch(died(PlayerSet::One(PlayerRef::You))), &st).expect("compiles");
    assert!(reads(&one, tally::CREATURES_DIED), "{:?}", one.ops);
}

/// CR 700.4: "a creature died under your control this turn" reads the
/// controller's own controlled-death tally, as a branch and as a row.
#[test]
fn a_death_under_your_control_reads_the_controllers_tally() {
    let st = Subtypes::default();
    let e = Expr::TurnHistory(
        PlayerSet::One(PlayerRef::You),
        History::CreatureDiedControlled,
    );
    let k = Cond::Compare(Value::Expr(Box::new(e)), Cmp::Ge, Value::Fixed(1));
    let id = tally::CREATURE_DIED_CONTROLLED;
    let c = compile(&branch(k.clone()), &st).expect("compiles");
    assert!(reads(&c, id), "{:?}", c.ops);
    let row = trigger_cond(&intervening(k), &st).expect("row");
    assert_eq!(row, spell::turn_history(id, gxcmp::GE, 1));
}

/// CR 603.6a: "a creature entered under your control this turn" reads the
/// controller's own creature-entered tally, as a branch and as a row.
#[test]
fn an_entry_under_your_control_reads_the_controllers_tally() {
    let st = Subtypes::default();
    let e = Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::CreatureEntered);
    let k = Cond::Compare(Value::Expr(Box::new(e)), Cmp::Ge, Value::Fixed(1));
    let id = tally::CREATURE_ENTERED;
    let c = compile(&branch(k.clone()), &st).expect("compiles");
    assert!(reads(&c, id), "{:?}", c.ops);
    let row = trigger_cond(&intervening(k), &st).expect("row");
    assert_eq!(row, spell::turn_history(id, gxcmp::GE, 1));
}

/// CR 119.3, 102.2, 800.4a: "an opponent lost life this turn" as an
/// intervening "if" is the row over the opponents still in the game.
#[test]
fn an_opponents_loss_is_an_opponent_row() {
    let k = Cond::OpponentHistory(History::LifeLost, Cmp::Ge, Value::Fixed(1));
    let row = trigger_cond(&intervening(k), &Subtypes::default()).expect("row");
    let id = tally::LIFE_LOST | tally::ANY_OPPONENT;
    assert_eq!(row, spell::turn_history(id, gxcmp::GE, 1));
}

/// CR 800.4i: "an opponent did it this turn" on resolution loops over the opponents who left too, for what a
/// player did and for the life they lost or the damage they were dealt.
#[test]
fn the_turns_history_is_asked_of_those_who_left() {
    use gx_prog::filter::seats;
    let st = Subtypes::default();
    let set = |h| {
        let k = Cond::OpponentHistory(h, Cmp::Ge, Value::Fixed(1));
        let c = compile(&branch(k), &st).expect("compiles");
        // `FOR_EACH_SEAT` (0x08).
        let head = c.ops.iter().find(|o| o.code() == 0x08).expect("a loop");
        head.b
    };
    for h in [
        History::SpellsCast,
        History::Sacrifices,
        History::Crimes,
        History::LifeLost,
        History::DamageTaken,
    ] {
        assert_eq!(set(h), seats::EVERY_OPPONENT, "{h:?}");
    }
}

/// CR 102.1, 102.3, 603.2: "during your turn" and "during an opponent's turn"
/// as event conditions are the active-player row, 1 and 0; the branch form
/// compares the active seat with the controller.
#[test]
fn whose_turn_is_the_active_row() {
    let st = Subtypes::default();
    let you = Cond::ActivePlayerIs(PlayerRef::You);
    for (k, v) in [(you.clone(), 1), (Cond::Not(Box::new(you.clone())), 0)] {
        let row = trigger_cond(&intervening(Cond::OnEvent(Box::new(k))), &st).expect("row");
        assert_eq!((row.kind, row.value), (spell::cond::ACTIVE, v));
    }
    let c = compile(&branch(you), &st).expect("compiles");
    // `EQ` (0x1A) of the active seat with the controller.
    assert!(c.ops.iter().any(|o| o.code() == 0x1A), "{:?}", c.ops);
}

/// CR 102.1, 603.2, 603.4: "if it's their turn" / "if it's not their turn"
/// on the triggering event's player (`PlayerRef::EventSubject`) sets bit 1
/// of `cond::ACTIVE` (values 3 and 2); other players still refuse by name,
/// and the trigger body's resolution re-test reads `ctx.event_a`.
#[test]
fn event_subject_active_is_bit_1_row() {
    let st = Subtypes::default();
    let subj = Cond::ActivePlayerIs(PlayerRef::EventSubject);
    let not_subj = Cond::Not(Box::new(subj.clone()));
    for (k, v) in [(subj.clone(), 3), (not_subj.clone(), 2)] {
        let row = trigger_cond(&intervening(k.clone()), &st).expect("intervening row");
        assert_eq!((row.kind, row.value), (spell::cond::ACTIVE, v));
        let on_ev = trigger_cond(&intervening(Cond::OnEvent(Box::new(k))), &st).expect("event row");
        assert_eq!((on_ev.kind, on_ev.value), (spell::cond::ACTIVE, v));
    }
    let other = Cond::ActivePlayerIs(PlayerRef::Target(0));
    for k in [other.clone(), Cond::Not(Box::new(other))] {
        assert_eq!(
            trigger_cond(&intervening(k), &st).err().as_deref(),
            Some("engine:intervening if active player")
        );
    }
    let compiled = gx_compile::routine::compile_trigger(
        &intervening(not_subj),
        &st,
        gx_ir::filter::Zone::Battlefield,
    )
    .expect("trigger body compiles");
    // `EQ` (0x1A) comparing `ctx.active` with `ctx.event_a` (resolution re-test).
    assert!(
        compiled.ops.iter().any(|o| o.code() == 0x1A),
        "{:?}",
        compiled.ops
    );
    assert!(compiled.reads_event_subject);
}

/// CR 104.4b, 733.4 (#618): the loop fingerprint caps each tally a routine
/// compares at the largest constant plus one, keeps one compared with
/// anything else whole, and masks one nothing compares.
#[test]
fn a_compared_tally_notes_its_cap_for_the_loop_fingerprint() {
    let st = Subtypes::default();
    let c = compile(&body(History::DamageTaken), &st).expect("compiles");
    assert_eq!(c.tally.of(usize::from(tally::DAMAGE_TAKEN)), 8, "7 or more");
    assert_eq!(c.tally.of(usize::from(tally::LIFE_LOST)), 0, "not compared");
    let ever = || {
        Value::Expr(Box::new(Expr::TurnHistory(
            PlayerSet::All,
            History::CreaturesDied,
        )))
    };
    let three = Cond::Compare(ever(), Cmp::Ge, Value::Fixed(3));
    let c = compile(&branch(three), &st).expect("compiles");
    let died_id = usize::from(tally::CREATURES_DIED);
    assert_eq!(c.tally.of(died_id), 4, "3 or more");
    let own = Value::Expr(Box::new(Expr::TurnHistory(
        PlayerSet::One(PlayerRef::You),
        History::LifeGained,
    )));
    let versus = Cond::Compare(ever(), Cmp::Gt, own);
    let c = compile(&branch(versus), &st).expect("compiles");
    assert_eq!(c.tally.of(died_id), u16::MAX, "against another tally");
    assert_eq!(c.tally.of(usize::from(tally::LIFE_GAINED)), u16::MAX);
}

/// CR 500.4, 601.2i, 701.21a: spell-cast and sacrifice `History` variants
/// compile to `GET_TALLY` (own seat and `EVERY_SEAT`), trigger rows
/// (`TURN_HISTORY` including `ANY_OPPONENT`), opponent loops, and loop-clamp
/// entries.
#[test]
fn spell_cast_and_sacrifice_histories_compile() {
    let st = Subtypes::default();
    let cases = [
        (History::SpellsCast, tally::CASTS),
        (
            History::NoncreatureSpellsCast,
            tally::NONCREATURE_SPELLS_CAST,
        ),
        (
            History::InstantSorcerySpellsCast,
            tally::INSTANT_SORCERY_SPELLS_CAST,
        ),
        (History::Sacrifices, tally::SACRIFICES),
        (History::Crimes, tally::CRIMES),
        (History::TokensCreated, tally::TOKENS_CREATED),
    ];
    for (h, id) in cases {
        let own = Cond::Compare(
            Value::Expr(Box::new(Expr::TurnHistory(
                PlayerSet::One(PlayerRef::You),
                h,
            ))),
            Cmp::Ge,
            Value::Fixed(2),
        );
        let c = compile(&branch(own.clone()), &st).expect("own compiles");
        assert!(reads(&c, id), "{h:?} own: {:?}", c.ops);
        assert_eq!(c.tally.of(usize::from(id)), 3, "{h:?} clamp");
        let row = trigger_cond(&intervening(own), &st).expect("own row");
        assert_eq!(row, spell::turn_history(id, gxcmp::GE, 2));

        let all = Cond::Compare(
            Value::Expr(Box::new(Expr::TurnHistory(PlayerSet::All, h))),
            Cmp::Ge,
            Value::Fixed(3),
        );
        let every = id | tally::EVERY_SEAT;
        let c_all = compile(&branch(all.clone()), &st).expect("all compiles");
        assert!(reads(&c_all, every), "{h:?} all: {:?}", c_all.ops);
        assert_eq!(c_all.tally.of(usize::from(id)), 4, "{h:?} all clamp");
        let row_all = trigger_cond(&intervening(all), &st).expect("all row");
        assert_eq!(row_all, spell::turn_history(every, gxcmp::GE, 3));

        let opp = Cond::OpponentHistory(h, Cmp::Ge, Value::Fixed(1));
        let c_opp = compile(&branch(opp.clone()), &st).expect("opp compiles");
        assert!(reads(&c_opp, id), "{h:?} opp: {:?}", c_opp.ops);
        let row_opp = trigger_cond(&intervening(opp), &st).expect("opp row");
        assert_eq!(
            row_opp,
            spell::turn_history(id | tally::ANY_OPPONENT, gxcmp::GE, 1)
        );
    }
}

/// CR 611.3a, 500.4, 104.4b: a static that applies while a tally is at least
/// 2 puts that tally's cap at 3 in its row (the loop fingerprint and the
/// search's position key tell the two sides of the threshold apart).
#[test]
fn a_static_tally_condition_notes_its_cap() {
    use gx_ir::ability::Ability;
    use gx_ir::card::Card;
    use gx_ir::change::{Amount, Change};
    use gx_ir::filter::CardType;
    use gx_ir::statics::{Scope, StaticAbility, StaticCond};
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
        cond: Some(StaticCond::TurnHistory(History::SpellsCast, 2)),
    };
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((1, 1)),
        abilities: vec![Ability::Static(s)],
        ..Card::default()
    };
    let row = gx_compile::layout::compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.tally_clamp().of(usize::from(tally::CASTS)), 3);
    assert_eq!(row.tally_clamp().of(usize::from(tally::DRAWS)), 0);
}

/// CR 400.7: a count of "another" permanent takes its seat from a register, so the readers of a mana
/// ability that keep no source, which know a tally of `ctx.controller` alone, do not know it.
#[test]
fn a_count_of_another_entry_names_its_seat_by_a_register() {
    let seat = |edge| {
        let k = Cond::Compare(watched(edge, "Knight"), Cmp::Ge, Value::Fixed(1));
        let c = compile(&intervening(k), &Subtypes::default()).expect("compiles");
        let i = c.ops.iter().find_map(|o| Instr::decode(*o).ok().filter(|i| i.op == Opcode::GetTally));
        i.expect("reads the tally").args[1]
    };
    assert_eq!(seat(WatchEdge::Entered), Arg::Ctx(Ctx::Controller));
    assert!(matches!(seat(WatchEdge::AnotherEntered), Arg::Reg(_)));
}

/// "A [subtype] died under your control this turn": the watched tally of `name`.
fn watched(edge: WatchEdge, name: &str) -> Value {
    Value::Expr(Box::new(Expr::Watched {
        edge,
        filter: Box::new(Filter::Subtype(name.to_owned())),
    }))
}

/// #4400, CR 603.4, 608.2h, 700.4: a watched filter is listed once in its
/// routine, whatever the number of reads, and every read names it by the
/// routine-local id: the branch's `GET_TALLY` and the trigger row's tally.
#[test]
fn a_watched_filter_is_listed_once_and_read_by_its_local_id() {
    let st = Subtypes::default();
    let k = Cond::Compare(watched(WatchEdge::Died, "Zombie"), Cmp::Ge, Value::Fixed(1));
    let local = tally::watch_local(0);
    assert_eq!(local, tally::WATCH_LOCAL | tally::WATCH_FROM);
    // The condition twice (as the trigger does: event, then resolution) and a
    // second read of the same watch in the amount.
    let mut b = intervening(k.clone());
    b.effects.push(Effect::If {
        cond: k.clone(),
        then: Vec::new(),
        otherwise: Vec::new(),
    });
    let c = compile(&b, &st).expect("compiles");
    assert_eq!(c.watches.len(), 1, "{:?}", c.watches);
    assert_eq!(c.watches[0].edge, tally::edge::DIED);
    assert!(reads(&c, local), "{:?}", c.ops);
    let row = trigger_cond(&intervening(k), &st).expect("row");
    assert_eq!(row, spell::turn_history(local, gxcmp::GE, 1));
    // Its cap (the loop fingerprint) sits at the local id until the link moves it.
    assert_eq!(c.tally.of(usize::from(tally::WATCH_FROM)), 2, "1 or more");
}

/// #5512, CR 111.2, 111.10: the Treasures the controller created this turn is
/// a watch of the `CREATED` edge, read by its routine-local id like any watch;
/// the same filter over another edge is its own watch.
#[test]
fn a_created_token_watch_is_its_own_edge() {
    let st = Subtypes::default();
    let local = tally::watch_local(0);
    let mut b = intervening(Cond::Compare(
        watched(WatchEdge::Created, "Treasure"),
        Cmp::Ge,
        Value::Fixed(2),
    ));
    b.effects.push(Effect::If {
        cond: Cond::Compare(
            watched(WatchEdge::Entered, "Treasure"),
            Cmp::Ge,
            Value::Fixed(1),
        ),
        then: Vec::new(),
        otherwise: Vec::new(),
    });
    let c = compile(&b, &st).expect("compiles");
    let edges: Vec<u8> = c.watches.iter().map(|w| w.edge).collect();
    assert_eq!(edges, [tally::edge::CREATED, tally::edge::ENTERED]);
    assert!(reads(&c, local), "{:?}", c.ops);
    assert_eq!(c.tally.of(usize::from(tally::WATCH_FROM)), 3, "2 or more");
}

/// CR 508.1a, 506.1: an attack watch by a subtype compiles, and is one whose answer may change
/// between two attacks of a turn, so the engine keeps a flag for it; one of any creature or of
/// tokens needs none.
#[test]
fn an_attack_watch_by_a_changing_property_has_a_flag() {
    use gx_ir::filter::CardType;
    let st = Subtypes::default();
    let attacked = |f: Filter| {
        let of = Value::Expr(Box::new(Expr::Watched {
            edge: WatchEdge::Attacked,
            filter: Box::new(f),
        }));
        let b = intervening(Cond::Compare(of, Cmp::Ge, Value::Fixed(3)));
        compile(&b, &st).expect("compiles").watches[0]
    };
    let zombie = attacked(Filter::Subtype("Zombie".into()));
    assert!(tally::changing_attack(&zombie));
    let fixed = [Filter::Type(CardType::Creature), Filter::Token, Filter::Any].map(attacked);
    assert!(!fixed.iter().any(tally::changing_attack));
    let list = [fixed[0], zombie, fixed[1], attacked(Filter::Subtype("Elf".into()))];
    let flags = [0, 1, 2, 3, 4].map(|k| tally::attack_flag(&list, k));
    assert_eq!(flags, [None, Some(1), None, Some(2), None]);
}

/// A subtype's watch over the players `who`.
fn watched_by(who: PlayerSet, name: &str) -> Value {
    Value::Expr(Box::new(Expr::WatchedBy {
        who,
        edge: WatchEdge::Died,
        filter: Box::new(Filter::Subtype(name.to_owned())),
    }))
}

/// #4400, CR 603.4, 700.4: every player's watched tally is the sum over every
/// seat (the row and the read carry `EVERY_SEAT`); the opponents' is that sum
/// less the controller's own in a routine, and "some opponent has one" in the
/// trigger row, only for at least one; any other set refuses by name.
#[test]
fn a_watch_over_every_player_or_the_opponents_reads_the_seats_sums() {
    let st = Subtypes::default();
    let local = tally::watch_local(0);
    let ge = |who, n| Cond::Compare(watched_by(who, "Zombie"), Cmp::Ge, Value::Fixed(n));
    let opps = PlayerSet::Opponents(PlayerRef::You);
    let row = |k| trigger_cond(&intervening(k), &st);
    assert_eq!(
        row(ge(PlayerSet::All, 2)),
        Ok(spell::turn_history(local | tally::EVERY_SEAT, gxcmp::GE, 2))
    );
    assert_eq!(
        row(ge(opps, 1)),
        Ok(spell::turn_history(
            local | tally::ANY_OPPONENT,
            gxcmp::GE,
            1
        ))
    );
    assert!(row(ge(opps, 2)).is_err());
    assert!(row(ge(PlayerSet::One(PlayerRef::You), 1)).is_err());
    let c = compile(&intervening(ge(PlayerSet::All, 1)), &st).expect("compiles");
    assert!(reads(&c, local | tally::EVERY_SEAT), "{:?}", c.ops);
    let c = compile(&branch(ge(opps, 2)), &st).expect("compiles");
    assert!(
        reads(&c, local | tally::EVERY_SEAT) && reads(&c, local),
        "{:?}",
        c.ops
    );
    assert_eq!(c.watches.len(), 1);
}

/// Two filters are two watches; the other edge of one filter is a third.
#[test]
fn two_filters_and_two_edges_are_distinct_watches() {
    let st = Subtypes::default();
    let ge = |v| Cond::Compare(v, Cmp::Ge, Value::Fixed(1));
    let mut b = branch(ge(watched(WatchEdge::Died, "Zombie")));
    for v in [
        watched(WatchEdge::Died, "Elf"),
        watched(WatchEdge::Entered, "Zombie"),
        watched(WatchEdge::Died, "Zombie"),
    ] {
        b.effects.push(Effect::If {
            cond: ge(v),
            then: Vec::new(),
            otherwise: Vec::new(),
        });
    }
    let c = compile(&b, &st).expect("compiles");
    assert_eq!(c.watches.len(), 3);
    for k in 0..3 {
        assert!(reads(&c, tally::watch_local(k)), "{k}: {:?}", c.ops);
    }
}

/// More than 24 watches in one routine is an error, never a wrapped id. An
/// "A and B" of two watches is one compound row (CR 603.4); of three it refuses.
#[test]
fn too_many_watches_refuse_and_a_compound_holds_two() {
    let st = Subtypes::default();
    let ge = |v| Cond::Compare(v, Cmp::Ge, Value::Fixed(1));
    let mut b = branch(ge(watched(WatchEdge::Died, "T0")));
    for i in 1..=tally::MAX_WATCHES {
        b.effects.push(Effect::If {
            cond: ge(watched(WatchEdge::Died, &format!("T{i}"))),
            then: Vec::new(),
            otherwise: Vec::new(),
        });
    }
    let got = compile(&b, &st).err();
    assert_eq!(got.as_deref(), Some("engine:watched filters in one routine"));
    let all = |names: &[&str]| {
        let each = names.iter().map(|n| ge(watched(WatchEdge::Died, n)));
        trigger_cond(&intervening(Cond::All(each.collect())), &st).map(|c| c.kind)
    };
    assert_eq!(all(&["A", "B"]), Ok(spell::cond::ALL_OF));
    assert!(all(&["A", "B", "C"]).is_err());
}

/// The core tests a watch on characteristics alone, so a filter that reads
/// counters, tapped or combat status refuses by name; one that reads types,
/// subtypes and token or not compiles.
#[test]
fn a_watched_filter_that_reads_more_than_characteristics_refuses_by_name() {
    let st = Subtypes::default();
    let with = |f: Filter| {
        let v = Value::Expr(Box::new(Expr::Watched {
            edge: WatchEdge::Died,
            filter: Box::new(f),
        }));
        compile(&branch(Cond::Compare(v, Cmp::Ge, Value::Fixed(1))), &st).err()
    };
    let sub = || Filter::Subtype("Zombie".to_owned());
    for (f, name) in [
        (Filter::Tapped, "Tapped"),
        (Filter::Attacking, "Attacking"),
        (Filter::Blocking, "Blocking"),
        (
            Filter::Counters {
                kind: gx_ir::effect::Counter::EachKind,
                cmp: Cmp::Ge,
                value: Value::Fixed(1),
            },
            "Counters",
        ),
    ] {
        let got = with(Filter::AllOf(vec![sub(), f]));
        let want = format!("engine:watched filter reads {name}");
        assert_eq!(got.as_deref(), Some(want.as_str()));
    }
    assert_eq!(with(Filter::AllOf(vec![sub(), Filter::Token])), None);
}

/// CR 601.2a: the zone a spell was cast from, and whose card it is, are known of a spell as it becomes
/// cast and of nothing else.
#[test]
fn only_a_watch_of_spells_reads_the_zone_they_were_cast_from() {
    let of = |edge| {
        let mine = vec![Filter::CastFrom(Zone::Hand), Filter::Owner(Relation::You)];
        let v = Value::Expr(Box::new(Expr::Watched {
            edge,
            filter: Box::new(Filter::Not(Box::new(Filter::AllOf(mine)))),
        }));
        let r = compile(
            &branch(Cond::Compare(v, Cmp::Ge, Value::Fixed(1))),
            &Subtypes::default(),
        );
        r.map(|c| c.watches.iter().all(|w| w.filter.reads_cast_from()))
    };
    assert_eq!(of(WatchEdge::Cast), Ok(true));
    let refused = Err("engine:watched filter reads CastFrom".to_owned());
    assert_eq!(of(WatchEdge::Died), refused);
}

/// CR 508.6, 500.4: the number of opponents a player attacked this turn reads
/// the mask of seats with `BIT_COUNT` (which counts its bits), sets the
/// tally's read bit and keeps the whole value in the loop fingerprint; a mask
/// read without the flag, or a count read with it, is not a read the ids allow.
#[test]
fn the_opponents_attacked_count_reads_the_mask_by_its_bits() {
    let st = Subtypes::default();
    let n = Value::Expr(Box::new(Expr::OpponentsAttacked(PlayerRef::You)));
    let cond = Cond::Compare(n, Cmp::Ge, Value::Fixed(2));
    let c = compile(&branch(cond), &st).expect("compiles");
    let id = tally::OPPONENTS_ATTACKED | tally::BIT_COUNT;
    assert!(reads(&c, id), "{:?}", c.ops);
    assert_eq!(c.tally.of(usize::from(tally::OPPONENTS_ATTACKED)), u16::MAX);
    assert_ne!(c.tally.reads() & 1 << tally::OPPONENTS_ATTACKED, 0);
    assert!(tally::readable(id));
    assert!(!tally::readable(tally::OPPONENTS_ATTACKED));
    assert!(!tally::readable(tally::TOKENS_CREATED | tally::BIT_COUNT));
    assert!(tally::readable(tally::TOKENS_CREATED));
}

/// CR 111.2, 603.2, 603.2c: `CreatesToken` compiles to `On::CreatesToken`;
/// `NthEachTurn(Batch(CreatesToken), 1)` sets `batch`, `TALLY_NTH`, and the
/// gated read bit; the Nth token (`n > 1`) of any kind counts the same tally;
/// filtered `NthEachTurn` refuses.
#[test]
fn creates_token_triggers_compile_and_first_each_turn_gates_tally() {
    use gx_compile::layout::trigger_row;
    use gx_ir::ability::TriggerEvent as E;
    let (st, you) = (Subtypes::default(), PlayerSet::One(PlayerRef::You));
    let gain = Body {
        effects: vec![Effect::GainLife(you, Value::Fixed(1))],
        ..Default::default()
    };
    let plain = E::CreatesToken {
        players: you,
        objects: Filter::Token,
    };
    let r = trigger_row(&plain, &gain, &st).expect("plain");
    assert_eq!(
        (
            r.on,
            r.batch,
            r.tally.reads() & (1 << tally::TOKENS_CREATED)
        ),
        (spell::On::CreatesToken, false, 0)
    );
    let first = E::NthEachTurn(Box::new(E::Batch(Box::new(plain.clone()))), 1);
    let r = trigger_row(&first, &gain, &st).expect("first");
    assert_eq!(
        (r.on, r.batch, r.cond),
        (
            spell::On::CreatesToken,
            true,
            spell::tally_nth(tally::TOKENS_CREATED, 1)
        )
    );
    assert_ne!(r.tally.reads() & (1 << tally::TOKENS_CREATED), 0);
    let filtered = E::NthEachTurn(
        Box::new(E::CreatesToken {
            players: you,
            objects: Filter::Subtype("Blood".into()),
        }),
        1,
    );
    assert!(trigger_row(&filtered, &gain, &st).is_err());
    let second = E::NthEachTurn(Box::new(plain), 2);
    let r = trigger_row(&second, &gain, &st).expect("second");
    assert_eq!(
        (r.on, r.batch, r.cond),
        (
            spell::On::CreatesToken,
            false,
            spell::tally_nth(tally::TOKENS_CREATED, 2)
        )
    );
    assert_ne!(r.tally.reads() & (1 << tally::TOKENS_CREATED), 0);
}

/// CR 404.1, 603.10a, 601.2f: `History::LeftGraveyard` compiles to
/// `tally::LEFT_GRAVEYARD` (27) with its gated read bit set.
#[test]
fn left_graveyard_history_compiles_with_gated_read_bit() {
    use gx_ir::{ability::Ability, card::Card, casting::Casting};
    let st = Subtypes::default();
    let e = Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::LeftGraveyard);
    let cond = Cond::Compare(Value::Expr(Box::new(e)), Cmp::Ge, Value::Fixed(1));
    let c = compile(&branch(cond.clone()), &st).expect("branch compiles");
    assert!(
        reads(&c, tally::LEFT_GRAVEYARD) && c.tally.reads() & (1 << tally::LEFT_GRAVEYARD) != 0
    );
    assert_eq!(
        trigger_cond(&intervening(cond.clone()), &st).expect("row"),
        spell::turn_history(tally::LEFT_GRAVEYARD, gxcmp::GE, 1)
    );
    let card = Card {
        types: vec![gx_ir::filter::CardType::Instant],
        abilities: vec![Ability::Casting(Box::new(Casting::If(
            Box::new(cond),
            Box::new(Casting::ReduceSelf(vec![(None, 2)])),
        )))],
        ..Default::default()
    };
    let compiled = gx_compile::layout::compile(&card, &st).expect("cost reduction compiles");
    assert_eq!(compiled.casting.numbers.len(), 1);
    assert_ne!(
        compiled.tally_clamp().reads() & (1 << tally::LEFT_GRAVEYARD),
        0
    );
}

/// CR 603.4, 500.4: `WatchedBy` and `TurnHistory` for `PlayerRef::EventSubject`
/// compile to `GET_TALLY` of `ctx.event_a` and `EVENT_SEAT` on trigger rows.
#[test]
fn event_subject_watched_and_turn_history_compile_with_event_seat() {
    use gx_compile::layout::trigger_row;
    use gx_ir::ability::TriggerEvent as E;
    let st = Subtypes::default();
    let watched = Expr::WatchedBy {
        who: PlayerSet::One(PlayerRef::EventSubject),
        edge: WatchEdge::Entered,
        filter: Box::new(Filter::Type(gx_ir::filter::CardType::Land)),
    };
    let cond = Cond::Compare(Value::Expr(Box::new(watched)), Cmp::Ge, Value::Fixed(2));
    let ev = E::ZoneChange {
        from: None,
        to: gx_ir::filter::Zone::Battlefield,
        objects: Filter::Type(gx_ir::filter::CardType::Land),
    };
    let row =
        trigger_row(&ev, &intervening(cond), &st).expect("event-subject watch trigger compiles");
    assert_eq!(row.watches.len(), 1);
    assert_eq!(
        row.cond,
        spell::turn_history(tally::watch_local(0) | tally::EVENT_SEAT, gxcmp::GE, 2)
    );
    let lost = Expr::TurnHistory(PlayerSet::One(PlayerRef::EventSubject), History::LifeLost);
    let lost_cond = Cond::Compare(Value::Expr(Box::new(lost)), Cmp::Ge, Value::Fixed(1));
    assert_eq!(
        trigger_cond(&intervening(lost_cond), &st).expect("life-lost trigger row"),
        spell::turn_history(tally::LIFE_LOST | tally::EVENT_SEAT, gxcmp::GE, 1)
    );
}

/// CR 120.3, 608.2h, 109.4: the damage dealt to an object is read of the object, and what one player's
/// sources dealt the ability's own source of that player; of another object it refuses by name. The
/// filter may name the damaged permanent there, and in no other watch.
#[test]
fn damage_dealt_to_an_object_is_read_of_it_or_of_a_player() {
    use gx_ir::filter::ObjRef;
    let st = Subtypes::default();
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let of = |to, by, from: &Filter| {
        let e = Expr::DealtTo { to, by, from: Box::new(from.clone()) };
        let life = Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Expr(Box::new(e)));
        compile(&Body { effects: vec![life], ..Body::default() }, &st)
    };
    let local = tally::watch_local(0);
    for by in [None, Some(PlayerRef::You)] {
        let c = of(ObjRef::Source, by, &other).expect("compiles");
        assert_eq!(c.watches.len(), 1);
        assert_eq!(c.watches[0].edge, tally::edge::DEALT_TO);
        assert!(reads(&c, local), "{:?}", c.ops);
    }
    let err = of(ObjRef::AttachedToSource, Some(PlayerRef::You), &Filter::Any).expect_err("refuses");
    assert!(err.contains("damage dealt to another object"), "{err}");
    let entered = Expr::Watched { edge: WatchEdge::Entered, filter: Box::new(other) };
    let k = Cond::Compare(Value::Expr(Box::new(entered)), Cmp::Ge, Value::Fixed(1));
    assert!(compile(&intervening(k), &st).is_err());
}

/// CR 508.6, 603.3d, 702.121a: a target filter comparing mana value with the
/// opponents attacked this combat compiles to a `kind::TALLY` operand with
/// `OPPONENTS_ATTACKED | BIT_COUNT | THIS_COMBAT` and sets the program's
/// `tally_clamp` read bit even without another reader on the card.
#[test]
fn target_filter_opponents_attacked_this_combat_gates_tally() {
    use gx_ir::ability::{Ability, TriggerEvent};
    use gx_ir::card::Card;
    use gx_ir::effect::{Destination, Players, Target, TargetKind};
    use gx_ir::filter::{CardType, ObjRef, ObjSet, Prop, Relation, Zone};
    let st = Subtypes::default();
    let mv = Value::Expr(Box::new(Expr::OpponentsAttackedThisCombat(PlayerRef::You)));
    let filter = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Zone(Zone::Graveyard),
        Filter::Owner(Relation::You),
        Filter::Compare(Prop::ManaValue, Cmp::Le, mv),
    ]);
    let target = Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter,
        players: Players::All,
    };
    let body = Body {
        targets: vec![target],
        effects: vec![Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Hand)],
        ..Body::default()
    };
    let mut card = Card::default();
    card.types.push(CardType::Creature);
    card.abilities.push(Ability::Triggered {
        event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
        body,
    });
    let row = gx_compile::layout::compile(&card, &st).expect("compiles");
    let expected = tally::OPPONENTS_ATTACKED | tally::BIT_COUNT | tally::THIS_COMBAT;
    let tallies: Vec<u16> = row.triggers[0].targets[0].filter.tallies().collect();
    assert_eq!(tallies, vec![expected]);
    let clamp = row.tally_clamp();
    assert_eq!(clamp.of(usize::from(tally::OPPONENTS_ATTACKED)), u16::MAX);
    assert_ne!(clamp.reads() & (1 << tally::OPPONENTS_ATTACKED), 0);
}
