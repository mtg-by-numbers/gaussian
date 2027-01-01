//! The objects a token-making instruction just made, read by the next
//! instruction (CR 111.1, 608.2c, 611.2c): "create a 0/0 token, put X +1/+1
//! counters on it" collects the creation into `s0` (`COLLECT_NEXT`) and
//! loops over it (`FOR_EACH_IN`); "create three tokens, they gain haste
//! until end of turn" makes one continuous effect over `s0`. A reader with
//! two creations before it, either of which it could mean, keeps the refusal
//! `compile:one object as a set`.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::{Body, Counter, Effect, Recipient};
use gx_ir::filter::{CardType, ObjSet, PlayerRef};
use gx_ir::keyword::Keyword;
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

fn tokens(n: i32) -> Effect {
    Effect::CreateTokens(Box::new(CreateTokens {
        count: Value::Fixed(n),
        who: PlayerRef::You,
        face: TokenFace {
            types: vec![CardType::Creature],
            subtypes: vec!["Fractal".into()],
            pt: Some((0, 0)),
            ..TokenFace::default()
        },
    }))
}

fn counters_on_it() -> Effect {
    Effect::AddCounters {
        on: ObjSet::Created(0),
        counter: Counter::PlusOne,
        count: Value::Fixed(3),
    }
}

fn haste_to_them() -> Effect {
    Effect::Continuous(Continuous {
        duration: gx_ir::continuous::Duration::EndOfTurn,
        changes: vec![Change::GrantKeyword(Keyword::Haste)],
        on: Recipient::Objects(ObjSet::Created(0)),
    })
}

fn sorcery(effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn codes(card: &Card) -> Result<Vec<Opcode>, String> {
    let row = layout::compile(card, &Subtypes::default())?;
    Ok(row
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect())
}

/// `COLLECT_NEXT` comes before the creation, and the counters are added in a
/// loop over the collected set.
#[test]
fn counters_on_the_token_just_made_loop_over_the_collected_set() {
    let c = codes(&sorcery(vec![tokens(1), counters_on_it()])).expect("compiles");
    let at = |op| c.iter().position(|&x| x == op).unwrap_or(usize::MAX);
    assert!(at(Opcode::CollectNext) < at(Opcode::CreateToken), "{c:?}");
    assert!(at(Opcode::CreateToken) < at(Opcode::ForEachIn), "{c:?}");
    assert!(at(Opcode::ForEachIn) < at(Opcode::AddCounters), "{c:?}");
}

/// The effect is one `ADD_EFFECT` over the set: no battlefield loop.
#[test]
fn haste_to_the_tokens_just_made_is_one_effect_over_the_set() {
    let c = codes(&sorcery(vec![tokens(3), haste_to_them()])).expect("compiles");
    assert!(c.contains(&Opcode::CollectNext), "{c:?}");
    assert_eq!(c.iter().filter(|&&x| x == Opcode::AddEffect).count(), 1);
    assert!(!c.contains(&Opcode::ForEachObj), "{c:?}");
}

/// Two creations before the reader: which one "it" means is not read.
#[test]
fn a_reader_after_two_creations_refuses() {
    assert_eq!(
        codes(&sorcery(vec![tokens(1), tokens(1), counters_on_it()])).err(),
        Some("compile:one object as a set".to_owned())
    );
}

/// A second creation after the first one's reader: the second reader would read
/// `s0` of the first creation (CR 608.2c).
#[test]
fn a_second_creation_with_its_own_continuous_reader_refuses() {
    assert_eq!(
        codes(&sorcery(vec![
            tokens(1),
            haste_to_them(),
            tokens(3),
            haste_to_them()
        ]))
        .err(),
        Some("compile:one object as a set".to_owned())
    );
}

/// The same with a per-object reader as the second reader.
#[test]
fn a_second_creation_with_its_own_counters_reader_refuses() {
    assert_eq!(
        codes(&sorcery(vec![
            tokens(1),
            haste_to_them(),
            tokens(3),
            counters_on_it()
        ]))
        .err(),
        Some("compile:one object as a set".to_owned())
    );
}

/// CR 111.1, 603.7c, 701.21a: tokens + haste + held delayed sacrifice or exile
/// compiles with `COLLECT_NEXT`, `ADD_EFFECT`, and `DELAY` carrying `HELD`.
#[test]
fn created_tokens_with_haste_and_held_delayed_sacrifice_or_exile_compiles() {
    use gx_ir::ability::{DelayedTrigger, Step, TriggerEvent};
    use gx_ir::effect::Destination;
    use gx_ir::filter::PlayerSet;

    let hold = |effect: Effect| {
        Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event: TriggerEvent::Step { step: Step::End, players: PlayerSet::All },
            body: Body { effects: vec![effect], ..Default::default() },
            subject: None,
            once: true,
            next: true,
            hold: Some(ObjSet::Created(0)),
            player: None,
            number: None,
            first: false,
            waits: None,
            combat: false,
        }))
    };
    let sac = hold(Effect::Sacrifice {
        players: PlayerSet::One(PlayerRef::You),
        set: ObjSet::Held,
        one: false,
    });
    let row = layout::compile(&sorcery(vec![tokens(1), haste_to_them(), sac]), &Subtypes::default())
        .expect("create + haste + held delayed sacrifice compiles");
    let ins: Vec<Instr> = row.ops.iter().map(|o| Instr::decode(*o).expect("op")).collect();
    let delay = ins.iter().find(|i| i.op == Opcode::Delay).expect("DELAY");
    assert!(ins.iter().any(|i| i.op == Opcode::CollectNext));
    assert!(ins.iter().any(|i| i.op == Opcode::AddEffect));
    assert!(matches!(delay.args[2], gx_prog::op::Arg::Imm(k) if gx_prog::delayed::held_of(k) == Some(0)));
    assert_eq!(row.triggers.len(), 1);
    let exile = hold(Effect::Move(ObjSet::Held, Destination::Exile));
    assert_eq!(layout::compile(&sorcery(vec![tokens(2), exile]), &Subtypes::default()).expect("exile").triggers.len(), 1);
}

/// CR 400.7, 406.1, 608.2c: "exile it, then return that card to the battlefield;
/// it gains first strike" reads the arrivals of the return of the exiled cards
/// (`MovedWhere` of the exile): the put collects them (`COLLECT_NEXT`) and the
/// keyword is one effect over that set.
#[test]
fn a_return_of_an_exiled_card_is_read_by_the_next_effect() {
    use gx_ir::effect::Destination;
    use gx_ir::filter::{Filter, ObjRef, Zone};
    use gx_ir::library::{Chosen, Dest, Library};

    let put = Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(ObjSet::MovedWhere(0, Box::new(Filter::Zone(Zone::Exile)))),
        to: Dest::BattlefieldUnderOwner,
        tapped: false,
        controller: PlayerRef::You,
    }));
    let strike = Effect::Continuous(Continuous {
        duration: gx_ir::continuous::Duration::EndOfTurn,
        changes: vec![Change::GrantKeyword(Keyword::FirstStrike)],
        on: Recipient::Objects(ObjSet::Created(1)),
    });
    let exile = Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile);
    let c = codes(&sorcery(vec![exile, put, strike])).expect("compiles");
    let at = |op| c.iter().position(|&x| x == op).unwrap_or(usize::MAX);
    assert!(at(Opcode::CollectNext) < at(Opcode::AddEffect), "{c:?}");
    assert_eq!(c.iter().filter(|&&x| x == Opcode::AddEffect).count(), 1, "{c:?}");
}
