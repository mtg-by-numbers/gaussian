//! A `choose` option's `own` is the owner of the object the option names
//! (issue 687). A target option names the object its operand points at
//! (operand minus 16); a hand or permanent option, a discard or a
//! sacrifice (CR 701.9, 701.21), names the slot the operand carries, with
//! no offset in a cleanup discard and 16 in a cost. An option that names a
//! seat has none. Four seats play invented cards; each decision's options
//! are checked against the owners the same line's view lists. Every card
//! is invented in the IR; no card data is read.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana, Players, Recipient, Target, TargetKind};
use gx_front::ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_front::ir::value::Value as Num;
use gx_front::lower::Lowered;
use gx_server::bot::Policy;
use gx_server::session::{Answer, N, Session, Setup};
use gx_server::wire::{self, Ask, Value};

fn generic(n: u8) -> ManaCost {
    ManaCost {
        generic: n,
        ..ManaCost::default()
    }
}

fn activated(cost: Vec<CostPart>) -> Ability {
    Ability::Activated {
        cost: Cost { parts: cost },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddMana(vec![(Mana::B, 1)])],
        },
    }
}

fn invented(id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    }
}

/// Card ids: 1 a land (`{T}`: add one), 2 a vanilla 1/1 for `{1}`, 3 an
/// artifact for `{1}` whose ability sacrifices a creature you control, 4 an
/// artifact for `{1}` whose ability discards a card, 5 an instant for `{1}`
/// that deals 1 damage to any target.
fn book() -> RealBook {
    let land = invented(
        "invented-land",
        Card {
            types: vec![CardType::Land],
            abilities: vec![activated(vec![CostPart::Tap])],
            ..Card::default()
        },
    );
    let bear = invented(
        "invented-creature",
        Card {
            types: vec![CardType::Creature],
            cost: Some(generic(1)),
            pt: Some((1, 1)),
            ..Card::default()
        },
    );
    let mine = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let altar = invented(
        "invented-altar",
        Card {
            types: vec![CardType::Artifact],
            cost: Some(generic(1)),
            abilities: vec![activated(vec![CostPart::Sacrifice {
                set: ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: mine,
                },
                count: 1,
            }])],
            ..Card::default()
        },
    );
    let pit = invented(
        "invented-pit",
        Card {
            types: vec![CardType::Artifact],
            cost: Some(generic(1)),
            abilities: vec![activated(vec![CostPart::Discard {
                count: 1,
                filter: Filter::Any,
                random: false,
            }])],
            ..Card::default()
        },
    );
    let bolt = invented(
        "invented-bolt",
        Card {
            types: vec![CardType::Instant],
            cost: Some(generic(1)),
            abilities: vec![Ability::Spell(Body {
                targets: vec![Target {
                    kind: TargetKind::Any,
                    filter: Filter::Any,
                    players: Players::All,
                }],
                effects: vec![Effect::Damage {
                    to: Recipient::Target(0),
                    amount: Num::Fixed(1),
                }],
            })],
            ..Card::default()
        },
    );
    RealBook::of(&[&land, &bear, &altar, &pit, &bolt]).unwrap_or_else(|e| panic!("{e}"))
}

fn session(deck: Vec<u16>, seed: u64) -> Session<RealBook> {
    let setup = Setup {
        decks: vec![deck; N],
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 0,
        seed,
        autopay: false,
        ..Default::default()
    };
    Session::new(book(), vec![String::new(); 3], setup).unwrap_or_else(|e| panic!("{e}"))
}

/// Every object a line's view lists, slot to owner.
fn owners(v: &Value, into: &mut BTreeMap<i64, i64>) {
    match v {
        Value::Obj(m) => {
            if let (Some(o), Some(own)) = (wire::int(v, "o"), wire::int(v, "own")) {
                into.insert(o, own);
            }
            m.iter().for_each(|(_, x)| owners(x, into));
        }
        Value::Arr(a) => a.iter().for_each(|x| owners(x, into)),
        _ => {}
    }
}

/// What the options of one decision of topic `topic` showed.
#[derive(Default, Debug)]
struct Seen {
    /// Options with an `own` that matched the view's owner of the slot.
    named: u32,
    /// Of those, ones the chooser's opponent owns.
    opponents: u32,
    /// Seat options, which carry no `own`.
    seats: u32,
}

/// Plays `s` to its end (or `max` decisions) with `pick`; checks every
/// `choose` option of the topics `hand`, `permanent` and `target` against
/// the view's owners, and tallies them by topic.
fn play(
    mut s: Session<RealBook>,
    max: u64,
    mut pick: impl FnMut(&Ask) -> Answer,
) -> BTreeMap<String, Seen> {
    let mut seen: BTreeMap<String, Seen> = BTreeMap::new();
    while s.decisions() < max {
        let mut ask = None;
        for seat in 0..N as u8 {
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) == "decision" {
                    let a = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
                    ask = Some((seat, v, a));
                }
            }
        }
        let Some((seat, v, a)) = ask else { break };
        let topic = v.get("topic").and_then(Value::str).unwrap_or("").to_owned();
        if matches!(topic.as_str(), "hand" | "permanent" | "target") {
            let mut map = BTreeMap::new();
            owners(&v, &mut map);
            let t = seen.entry(topic.clone()).or_default();
            for o in a.options.iter().filter(|o| o.act == "choose") {
                let n = o.n.unwrap_or_else(|| panic!("a choose option has n"));
                if topic == "target" && n < 16 {
                    assert_eq!(o.own, None, "a seat target names no object");
                    t.seats += 1;
                    continue;
                }
                let off = if topic == "hand" { 0 } else { 16 };
                let own = o
                    .own
                    .unwrap_or_else(|| panic!("{topic} option {n}: no own"));
                if let Some(&want) = map.get(&(n - off)) {
                    assert_eq!(own, want, "{topic} option {n}: own");
                }
                if topic != "target" {
                    assert_eq!(own, i64::from(seat), "{topic} option {n}: the chooser's");
                }
                t.named += 1;
                t.opponents += u32::from(own != i64::from(seat));
            }
        }
        let answer = pick(&a);
        s.answer(seat, &answer)
            .unwrap_or_else(|e| panic!("seat {seat} refused: {}", e.reason()));
    }
    seen
}

/// The first option of the kind in `want`, in that order of preference,
/// else the first listed.
fn prefer(a: &Ask, want: &[&str]) -> Answer {
    let id = want
        .iter()
        .find_map(|w| a.options.iter().find(|o| o.act == *w))
        .or(a.options.first())
        .map_or(0, |o| o.id);
    Answer {
        tag: a.tag,
        ids: vec![id],
    }
}

/// CR 701.9: a cleanup discard to hand size. Every seat passes and plays
/// nothing, a hand over seven is discarded down, and each option is the
/// chooser's own card, owner and view agreeing.
#[test]
fn a_discard_option_carries_the_choosers_seat() {
    let s = session(vec![1; 40], 3);
    let seen = play(s, 600, |a| prefer(a, &["pass", "done"]));
    let h = seen
        .get("hand")
        .unwrap_or_else(|| panic!("no discard: {seen:?}"));
    assert!(h.named >= 8, "{h:?}");
    assert_eq!(h.opponents, 0, "{h:?}");
}

/// CR 701.21: the cost of an ability that sacrifices a creature the
/// chooser controls. Every option names one of the chooser's own.
#[test]
fn a_sacrifice_option_carries_the_choosers_seat() {
    let deck: Vec<u16> = (0..40u16)
        .map(|i| [1, 2, 3, 1, 2][usize::from(i) % 5])
        .collect();
    let mut found = false;
    for seed in 1..=12 {
        let seen = play(session(deck.clone(), seed), 4000, |a| {
            prefer(
                a,
                &["activate", "play_land", "cast", "mana", "done", "pass"],
            )
        });
        if let Some(p) = seen.get("permanent") {
            assert!(p.named > 0 && p.opponents == 0, "seed {seed}: {p:?}");
            found = true;
            break;
        }
    }
    assert!(found, "no seed posed a sacrifice choice");
}

/// CR 601.2c: a target choice still names its object's owner, an
/// opponent's among them, and a seat target none.
#[test]
fn a_target_option_still_carries_the_targets_owner() {
    let deck: Vec<u16> = (0..40u16)
        .map(|i| [1, 2, 5, 1, 2][usize::from(i) % 5])
        .collect();
    let mut tally = Seen::default();
    for seed in 1..=12 {
        let mut bots: [Policy; N] = core::array::from_fn(|_| Policy::fixed());
        let seen = play(session(deck.clone(), seed), 4000, |a| {
            bots[usize::from(a.seat)].choose(a)
        });
        if let Some(t) = seen.get("target") {
            tally.named += t.named;
            tally.opponents += t.opponents;
            tally.seats += t.seats;
        }
    }
    assert!(tally.seats > 0, "{tally:?}");
    assert!(tally.named > 0, "{tally:?}");
    assert!(tally.opponents > 0, "{tally:?}");
}
