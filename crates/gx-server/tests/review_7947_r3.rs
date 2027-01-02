// card-data: none (every card is invented in the IR)
//! Round 3 independent review checks for #7947:
//! Hard cases for buffered `DeclareAttackers` (`session::attack`), `SearchSeat`, `"given"`,
//! two clients, concession/leave/restart/save-resume mid-declaration, cloaked attackers,
//! and replay determinism with the `random` native seat.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::legal::operand::{self as legal_operand, Action, Ref};
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::change::Change;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{
    Body, Destination, Effect, KeywordAct, ManifestKind, Players, Target, TargetKind,
};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::keyword::Keyword;
use gx_front::ir::library::Library;
use gx_front::ir::rule::{Attacked, Declared, Rule};
use gx_front::ir::statics::{Scope, StaticAbility};
use gx_front::ir::value::Value as Num;
use gx_front::json::Value;
use gx_front::lower::Lowered;
use gx_policy::registry;
use gx_server::bot::Policy;
use gx_server::deal::Deal;
use gx_server::search_settings::SearchCaps;
use gx_server::session::{Answer, N, Refusal, Session, Setup};
use gx_server::view::{ALL, PUBLIC};
use gx_server::wire::{self, Ask};

const PLAIN: u16 = 1;
const FREE: u16 = 2;
const OTHER: u16 = 3;
const THIRD: u16 = 4;
const TUCK: u16 = 5;
const CLOAK2: u16 = 6;
const MORPH_A: u16 = 7;
const MORPH_B: u16 = 8;
const TAX_ENCHANT: u16 = 9;
const MUST_ATK: u16 = 10;

const SLOTS: i64 = 160 * N as i64;
const CARD_COUNT: usize = 10;

fn plain_creature(id: &str, generic: u8, pt: (i16, i16), abilities: Vec<Ability>) -> Lowered {
    Lowered {
        oracle_id: id.into(),
        card: Card {
            types: vec![CardType::Creature],
            cost: Some(ManaCost {
                generic,
                ..ManaCost::default()
            }),
            pt: Some(pt),
            abilities,
            ..Card::default()
        },
        ..Default::default()
    }
}

fn sorcery(id: &str, generic: u8, effects: Vec<Effect>, targets: Vec<Target>) -> Lowered {
    Lowered {
        oracle_id: id.into(),
        card: Card {
            types: vec![CardType::Sorcery],
            cost: Some(ManaCost {
                generic,
                ..ManaCost::default()
            }),
            pt: None,
            abilities: vec![Ability::Spell(Body {
                effects,
                targets,
                ..Default::default()
            })],
            ..Card::default()
        },
        ..Default::default()
    }
}

fn program() -> (RealBook, Vec<String>) {
    let creature_target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let tuck_eff = vec![
        Effect::Library(Box::new(Library::ExileTopFaceDown {
            player: PlayerRef::You,
            n: Num::Fixed(1),
        })),
        Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::LibraryTop),
        Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(PlayerRef::You)))),
        Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(1)),
    ];
    let cloak2 = Effect::KeywordAct(Box::new(KeywordAct::Manifest {
        who: PlayerRef::You,
        library: None,
        kind: ManifestKind::Cloak,
        count: Num::Fixed(2),
    }));
    let tax_enchant = Lowered {
        oracle_id: "r153-r3-tax".into(),
        card: Card {
            types: vec![CardType::Enchantment],
            cost: Some(ManaCost::default()),
            abilities: vec![Ability::Static(StaticAbility {
                changes: vec![Change::Rule(Box::new(Rule::DeclareCost {
                    act: Declared::Attack(Some(Attacked::Player)),
                    cost: Cost {
                        parts: vec![CostPart::Mana(ManaCost {
                            generic: 2,
                            ..ManaCost::default()
                        })],
                    },
                }))],
                scope: Scope::Objects(ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::Type(CardType::Creature),
                }),
                cond: None,
            })],
            ..Card::default()
        },
        ..Default::default()
    };
    let must_atk = plain_creature(
        "r153-r3-must-atk",
        0,
        (1, 1),
        vec![Ability::Static(StaticAbility {
            changes: vec![Change::Rule(Box::new(Rule::MustAttack))],
            scope: Scope::This,
            cond: None,
        })],
    );
    let book = RealBook::of(&[
        &plain_creature("r153-r3-plain", 9, (1, 1), vec![]),
        &plain_creature("r153-r3-free", 0, (1, 1), vec![]),
        &plain_creature("r153-r3-other", 0, (1, 1), vec![]),
        &plain_creature("r153-r3-third", 0, (1, 1), vec![]),
        &sorcery("r153-r3-tuck", 0, tuck_eff, vec![creature_target]),
        &sorcery("r153-r3-cloak2", 0, vec![cloak2], vec![]),
        &plain_creature(
            "r153-r3-morph-a",
            9,
            (2, 2),
            vec![Ability::Keyword(Keyword::Morph(Box::new(Cost {
                parts: vec![CostPart::Mana(ManaCost::default())],
            })))],
        ),
        &plain_creature(
            "r153-r3-morph-b",
            9,
            (3, 3),
            vec![Ability::Keyword(Keyword::Morph(Box::new(Cost {
                parts: vec![CostPart::Mana(ManaCost::default())],
            })))],
        ),
        &tax_enchant,
        &must_atk,
    ])
    .unwrap_or_else(|e| panic!("{e}"));
    (book, vec![String::new(); CARD_COUNT])
}

fn start_with(decks: Vec<Vec<u16>>, libraries: Vec<Vec<u16>>, seed: u64, viewer: u8) -> Session<RealBook> {
    let (book, names) = program();
    let setup = Setup {
        decks,
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 2,
        seed,
        mask: 0x5153_7947,
        deal: Some(Deal {
            seed: 1,
            toss: 0,
            libraries,
        }),
        ..Default::default()
    };
    let mut s = Session::new(book, names, setup).expect("session");
    s.watch(viewer).expect("watch");
    s
}

type Told = [Vec<String>; N + 1];

fn drain(s: &mut Session<RealBook>, told: &mut Told) -> Option<(u8, Ask)> {
    let mut asked = None;
    for seat in 0..N as u8 {
        for line in s.take_out(seat) {
            if let Ok(v) = wire::read(&line)
                && v.get("t").and_then(Value::str) == Some("decision")
                && let Ok(a) = wire::read_ask(&v)
            {
                asked = Some((seat, a));
            }
            told[usize::from(seat)].push(line);
        }
    }
    told[N].extend(s.take_watch());
    asked
}

fn pick_default(a: &Ask) -> u32 {
    if a.kind == "mulligan" {
        return a
            .options
            .iter()
            .find(|o| o.act == "keep")
            .unwrap_or(&a.options[0])
            .id;
    }
    a.options
        .iter()
        .find(|o| o.act == "pass" || o.act == "done")
        .unwrap_or(&a.options[0])
        .id
}

fn cast_id(a: &Ask, card: u16) -> Option<u32> {
    if a.kind != "priority" || a.stack != 0 {
        return None;
    }
    a.options
        .iter()
        .find(|o| o.act == "cast" && o.card == Some(i64::from(card)))
        .map(|o| o.id)
}

enum Act {
    Default,
    Pick(u32),
    Stop,
}

fn step_until(
    s: &mut Session<RealBook>,
    told: &mut Told,
    mut choose: impl FnMut(&mut Session<RealBook>, u8, &Ask) -> Act,
) -> (u8, Ask) {
    let mut cur = drain(s, told).expect("initial decision");
    for _ in 0..500 {
        let (seat, ref a) = cur;
        let id = match choose(s, seat, a) {
            Act::Stop => return cur,
            Act::Default => pick_default(a),
            Act::Pick(id) => id,
        };
        s.answer(seat, &Answer { tag: a.tag, ids: vec![id] })
            .unwrap_or_else(|e| panic!("seat {seat} kind={} tag={} id={id}: {}", a.kind, a.tag, e.reason()));
        cur = match drain(s, told) {
            Some(next) => next,
            None => return cur,
        };
    }
    panic!("step_until exceeded 500 steps");
}

struct Norm {
    map: std::collections::BTreeMap<i64, String>,
    next: usize,
}

impl Norm {
    fn new() -> Self {
        Self {
            map: std::collections::BTreeMap::new(),
            next: 68,
        }
    }

    fn tag_drawn(&mut self, n: i64) -> String {
        if let Some(s) = self.map.get(&n) {
            return s.clone();
        }
        let s = format!("#{}", self.next);
        self.next += 1;
        self.map.insert(n, s.clone());
        s
    }

    fn norm_id(&mut self, raw: u32) -> Value {
        match legal_operand::decode(raw) {
            Action::Attack { slot, target } => {
                let s = if i64::from(slot) >= SLOTS {
                    self.tag_drawn(i64::from(slot))
                } else {
                    slot.to_string()
                };
                let t = match target {
                    Ref::Seat(q) => format!("s{q}"),
                    Ref::Object(o) => {
                        if i64::from(o) >= SLOTS {
                            self.tag_drawn(i64::from(o))
                        } else {
                            format!("o{o}")
                        }
                    }
                };
                Value::Str(format!("atk:{s}->{t}"))
            }
            _ => Value::Int(i64::from(raw)),
        }
    }

    fn walk(&mut self, v: &Value, key: Option<&str>) -> Value {
        match v {
            Value::Null | Value::Bool(_) | Value::Str(_) | Value::Uint(_) | Value::Num(_) => v.clone(),
            Value::Int(n) => {
                if matches!(key, Some("o" | "was" | "with" | "src")) && *n >= SLOTS {
                    Value::Str(self.tag_drawn(*n))
                } else {
                    Value::Int(*n)
                }
            }
            Value::Arr(xs) => Value::Arr(xs.iter().map(|x| self.walk(x, None)).collect()),
            Value::Obj(members) => {
                let is_opt = members.iter().any(|(k, _)| k == "act");
                let mut out = Vec::with_capacity(members.len());
                for (k, val) in members {
                    let nv = if is_opt && k == "id" {
                        if let Value::Int(raw) = val {
                            self.norm_id(*raw as u32)
                        } else {
                            self.walk(val, Some(k))
                        }
                    } else {
                        self.walk(val, Some(k))
                    };
                    out.push((k.clone(), nv));
                }
                Value::Obj(out)
            }
        }
    }

    fn normalize(&mut self, lines: &[String]) -> Vec<Value> {
        lines
            .iter()
            .map(|l| {
                let v = wire::read(l).unwrap_or_else(|e| panic!("bad json {e}: {l}"));
                self.walk(&v, None)
            })
            .collect()
    }
}

/// Sets up Seat 0 on turn 5 `DeclareAttackers` with 2 or 3 attackers (including drawn `FREE`).
fn setup_buffered_attack(three: bool, seed: u64, viewer: u8) -> (Session<RealBook>, Told, Ask) {
    let mut decks = vec![vec![PLAIN; 12]; N];
    if three {
        decks[0] = vec![TUCK, FREE, THIRD, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
    } else {
        decks[0] = vec![TUCK, FREE, PLAIN, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
    }
    let mut s = start_with(decks.clone(), decks, seed, viewer);
    let mut told = Told::default();
    let seq: Vec<u16> = if three {
        vec![FREE, TUCK, OTHER, THIRD, FREE]
    } else {
        vec![FREE, TUCK, OTHER, FREE]
    };
    let mut script = seq.into_iter().peekable();
    let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
        if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
            return Act::Stop;
        }
        if seat == 0
            && a.turn == 1
            && let Some(&c) = script.peek()
            && let Some(id) = cast_id(a, c)
        {
            script.next();
            return Act::Pick(id);
        }
        Act::Default
    });
    (s, told, a)
}

fn find_atk(a: &Ask, card: u16, target_seat: i64) -> u32 {
    a.options
        .iter()
        .find(|o| {
            o.act == "attack"
                && o.card == Some(i64::from(card))
                && o.target_seat == Some(target_seat)
        })
        .unwrap_or_else(|| panic!("no attack card={card} target={target_seat} in {:?}", a.options))
        .id
}

fn find_done(a: &Ask) -> u32 {
    a.options
        .iter()
        .find(|o| o.act == "done")
        .expect("done option")
        .id
}

// ============================================================================
// R3-01: Buffered attack chain refused at its LAST step (after buffering 2 attackers)
// ============================================================================
#[test]
fn r3_01_chain_refused_at_last_step() {
    let (mut s, mut told, a) = setup_buffered_attack(true, 11, PUBLIC);
    let atk_other = find_atk(&a, OTHER, 1);
    let atk_third = find_atk(&a, THIRD, 2);
    let tag_before = s.tag().expect("tag");
    let wait_before = s.waiting(0);
    let ans_before = s.answers().len();

    let err = s
        .answer_chain(
            0,
            tag_before,
            &[vec![atk_other], vec![atk_third], vec![0xDEAD_BEEF]],
        )
        .expect_err("chain refused at last step");
    assert!(matches!(err, Refusal::NotListed { id: 0xDEAD_BEEF }));
    assert_eq!(s.tag(), Some(tag_before), "tag must be restored");
    assert_eq!(s.waiting(0), wait_before, "no decision line emitted on refusal");
    assert_eq!(s.answers().len(), ans_before, "no answer recorded on refusal");

    // Resync must show NO `given` and all 3 attackers (9 attack options) still available!
    let dec = s.resync(0).pop().expect("resync dec");
    let v = wire::read(&dec).expect("json");
    assert!(v.get("given").is_none(), "refused chain must leave no `given`: {dec}");
    let ask = wire::read_ask(&v).expect("ask");
    let atk_count = ask.options.iter().filter(|o| o.act == "attack").count();
    assert_eq!(atk_count, 9, "all 3 attackers * 3 opponents still listed");

    // Afterwards, a valid declaration still succeeds cleanly.
    let atk_free = find_atk(&ask, FREE, 3);
    s.answer_chain(
        0,
        ask.tag,
        &[vec![atk_other], vec![atk_third], vec![atk_free]],
    )
    .expect("valid chain after refusal");
    step_until(&mut s, &mut told, |_, _, a| {
        if a.turn > 5 { Act::Stop } else { Act::Default }
    });
    assert_eq!(s.life(), [20, 19, 19, 19], "all 3 attackers dealt 1 damage each");
}

// ============================================================================
// R3-02: Buffered attack chain that ends the declaration (auto-flush, done, trailing group)
// ============================================================================
#[test]
fn r3_02_chain_ends_declaration() {
    // 2a: Auto-flush on last attacker with trailing extra group ignored after flush.
    {
        let (mut s, mut told, a) = setup_buffered_attack(false, 11, PUBLIC);
        let atk_other = find_atk(&a, OTHER, 1);
        let atk_free = find_atk(&a, FREE, 2);
        let done = find_done(&a);
        let applied = s
            .answer_chain(0, a.tag, &[vec![atk_other], vec![atk_free], vec![done]])
            .expect("auto-flush chain");
        assert_eq!(applied, 2, "flushed after 2nd attacker, trailing done ignored");
        assert_ne!(
            s.posed().map(|p| p.decision.kind),
            Some(gx_core::control::DecisionKind::DeclareAttackers),
            "left DeclareAttackers"
        );
        step_until(&mut s, &mut told, |_, _, a| {
            if a.turn > 5 { Act::Stop } else { Act::Default }
        });
        assert_eq!(s.life(), [20, 19, 19, 20]);
    }

    // 2b: Explicit `[vec![atk_other], vec![done]]` flushes with only 1 attacker.
    {
        let (mut s, mut told, a) = setup_buffered_attack(false, 11, PUBLIC);
        let atk_other = find_atk(&a, OTHER, 1);
        let done = find_done(&a);
        let applied = s
            .answer_chain(0, a.tag, &[vec![atk_other], vec![done]])
            .expect("done-flush chain");
        assert_eq!(applied, 2);
        step_until(&mut s, &mut told, |_, _, a| {
            if a.turn > 5 { Act::Stop } else { Act::Default }
        });
        assert_eq!(s.life(), [20, 19, 20, 20], "only OTHER attacked Seat 1");
    }
}

// ============================================================================
// R3-03: Concede / seat leaves while attackers are buffered (declaring seat & target seat)
// ============================================================================
#[test]
fn r3_03_concede_leave_while_attackers_buffered() {
    // 3a: Declaring seat 0 concedes while 1 attacker is buffered.
    {
        let (mut s, mut told, a) = setup_buffered_attack(false, 11, PUBLIC);
        let atk_other = find_atk(&a, OTHER, 1);
        s.answer(0, &Answer { tag: a.tag, ids: vec![atk_other] })
            .expect("buffer OTHER");
        let _ = drain(&mut s, &mut told);
        s.concede(0).expect("seat 0 concedes mid-buffered-attack");
        assert_eq!(s.left() & 1, 1, "seat 0 has left");
        step_until(&mut s, &mut told, |_, _, a| {
            if a.turn > 6 { Act::Stop } else { Act::Default }
        });
        let export = s.export();
        let (book, names) = program();
        let rep = Session::replay(book, names, &export).expect("replay after seat 0 concede");
        assert_eq!(rep.chain(), s.chain(), "replay matches after declaring seat concedes");
    }

    // 3b: Target seat 1 concedes while Seat 0 has buffered `OTHER -> Seat 1`!
    // Under #433, another seat's concession during an open `DeclareAttackers` is deferred until
    // the declaration settles (`flush_deferred`), after which Seat 1 leaves and replay matches.
    {
        let (mut s, mut told, a) = setup_buffered_attack(false, 11, PUBLIC);
        let atk_other = find_atk(&a, OTHER, 1);
        s.answer(0, &Answer { tag: a.tag, ids: vec![atk_other] })
            .expect("buffer OTHER -> 1");
        let (_, a2) = drain(&mut s, &mut told).expect("dec 2");
        s.concede(1).expect("target seat 1 concedes mid-buffered-attack (deferred)");
        assert_eq!(s.left() & 2, 0, "seat 1 concession is deferred while DeclareAttackers is open");
        // Seat 0 finishes the buffered declaration; `flush_deferred` then applies Seat 1's leave.
        let f2 = find_atk(&a2, FREE, 2);
        s.answer(0, &Answer { tag: a2.tag, ids: vec![f2] })
            .expect("flush buffered attack with deferred concede");
        assert_eq!(s.left() & 2, 2, "seat 1 has left once DeclareAttackers settled");
        step_until(&mut s, &mut told, |_, _, a| {
            if a.turn > 5 { Act::Stop } else { Act::Default }
        });
        assert_eq!(s.life()[2], 19, "FREE hit Seat 2");
        let export = s.export();
        let (book, names) = program();
        let rep = Session::replay(book, names, &export).expect("replay after deferred target leave");
        assert_eq!(rep.chain(), s.chain());
    }
}

// ============================================================================
// R3-04: Save and resume while attackers are buffered
// ============================================================================
#[test]
fn r3_04_save_and_resume_while_attackers_buffered() {
    let (mut live, mut told_live, a) = setup_buffered_attack(false, 11, PUBLIC);
    let atk_other = find_atk(&a, OTHER, 1);
    live.answer(0, &Answer { tag: a.tag, ids: vec![atk_other] })
        .expect("buffer OTHER");
    let (_, a2) = drain(&mut live, &mut told_live).expect("dec 2");

    // Save mid-declaration and resume via `Session::replay`:
    let saved = live.export();
    let (book, names) = program();
    let mut resumed = Session::replay(book, names, &saved).expect("resume mid-attack");
    let res_dec = resumed.resync(0).pop().expect("resumed dec");
    let res_v = wire::read(&res_dec).expect("json");
    assert!(res_v.get("given").is_none(), "resumed session restarts declaration: {res_dec}");
    let res_ask = wire::read_ask(&res_v).expect("ask");
    assert_eq!(
        res_ask.options.iter().filter(|o| o.act == "attack").count(),
        6,
        "resumed session offers both attackers"
    );

    // Finish the same declaration on both live and resumed:
    let atk_free_live = find_atk(&a2, FREE, 2);
    live.answer(0, &Answer { tag: a2.tag, ids: vec![atk_free_live] })
        .expect("live flush");

    let atk_other_res = find_atk(&res_ask, OTHER, 1);
    let atk_free_res = find_atk(&res_ask, FREE, 2);
    resumed
        .answer_chain(0, res_ask.tag, &[vec![atk_other_res], vec![atk_free_res]])
        .expect("resumed flush");

    assert_eq!(resumed.chain(), live.chain(), "resumed and live chains match");
    assert_eq!(resumed.answers(), live.answers(), "resumed and live answers match");
}

// ============================================================================
// R3-05: Two clients of one seat; second client sees `given` and finishes; first gets Stale
// ============================================================================
#[test]
fn r3_05_two_clients_same_seat_second_answers() {
    let (mut s, mut told, client_a_ask) = setup_buffered_attack(false, 11, PUBLIC);
    let atk_other = find_atk(&client_a_ask, OTHER, 1);
    let stale_tag = client_a_ask.tag;

    // Client A buffers OTHER -> Seat 1.
    s.answer(0, &Answer { tag: stale_tag, ids: vec![atk_other] })
        .expect("client A buffers OTHER");
    let _ = drain(&mut s, &mut told);

    // Client B joins/resyncs Seat 0 and inspects `given` + new tag.
    let b_dec = s.resync(0).pop().expect("client B resync dec");
    let b_v = wire::read(&b_dec).expect("json");
    let given = b_v.get("given").and_then(Value::arr).expect("client B sees `given`");
    assert_eq!(given.len(), 1);
    let b_ask = wire::read_ask(&b_v).expect("client B ask");
    assert_eq!(b_ask.tag, stale_tag + 1);

    // Client A tries to answer with its stale tag -> refused without corrupting `given`.
    let err = s
        .answer(0, &Answer { tag: stale_tag, ids: vec![find_done(&client_a_ask)] })
        .expect_err("stale client A refused");
    assert!(matches!(err, Refusal::Stale { want } if want == b_ask.tag));

    // Client B answers FREE -> Seat 2 with the fresh tag -> flushes both attackers!
    let atk_free = find_atk(&b_ask, FREE, 2);
    s.answer(0, &Answer { tag: b_ask.tag, ids: vec![atk_free] })
        .expect("client B flushes");
    step_until(&mut s, &mut told, |_, _, a| {
        if a.turn > 5 { Act::Stop } else { Act::Default }
    });
    assert_eq!(s.life(), [20, 19, 19, 20], "OTHER hit Seat 1, FREE hit Seat 2");
}

// ============================================================================
// R3-06: Neither other seats nor `view::ALL` (hides nothing) learn anything from `given`
// ============================================================================
#[test]
fn r3_06_given_not_leaked_to_other_seats_or_all_viewer() {
    let (mut s_buf, mut t_buf, a_buf) = setup_buffered_attack(false, 11, ALL);
    let (mut s_raw, mut t_raw, _) = setup_buffered_attack(false, 11, ALL);

    // Buffer OTHER -> Seat 1 in `s_buf` ONLY; leave `s_raw` unbuffered.
    let atk_other = find_atk(&a_buf, OTHER, 1);
    s_buf
        .answer(0, &Answer { tag: a_buf.tag, ids: vec![atk_other] })
        .expect("buffer OTHER");
    let _ = drain(&mut s_buf, &mut t_buf);
    let _ = drain(&mut s_raw, &mut t_raw);

    // Neither opponents (1, 2, 3) nor `view::ALL` received any new message or `given`:
    for seat in 1..N {
        assert_eq!(t_buf[seat], t_raw[seat], "seat {seat} live stream must not see buffered attack");
        let r_buf = s_buf.resync(seat as u8);
        let r_raw = s_raw.resync(seat as u8);
        assert_eq!(r_buf, r_raw, "seat {seat} resync must not see buffered attack");
        assert!(r_buf.iter().all(|l| !l.contains("\"given\"")), "seat {seat} must never see `given`");
    }
    assert_eq!(t_buf[N], t_raw[N], "view::ALL live stream must not see buffered attack");
    let w_buf = s_buf.resync_watch();
    let w_raw = s_raw.resync_watch();
    assert_eq!(w_buf, w_raw, "view::ALL resync must not see buffered attack");
    assert!(w_buf.iter().all(|l| !l.contains("\"given\"")), "view::ALL must never see `given`");
}

// ============================================================================
// R3-07: Cloaked attacker buffered (`given` uses drawn number; 2 worlds identical for opponents)
// ============================================================================
#[test]
fn r3_07_cloaked_card_attacker_two_worlds() {
    let run = |swap: bool| -> (Told, i64) {
        let mut decks = vec![vec![PLAIN; 14]; N];
        // TUCK sets `lost` for Seat 0 so Seat 0's cloaked cards get drawn numbers and buffer.
        decks[0][0] = TUCK;
        decks[0][1] = FREE;
        decks[0][2] = CLOAK2;
        (decks[0][9], decks[0][10]) = (MORPH_A, MORPH_B);
        let mut libs = decks.clone();
        if swap {
            libs[0].swap(9, 10);
        }
        let mut s = start_with(decks, libs, 11, PUBLIC);
        let mut told = Told::default();
        let mut script = [FREE, TUCK, CLOAK2].into_iter().peekable();
        let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
                return Act::Stop;
            }
            if seat == 0
                && a.turn == 1
                && let Some(&c) = script.peek()
                && let Some(id) = cast_id(a, c)
            {
                script.next();
                return Act::Pick(id);
            }
            Act::Default
        });
        // Buffer first cloaked attacker targeting Seat 1.
        let atk1 = a
            .options
            .iter()
            .find(|o| o.act == "attack" && o.target_seat == Some(1))
            .expect("cloaked atk 1")
            .id;
        s.answer(0, &Answer { tag: a.tag, ids: vec![atk1] }).expect("buf cloaked 1");
        let (_, a2) = drain(&mut s, &mut told).expect("dec 2");
        let last_dec = told[0].last().expect("dec line");
        let v = wire::read(last_dec).expect("json");
        let given = v.get("given").and_then(Value::arr).expect("given for cloaked attacker");
        assert_eq!(given.len(), 1);
        let given_o = given[0]
            .get("src")
            .and_then(|x| x.get("o"))
            .and_then(Value::int)
            .expect("given src.o");
        assert!(given_o >= SLOTS, "cloaked attacker in `given` must use drawn number, got {given_o}");

        // Flush second cloaked attacker targeting Seat 2.
        let atk2 = a2
            .options
            .iter()
            .find(|o| o.act == "attack" && o.target_seat == Some(2))
            .expect("cloaked atk 2")
            .id;
        s.answer(0, &Answer { tag: a2.tag, ids: vec![atk2] }).expect("flush cloaked 2");
        step_until(&mut s, &mut told, |_, _, a| {
            if a.turn > 5 { Act::Stop } else { Act::Default }
        });
        for q in 1..N as u8 {
            told[usize::from(q)].extend(s.resync(q));
        }
        told[N].extend(s.resync_watch());
        (told, given_o)
    };
    let (wa, _) = run(false);
    let (wb, _) = run(true);
    for who in [1usize, 2, 3, N] {
        assert_eq!(
            Norm::new().normalize(&wa[who]),
            Norm::new().normalize(&wb[who]),
            "cloaked attacker: reader {who} must not distinguish MORPH_A/MORPH_B"
        );
        for l in &wa[who] {
            assert!(!l.contains(&format!("\"card\":{MORPH_A}")), "reader {who} saw MORPH_A");
            assert!(!l.contains(&format!("\"card\":{MORPH_B}")), "reader {who} saw MORPH_B");
        }
    }
}

// ============================================================================
// R3-08: SearchSeat (Tree & Flat) with attack taxes AND "attacks if able" (MustAttack)
// ============================================================================
#[test]
fn r3_08_search_seat_attack_tax_and_must_attack() {
    for spec in ["search[strategy=tree;sims=4]", "search[strategy=flat;sims=4]"] {
        // 8a: Attack tax (TAX_ENCHANT on Seat 1) + drawn FREE + OTHER + THIRD.
        {
            let mut decks = vec![vec![PLAIN; 12]; N];
            decks[0] = vec![TUCK, FREE, THIRD, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
            decks[1][2] = TAX_ENCHANT;
            let mut s = start_with(decks.clone(), decks, 11, PUBLIC);
            let mut told = Told::default();
            let mut s0 = [FREE, TUCK, OTHER, THIRD, FREE].into_iter().peekable();
            let mut s1_tax = false;
            step_until(&mut s, &mut told, |_, seat, a| {
                if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
                    return Act::Stop;
                }
                if seat == 0 && a.turn == 1 && let Some(&c) = s0.peek() && let Some(id) = cast_id(a, c) {
                    s0.next();
                    return Act::Pick(id);
                }
                if seat == 1 && a.turn == 2 && !s1_tax && let Some(id) = cast_id(a, TAX_ENCHANT) {
                    s1_tax = true;
                    return Act::Pick(id);
                }
                Act::Default
            });
            let Policy::Search(mut seat0) =
                Policy::search(spec, &SearchCaps::DEFAULT, 77, 0).expect("search")
            else {
                panic!("expected search");
            };
            for step in 0..8 {
                let Some(p) = s.posed() else { break };
                if p.decision.answerer != 0
                    || p.decision.kind != gx_core::control::DecisionKind::DeclareAttackers
                {
                    break;
                }
                let ans = s.search_choose(0, &mut seat0).expect("search_choose tax");
                s.answer_codes(0, &ans)
                    .unwrap_or_else(|e| panic!("{spec} tax step {step}: {}", e.reason()));
            }
            assert_ne!(
                s.posed().map(|p| p.decision.kind),
                Some(gx_core::control::DecisionKind::DeclareAttackers),
                "{spec} tax must finish DeclareAttackers"
            );
        }

        // 8b: MustAttack (`MUST_ATK` + drawn `FREE` + `OTHER`) with buffered DeclareAttackers.
        {
            let mut decks = vec![vec![PLAIN; 12]; N];
            decks[0] = vec![TUCK, FREE, OTHER, PLAIN, PLAIN, MUST_ATK, PLAIN, PLAIN, FREE, FREE];
            let mut s = start_with(decks.clone(), decks, 11, PUBLIC);
            let mut told = Told::default();
            let mut s0 = [FREE, TUCK, MUST_ATK, OTHER, FREE].into_iter().peekable();
            step_until(&mut s, &mut told, |_, seat, a| {
                if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
                    return Act::Stop;
                }
                if seat == 0 && a.turn == 1 && let Some(&c) = s0.peek() && let Some(id) = cast_id(a, c) {
                    s0.next();
                    return Act::Pick(id);
                }
                Act::Default
            });
            let Policy::Search(mut seat0) =
                Policy::search(spec, &SearchCaps::DEFAULT, 77, 0).expect("search")
            else {
                panic!("expected search");
            };
            for step in 0..8 {
                let Some(p) = s.posed() else { break };
                if p.decision.answerer != 0
                    || p.decision.kind != gx_core::control::DecisionKind::DeclareAttackers
                {
                    break;
                }
                let ans = s.search_choose(0, &mut seat0).expect("search_choose must");
                s.answer_codes(0, &ans)
                    .unwrap_or_else(|e| panic!("{spec} must_atk step {step}: {}", e.reason()));
            }
            assert_ne!(
                s.posed().map(|p| p.decision.kind),
                Some(gx_core::control::DecisionKind::DeclareAttackers),
                "{spec} must_atk must finish DeclareAttackers"
            );
            step_until(&mut s, &mut told, |_, _, a| {
                if a.turn > 5 { Act::Stop } else { Act::Default }
            });
            let dmg: i32 = s.life()[1..].iter().map(|&l| 20 - l).sum();
            assert!(dmg >= 1, "{spec}: MUST_ATK had to attack and deal >= 1 damage, got {dmg}");
        }
    }
}

// ============================================================================
// R3-09: Replay of recorded game with `random` native seat matches live game + continuation
// ============================================================================
#[test]
fn r3_09_random_seat_replay_matches_live_game() {
    for seed in [11u64, 23, 37] {
        let (mut live, mut told, _) = setup_buffered_attack(true, seed, PUBLIC);
        let mut bot_live = registry::baseline("random").expect("random");
        gx_policy::Policy::reset(&mut bot_live, seed, 0);

        // Drive buffered DeclareAttackers with `random` bot.
        for _ in 0..8 {
            let Some(p) = live.posed() else { break };
            if p.decision.answerer != 0
                || p.decision.kind != gx_core::control::DecisionKind::DeclareAttackers
            {
                break;
            }
            let ans = live.native_choose(0, &mut bot_live).expect("random live");
            live.answer_codes(0, &ans).expect("random ans");
        }
        let export = live.export();
        let (book, names) = program();
        let mut replayed = Session::replay(book, names, &export).expect("replay random game");
        assert_eq!(replayed.chain(), live.chain(), "seed {seed}: replay chain matches");
        assert_eq!(replayed.answers(), live.answers(), "seed {seed}: replay answers match");
        assert_eq!(replayed.life(), live.life(), "seed {seed}: replay life matches");

        // Continue BOTH `live` and `replayed` for 20 more decisions using `random` on Seat 0
        // (checks that `ordinals[0]` after replay matches `live`!).
        let mut bot_rep = registry::baseline("random").expect("random");
        gx_policy::Policy::reset(&mut bot_rep, seed, 0);
        for step in 0..20 {
            let Some(p_live) = live.posed() else { break };
            let seat = p_live.decision.answerer;
            if seat == 0 {
                let al = live.native_choose(0, &mut bot_live).expect("live rand");
                let ar = replayed.native_choose(0, &mut bot_rep).expect("rep rand");
                assert_eq!(al.ids, ar.ids, "seed {seed} step {step}: random continuation diverged");
                live.answer_codes(0, &al).expect("live cont");
                replayed.answer_codes(0, &ar).expect("rep cont");
            } else {
                let id = p_live
                    .codes
                    .iter()
                    .copied()
                    .find(|&c| matches!(legal_operand::decode(c), Action::Pass | Action::Done))
                    .unwrap_or(p_live.codes[0]);
                let tl = live.tag().unwrap();
                let tr = replayed.tag().unwrap();
                live.answer_codes(seat, &Answer { tag: tl, ids: vec![id] }).expect("live opp");
                replayed.answer_codes(seat, &Answer { tag: tr, ids: vec![id] }).expect("rep opp");
            }
        }
        let _ = drain(&mut live, &mut told);
        assert_eq!(replayed.chain(), live.chain(), "seed {seed}: continuation chain matches");
    }
}
