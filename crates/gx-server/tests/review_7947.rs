// card-data: none (every card is invented in the IR)
//! Independent review tests for #7947 (reader 153): two-world line-by-line comparisons across
//! four seats and the public spectator, covering simultaneous triggers of three players,
//! triggers from hand and graveyard, two alike triggers, triggers whose source left, draws of
//! two and three cards, mid-question reconnects, departing players, face-down cards, attack
//! declarations, record/replay/resync, and many-trigger scaling.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::legal::operand::{self as legal_operand, Action, OBJECT_BASE, Ref};
use gx_front::ir::ability::{Ability, Step, TriggerEvent};
use gx_front::ir::card::Card;
use gx_front::ir::change::Change;
use gx_front::ir::continuous::{Continuous, Duration};
use gx_front::ir::cost::ManaCost;
use gx_front::ir::effect::{
    Body, Destination, Effect, KeywordAct, ManifestKind, Players, Recipient, Target, TargetKind,
};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::keyword::Keyword;
use gx_front::ir::library::Library;
use gx_front::ir::scoped::{ScopeZone, Scoped};
use gx_front::ir::value::Value as Num;
use gx_front::json::Value;
use gx_front::lower::Lowered;
use gx_server::deal::Deal;
use gx_server::record::{self, FileSink, Header, Pins};
use gx_server::session::{Answer, N, Session, Setup};
use gx_server::view::PUBLIC;
use gx_server::wire::{self, Ask};

const PLAIN: u16 = 1;
const FREE: u16 = 2;
const OTHER: u16 = 3;
/// Exile top face down, move target creature to library top, shuffle, draw 1 (pos 0 = slot 1).
const TUCK: u16 = 4;
/// Same as TUCK, putting target on library bottom before shuffle (pos 0 = slot 9).
const TUCK_BOT: u16 = 5;
/// Exile top face down, move target creature to library top, shuffle (no draw).
const TUCK_ND: u16 = 6;
/// Same as TUCK_ND, putting target on library bottom before shuffle (no draw).
const TUCK_ND_BOT: u16 = 7;
const DRAW2: u16 = 8;
const DRAW3: u16 = 9;
const STEAL: u16 = 10;
const WRATH: u16 = 11;
const DOWN: u16 = 12;
const TRIG_A: u16 = 13;
const TRIG_B: u16 = 14;
const TRIG_C: u16 = 15;
const GY_TRIG: u16 = 16;
const MIRACLE_CARD: u16 = 17;
const DRAW_TRIG: u16 = 18;
const DIES_A: u16 = 19;
const DIES_B: u16 = 20;
const LTB_A: u16 = 21;
const ETB_TRIG: u16 = 22;
const MULTI_TRIG: u16 = 23;

const SLOTS: i64 = 160 * N as i64;
const CARD_COUNT: usize = 23;

type Told = [Vec<String>; N + 1];

enum Act {
    Stop,
    Pick(u32),
    Default,
}

fn plain_creature(id: &str, generic: u8, abilities: Vec<Ability>) -> Lowered {
    Lowered {
        oracle_id: id.into(),
        card: Card {
            types: vec![CardType::Creature],
            cost: Some(ManaCost {
                generic,
                ..ManaCost::default()
            }),
            pt: Some((1, 1)),
            abilities,
            ..Card::default()
        },
        ..Default::default()
    }
}

fn sorcery(
    id: &str,
    generic: u8,
    effects: Vec<Effect>,
    targets: Vec<Target>,
    extra: Vec<Ability>,
) -> Lowered {
    let mut abilities = vec![Ability::Spell(Body {
        effects,
        targets,
        ..Default::default()
    })];
    abilities.extend(extra);
    Lowered {
        oracle_id: id.into(),
        card: Card {
            types: vec![CardType::Sorcery],
            cost: Some(ManaCost {
                generic,
                ..ManaCost::default()
            }),
            pt: None,
            abilities,
            ..Card::default()
        },
        ..Default::default()
    }
}

fn gain1() -> Body {
    Body {
        effects: vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), Num::Fixed(1))],
        ..Default::default()
    }
}

fn book() -> RealBook {
    let creature_target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let tuck_eff = |dest, draw: bool| {
        let mut v = vec![
            Effect::Library(Box::new(Library::ExileTopFaceDown {
                player: PlayerRef::You,
                n: Num::Fixed(1),
            })),
            Effect::Move(ObjSet::One(ObjRef::Target(0)), dest),
            Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(PlayerRef::You)))),
        ];
        if draw {
            v.push(Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(1)));
        }
        v
    };
    let steal = Effect::Continuous(Continuous {
        duration: Duration::Indefinite,
        changes: vec![Change::Control],
        on: Recipient::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        }),
    });
    let wrath = Effect::Destroy(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    });
    let down = Effect::KeywordAct(Box::new(KeywordAct::Manifest {
        who: PlayerRef::You,
        library: None,
        kind: ManifestKind::Manifest,
        count: Num::Fixed(2),
    }));
    let upkeep = || Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::All,
        },
        body: gain1(),
    };
    let gy_upkeep = Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Graveyard,
        cycling: false,
        ability: upkeep(),
        reinforce: false,
    }));
    let dies_self = || Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: gain1(),
    };
    let ltb_self = Ability::Triggered {
        event: TriggerEvent::Leaves(Filter::SameObject(ObjRef::Source)),
        body: gain1(),
    };
    let draw_trig = Ability::Triggered {
        event: TriggerEvent::Draws(PlayerSet::One(PlayerRef::You)),
        body: gain1(),
    };
    let etb_trig = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::Type(CardType::Creature),
        },
        body: gain1(),
    };

    RealBook::of(&[
        &plain_creature("r153-plain", 9, vec![]),
        &plain_creature("r153-free", 0, vec![]),
        &plain_creature("r153-other", 0, vec![]),
        &sorcery(
            "r153-tuck",
            0,
            tuck_eff(Destination::LibraryTop, true),
            vec![creature_target.clone()],
            vec![],
        ),
        &sorcery(
            "r153-tuck-bot",
            0,
            tuck_eff(Destination::LibraryBottom, true),
            vec![creature_target.clone()],
            vec![],
        ),
        &sorcery(
            "r153-tuck-nd",
            0,
            tuck_eff(Destination::LibraryTop, false),
            vec![creature_target.clone()],
            vec![],
        ),
        &sorcery(
            "r153-tuck-nd-bot",
            0,
            tuck_eff(Destination::LibraryBottom, false),
            vec![creature_target],
            vec![],
        ),
        &sorcery(
            "r153-draw2",
            0,
            vec![Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(2))],
            vec![],
            vec![],
        ),
        &sorcery(
            "r153-draw3",
            0,
            vec![Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(3))],
            vec![],
            vec![],
        ),
        &sorcery("r153-steal", 0, vec![steal], vec![], vec![]),
        &sorcery("r153-wrath", 0, vec![wrath], vec![], vec![]),
        &sorcery("r153-down", 0, vec![down], vec![], vec![]),
        &plain_creature("r153-trig-a", 0, vec![upkeep()]),
        &plain_creature("r153-trig-b", 0, vec![upkeep()]),
        &plain_creature("r153-trig-c", 0, vec![upkeep()]),
        &plain_creature("r153-gy-trig", 0, vec![gy_upkeep]),
        &sorcery(
            "r153-miracle",
            9,
            vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), Num::Fixed(1))],
            vec![],
            vec![Ability::Keyword(Keyword::Miracle(ManaCost::default()))],
        ),
        &plain_creature("r153-draw-trig", 0, vec![draw_trig]),
        &plain_creature("r153-dies-a", 0, vec![dies_self()]),
        &plain_creature("r153-dies-b", 0, vec![dies_self()]),
        &plain_creature("r153-ltb-a", 0, vec![ltb_self]),
        &plain_creature("r153-etb-trig", 0, vec![etb_trig]),
        &plain_creature("r153-multi-trig", 0, vec![upkeep(), upkeep(), upkeep()]),
    ])
    .unwrap_or_else(|e| panic!("{e}"))
}

fn start_with(
    decks: Vec<Vec<u16>>,
    libraries: Vec<Vec<u16>>,
    deal_seed: u64,
    game_seed: u64,
) -> Session<RealBook> {
    let setup = Setup {
        decks,
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 2,
        seed: game_seed,
        mask: 0x5153_7947,
        deal: Some(Deal {
            seed: deal_seed,
            toss: 0,
            libraries,
        }),
        ..Default::default()
    };
    let mut s = Session::new(book(), vec![String::new(); CARD_COUNT], setup)
        .unwrap_or_else(|e| panic!("{e}"));
    s.watch(PUBLIC).unwrap_or_else(|e| panic!("{e}"));
    s
}

fn drain(s: &mut Session<RealBook>, told: &mut Told) -> Option<(u8, Ask)> {
    let mut ask = None;
    for seat in 0..N as u8 {
        for line in s.take_out(seat) {
            let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
            if wire::kind(&v) == "decision" {
                ask = Some((seat, wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"))));
            }
            told[usize::from(seat)].push(line);
        }
    }
    told[N].extend(s.take_watch());
    ask
}

fn step_until(
    s: &mut Session<RealBook>,
    told: &mut Told,
    mut on_ask: impl FnMut(&mut Session<RealBook>, u8, &Ask) -> Act,
) -> (u8, Ask) {
    for _ in 0..600 {
        let Some((seat, a)) = drain(s, told) else {
            panic!("game ended before stop condition");
        };
        let id = match on_ask(s, seat, &a) {
            Act::Stop => return (seat, a),
            Act::Pick(id) => id,
            Act::Default => {
                let default = |w: &str| a.options.iter().find(|o| o.act == w).map(|o| o.id);
                ["keep", "choose", "done", "pass"]
                    .into_iter()
                    .find_map(default)
                    .unwrap_or_else(|| a.options[0].id)
            }
        };
        s.answer(seat, &Answer { tag: a.tag, ids: vec![id] })
            .unwrap_or_else(|e| panic!("seat {seat} ({}): {}", a.kind, e.reason()));
    }
    panic!("step limit reached");
}

fn cast_id(a: &Ask, card: u16) -> Option<u32> {
    (a.kind == "priority" && a.stack == 0)
        .then(|| {
            a.options
                .iter()
                .find(|o| o.act == "cast" && o.card == Some(i64::from(card)))
                .map(|o| o.id)
        })
        .flatten()
}

fn drawn_subject_slot(s: &Session<RealBook>) -> Option<u16> {
    s.posed()?.codes.iter().find_map(|&c| match legal_operand::decode(c) {
        Action::Cast { slot, .. } if matches!(slot, 1 | 9) => Some(slot),
        _ => None,
    })
}

/// JSON-aware stream normalizer: maps drawn object numbers (>= SLOTS) to `#0, #1, ...` in order of
/// first appearance, including inside encoded option ids (NEVER normalizing `order` row numbers,
/// counts, tags, seqs, or array/object order). Optionally aliases `TUCK_BOT -> TUCK` and
/// `TUCK_ND_BOT -> TUCK_ND` on card ids (because D20's `permute_library` keeps slot positions fixed
/// under shuffle, so `LibraryTop` vs `LibraryBottom` is the engine setup that puts slot 1 vs slot 9
/// at position 0 of the library).
struct Norm {
    met: Vec<i64>,
    alias_tuck: bool,
}

impl Norm {
    fn new(alias_tuck: bool) -> Self {
        Self {
            met: Vec::new(),
            alias_tuck,
        }
    }

    fn tag_drawn(&mut self, n: i64) -> String {
        let at = self.met.iter().position(|&m| m == n).unwrap_or_else(|| {
            self.met.push(n);
            self.met.len() - 1
        });
        format!("#{at}")
    }

    fn maybe_obj(&mut self, n: i64) -> Value {
        if n >= SLOTS {
            Value::Str(self.tag_drawn(n))
        } else {
            Value::Int(n)
        }
    }

    fn alias_card(&self, n: i64) -> i64 {
        if !self.alias_tuck {
            return n;
        }
        if n == i64::from(TUCK_BOT) {
            i64::from(TUCK)
        } else if n == i64::from(TUCK_ND_BOT) {
            i64::from(TUCK_ND)
        } else {
            n
        }
    }

    fn norm_id(&mut self, raw: u32, act: &str, opt_members: &[(String, Value)]) -> Value {
        if act == "order" {
            return Value::Int(i64::from(raw));
        }
        let decoded = legal_operand::decode(raw);
        let fmt_slot = |this: &mut Self, slot: u16| -> String {
            if i64::from(slot) >= SLOTS {
                this.tag_drawn(i64::from(slot))
            } else {
                slot.to_string()
            }
        };
        match decoded {
            Action::Cast { slot, .. }
            | Action::PlayLand { slot, .. }
            | Action::Activate { slot, .. }
            | Action::Mana { slot, .. }
            | Action::TurnFaceUp { slot }
            | Action::Suspend { slot }
            | Action::Foretell { slot }
            | Action::Plot { slot }
            | Action::EndEffect { slot } => {
                if i64::from(slot) >= SLOTS {
                    let cleared = raw - (u32::from(slot) << 8);
                    let s = fmt_slot(self, slot);
                    Value::Str(format!("id:{cleared:#x}:{s}"))
                } else {
                    Value::Int(i64::from(raw))
                }
            }
            Action::Attack { slot, target } => {
                let s_drawn = i64::from(slot) >= SLOTS;
                let t_drawn = matches!(target, Ref::Object(t) if i64::from(t) >= SLOTS);
                if s_drawn || t_drawn {
                    let s = fmt_slot(self, slot);
                    let t = match target {
                        Ref::Seat(q) => format!("seat:{q}"),
                        Ref::Object(o) => fmt_slot(self, o),
                    };
                    Value::Str(format!("atk:{s}->{t}"))
                } else {
                    Value::Int(i64::from(raw))
                }
            }
            Action::Block { slot, attacker_row } => {
                if i64::from(slot) >= SLOTS {
                    let s = fmt_slot(self, slot);
                    Value::Str(format!("blk:{s}->row:{attacker_row}"))
                } else {
                    Value::Int(i64::from(raw))
                }
            }
            Action::Choose { n } => {
                let has_obj = opt_members.iter().any(|(k, _)| k == "src" || k == "target");
                if has_obj && i64::from(n) >= SLOTS {
                    let base = if i64::from(n) >= SLOTS + i64::from(OBJECT_BASE) {
                        i64::from(OBJECT_BASE)
                    } else {
                        0
                    };
                    let obj = i64::from(n) - base;
                    if obj >= SLOTS {
                        let s = self.tag_drawn(obj);
                        return Value::Str(format!("choose:{base}+{s}"));
                    }
                }
                Value::Int(i64::from(raw))
            }
            _ => Value::Int(i64::from(raw)),
        }
    }

    fn walk(&mut self, v: &Value, key: Option<&str>) -> Value {
        match v {
            Value::Null | Value::Bool(_) | Value::Num(_) | Value::Str(_) | Value::Uint(_) => v.clone(),
            Value::Int(n) => match key {
                Some("o" | "was" | "att" | "src") => self.maybe_obj(*n),
                Some("card") => Value::Int(self.alias_card(*n)),
                _ => Value::Int(*n),
            },
            Value::Arr(items) => {
                if key == Some("blk") {
                    Value::Arr(
                        items
                            .iter()
                            .map(|x| match x {
                                Value::Int(n) => self.maybe_obj(*n),
                                other => self.walk(other, None),
                            })
                            .collect(),
                    )
                } else if key == Some("defs") {
                    Value::Arr(
                        items
                            .iter()
                            .map(|x| match x {
                                Value::Obj(ms) => Value::Obj(
                                    ms.iter()
                                        .map(|(k, val)| {
                                            if k == "id" && let Value::Int(id) = val {
                                                (k.clone(), Value::Int(self.alias_card(*id)))
                                            } else {
                                                (k.clone(), self.walk(val, Some(k)))
                                            }
                                        })
                                        .collect(),
                                ),
                                other => self.walk(other, None),
                            })
                            .collect(),
                    )
                } else {
                    Value::Arr(items.iter().map(|x| self.walk(x, None)).collect())
                }
            }
            Value::Obj(members) => {
                let act = members
                    .iter()
                    .find(|(k, _)| k == "act")
                    .and_then(|(_, v)| v.str());
                let mut out = Vec::with_capacity(members.len());
                for (k, val) in members {
                    let nv = if let Some(act_name) = act {
                        if k == "id" {
                            if let Value::Int(raw) = val {
                                self.norm_id(*raw as u32, act_name, members)
                            } else {
                                self.walk(val, Some(k))
                            }
                        } else if k == "n" && act_name == "choose" {
                            let has_obj = members.iter().any(|(mk, _)| mk == "src" || mk == "target");
                            if has_obj && let Value::Int(n) = val {
                                let base = if *n >= SLOTS + i64::from(OBJECT_BASE) {
                                    i64::from(OBJECT_BASE)
                                } else {
                                    0
                                };
                                if *n - base >= SLOTS {
                                    Value::Str(format!("n:{base}+{}", self.tag_drawn(*n - base)))
                                } else {
                                    Value::Int(*n)
                                }
                            } else {
                                self.walk(val, Some(k))
                            }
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

fn assert_worlds_equal(label: &str, a: &Told, b: &Told, readers: &[usize], alias_tuck: bool) {
    for &who in readers {
        let mut na = Norm::new(alias_tuck);
        let mut nb = Norm::new(alias_tuck);
        let va = na.normalize(&a[who]);
        let vb = nb.normalize(&b[who]);
        assert_eq!(
            va.len(),
            vb.len(),
            "{label}: reader {who} message count differs ({} vs {})",
            va.len(),
            vb.len()
        );
        for (i, (la, lb)) in va.iter().zip(vb.iter()).enumerate() {
            assert_eq!(
                la, lb,
                "{label}: reader {who} differs at line {i}\nRAW A: {}\nRAW B: {}",
                a[who][i], b[who][i]
            );
        }
    }
}

fn stack_srcs(s: &mut Session<RealBook>, seat: u8) -> Vec<i64> {
    let view = s.resync(seat)[0].clone();
    let v = wire::read(&view).expect("json");
    let zones = v
        .get("view")
        .and_then(|v| v.get("zones"))
        .and_then(Value::arr)
        .expect("zones");
    let stack = zones
        .iter()
        .find(|z| z.get("z").and_then(Value::str) == Some("stack"))
        .and_then(|z| z.get("objs"))
        .and_then(Value::arr)
        .expect("stack objs");
    stack
        .iter()
        .filter_map(|o| o.get("src").and_then(Value::int))
        .collect()
}

// ============================================================================
// CHECK 1: Triggers of THREE players at once (drawn own card + 2 other seats)
// ============================================================================
#[test]
fn check_01_triggers_of_three_players_at_once() {
    let play_world = |tuck: u16, want_slot: u16, pick_s0: [usize; 2]| -> Told {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, TRIG_A, PLAIN, PLAIN, PLAIN, TRIG_B, TRIG_C, PLAIN, TRIG_A, TRIG_A];
        decks[1][2] = TRIG_B;
        decks[1][3] = TRIG_C;
        decks[2][2] = TRIG_B;
        decks[2][3] = TRIG_C;
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut s0_script = [TRIG_A, tuck, TRIG_B, TRIG_C, TRIG_A].into_iter().peekable();
        let mut s1_script = [TRIG_B, TRIG_C].into_iter().peekable();
        let mut s2_script = [TRIG_B, TRIG_C].into_iter().peekable();
        let mut s0_picks = pick_s0.into_iter();
        let mut trig_seats = Vec::new();
        let mut verified_slot = false;

        step_until(&mut s, &mut told, |s, seat, a| {
            if seat == 0 && a.turn == 5 && a.kind == "priority" && a.stack == 7 {
                return Act::Stop;
            }
            if !verified_slot && seat == 0 && s0_script.peek() == Some(&TRIG_B) && a.kind == "priority" && a.stack == 0 {
                assert_eq!(drawn_subject_slot(s), Some(want_slot), "tuck {tuck}");
                verified_slot = true;
            }
            if a.kind == "trigger_order" {
                trig_seats.push(seat);
                let ns: Vec<Option<i64>> = a.options.iter().map(|o| o.n).collect();
                let want: Vec<Option<i64>> = (0..a.options.len() as i64).map(Some).collect();
                assert_eq!(ns, want, "seat {seat} trigger_order n must be 0..len");
                if seat == 0 && a.turn == 5 {
                    let idx = s0_picks.next().unwrap_or(0);
                    return Act::Pick(a.options[idx].id);
                }
                if seat == 0 {
                    return Act::Pick(a.options[0].id);
                }
                return Act::Pick(a.options[1].id);
            }
            if seat == 0 && a.turn == 1 {
                if let Some(&c) = s0_script.peek() && let Some(id) = cast_id(a, c) {
                    s0_script.next();
                    return Act::Pick(id);
                }
            } else if seat == 1 && a.turn == 2 {
                if let Some(&c) = s1_script.peek() && let Some(id) = cast_id(a, c) {
                    s1_script.next();
                    return Act::Pick(id);
                }
            } else if seat == 2 && a.turn == 3
                && let Some(&c) = s2_script.peek() && let Some(id) = cast_id(a, c) {
                    s2_script.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        assert!(verified_slot);
        assert!(
            trig_seats.contains(&0) && trig_seats.contains(&1) && trig_seats.contains(&2),
            "trig_seats={trig_seats:?}"
        );
        let srcs = stack_srcs(&mut s, 0);
        assert_eq!(srcs.len(), 7, "3+2+2 triggers on stack: {srcs:?}");
        assert_eq!(srcs[4], 5, "TRIG_B on top of s0's 3: {srcs:?}");
        assert_eq!(srcs[5], 6, "TRIG_C middle of s0's 3: {srcs:?}");
        assert!(srcs[6] >= SLOTS, "drawn TRIG_A at bottom: {srcs:?}");
        told
    };

    let wa = play_world(TUCK, 1, [2, 1]);
    let wb = play_world(TUCK_BOT, 9, [2, 1]);
    assert_worlds_equal("three_players_at_once", &wa, &wb, &[0, 1, 2, 3, N], true);
}

// ============================================================================
// CHECK 2: Trigger from GRAVEYARD alongside battlefield trigger
// ============================================================================
#[test]
fn check_02_trigger_from_graveyard() {
    let play_world = |tuck: u16, want_slot: u16, pick_idx: usize| -> (Told, Vec<i64>) {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, GY_TRIG, WRATH, PLAIN, PLAIN, TRIG_B, PLAIN, PLAIN, GY_TRIG, GY_TRIG];
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut script = [GY_TRIG, tuck, GY_TRIG, WRATH, TRIG_B].into_iter().peekable();
        let mut saw_order = false;
        let mut tucked = false;
        let mut verified_slot = false;
        step_until(&mut s, &mut told, |s, seat, a| {
            if seat == 0 && saw_order && a.kind == "priority" && a.stack == 2 {
                return Act::Stop;
            }
            if !verified_slot && tucked && seat == 0 && a.turn == 1 && a.kind == "priority" && a.stack == 0 {
                assert_eq!(drawn_subject_slot(s), Some(want_slot));
                verified_slot = true;
            }
            if seat == 0 && a.kind == "trigger_order" {
                saw_order = true;
                assert_eq!(a.options.len(), 2);
                assert_eq!(a.options[0].card, Some(i64::from(TRIG_B)));
                assert_eq!(a.options[1].card, Some(i64::from(GY_TRIG)));
                assert_eq!(a.options[0].n, Some(0));
                assert_eq!(a.options[1].n, Some(1));
                return Act::Pick(a.options[pick_idx].id);
            }
            if seat == 0 && a.turn == 1
                && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                    if c == tuck {
                        tucked = true;
                    }
                    script.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        assert!(verified_slot);
        let srcs = stack_srcs(&mut s, 0);
        (told, srcs)
    };

    for pick_idx in [0usize, 1] {
        let (wa, sa) = play_world(TUCK, 1, pick_idx);
        let (wb, sb) = play_world(TUCK_BOT, 9, pick_idx);
        assert_eq!(sa.len(), 2);
        if pick_idx == 1 {
            assert_eq!(sa[0], 5);
            assert!(sa[1] >= SLOTS);
            assert_eq!(sb[0], 5);
            assert!(sb[1] >= SLOTS);
        } else {
            assert!(sa[0] >= SLOTS);
            assert_eq!(sa[1], 5);
            assert!(sb[0] >= SLOTS);
            assert_eq!(sb[1], 5);
        }
        assert_worlds_equal(&format!("graveyard_trigger_pick_{pick_idx}"), &wa, &wb, &[0, 1, 2, 3, N], true);
    }
}

// ============================================================================
// CHECK 3: Trigger from HAND (Miracle) in slot 1 (< 5) vs slot 9 (> 5) alongside battlefield trigger
// ============================================================================
#[test]
fn check_03_trigger_from_hand_miracle() {
    // 10-card deck: after opening 7 + turn-1 draw (7) + exile top (8), library holds {slot 1 (FREE), slot 9 (MIRACLE_CARD)}.
    // With TUCK_ND (LibraryTop), pos 0 = slot 1; with TUCK_ND_BOT (LibraryBottom), pos 0 = slot 9.
    // Find a deal_seed for each so pos 0 holds MIRACLE_CARD (drawn as first card of Turn 5!).
    let find_miracle_seed = |tuck_nd: u16, want_slot: u16| -> u64 {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck_nd, FREE, PLAIN, PLAIN, PLAIN, DRAW_TRIG, PLAIN, PLAIN, PLAIN, MIRACLE_CARD];
        for ds in 1u64..60 {
            let mut s = start_with(decks.clone(), decks.clone(), ds, 7);
            let mut told = Told::default();
            let mut script = [FREE, tuck_nd, DRAW_TRIG].into_iter().peekable();
            let mut saw_miracle = false;
            for _ in 0..400 {
                let Some((seat, a)) = drain(&mut s, &mut told) else { break };
                if seat == 0 && a.turn == 5 && a.kind == "choose" && a.options.iter().any(|o| o.n == Some(1)) {
                    saw_miracle = true;
                    let yes = a.options.iter().find(|o| o.n == Some(1)).expect("yes").id;
                    s.answer(0, &Answer { tag: a.tag, ids: vec![yes] }).expect("yes");
                    continue;
                }
                if seat == 0 && saw_miracle && a.kind == "trigger_order" {
                    let hid = s.hidden_from(0);
                    let other_slot = if want_slot == 1 { 9u16 } else { 1u16 };
                    if !hid.contains(&want_slot) && hid.contains(&other_slot) {
                        return ds;
                    }
                    break;
                }
                if a.turn > 5 {
                    break;
                }
                let default_pick = || {
                    ["keep", "choose", "done", "pass"]
                        .into_iter()
                        .find_map(|w| a.options.iter().find(|o| o.act == w).map(|o| o.id))
                        .unwrap_or(a.options[0].id)
                };
                let id = if seat == 0 && a.turn == 1 {
                    if let Some(&c) = script.peek() && let Some(id) = cast_id(&a, c) {
                        script.next();
                        id
                    } else {
                        default_pick()
                    }
                } else {
                    default_pick()
                };
                s.answer(seat, &Answer { tag: a.tag, ids: vec![id] }).expect("ans");
            }
        }
        panic!("no miracle seed for tuck_nd={tuck_nd} want_slot={want_slot}");
    };

    let ds_1 = find_miracle_seed(TUCK_ND, 1);
    let ds_9 = find_miracle_seed(TUCK_ND_BOT, 9);

    let run = |tuck_nd: u16, ds: u64, pick_idx: usize| -> (Told, Vec<i64>) {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck_nd, FREE, PLAIN, PLAIN, PLAIN, DRAW_TRIG, PLAIN, PLAIN, PLAIN, MIRACLE_CARD];
        let mut s = start_with(decks.clone(), decks, ds, 7);
        let mut told = Told::default();
        let mut script = [FREE, tuck_nd, DRAW_TRIG].into_iter().peekable();
        let mut ordered = false;
        step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && ordered && a.kind == "priority" && a.stack == 2 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 5 && a.kind == "choose" && a.options.iter().any(|o| o.n == Some(1)) {
                return Act::Pick(a.options.iter().find(|o| o.n == Some(1)).expect("yes").id);
            }
            if seat == 0 && a.kind == "trigger_order" {
                ordered = true;
                assert_eq!(a.options.len(), 2);
                assert_eq!(a.options[0].card, Some(i64::from(DRAW_TRIG)));
                assert_eq!(a.options[1].card, Some(i64::from(MIRACLE_CARD)));
                assert_eq!(a.options[0].n, Some(0));
                assert_eq!(a.options[1].n, Some(1));
                return Act::Pick(a.options[pick_idx].id);
            }
            if seat == 0 && a.turn == 1
                && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                    script.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        let srcs = stack_srcs(&mut s, 0);
        (told, srcs)
    };

    for pick_idx in [0usize, 1] {
        let (wa, srcs_a) = run(TUCK_ND, ds_1, pick_idx);
        let (wb, srcs_b) = run(TUCK_ND_BOT, ds_9, pick_idx);
        assert_eq!(srcs_a.len(), 2);
        if pick_idx == 1 {
            assert_eq!(srcs_a[0], 5);
            assert!(srcs_a[1] >= SLOTS);
            assert_eq!(srcs_b[0], 5);
            assert!(srcs_b[1] >= SLOTS);
        } else {
            assert!(srcs_a[0] >= SLOTS);
            assert_eq!(srcs_a[1], 5);
            assert!(srcs_b[0] >= SLOTS);
            assert_eq!(srcs_b[1], 5);
        }
        assert_worlds_equal(&format!("hand_miracle_pick_{pick_idx}"), &wa, &wb, &[0, 1, 2, 3, N], true);
    }
}

// ============================================================================
// CHECK 4: Two ALIKE triggers of different sources (same card TRIG_A in slot 5 & drawn slot 1/9)
// ============================================================================
#[test]
fn check_04_two_alike_triggers_of_different_sources() {
    let run = |tuck: u16, want_slot: u16, pick_idx: usize| -> (Told, Vec<i64>) {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, TRIG_A, PLAIN, PLAIN, PLAIN, TRIG_A, PLAIN, PLAIN, TRIG_A, TRIG_A];
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut step_n = 0usize;
        let mut saw_order = false;
        let mut verified_slot = false;
        step_until(&mut s, &mut told, |s, seat, a| {
            if seat == 0 && saw_order && a.kind == "priority" && a.stack == 2 {
                return Act::Stop;
            }
            if !verified_slot && seat == 0 && step_n == 2 && a.kind == "priority" && a.stack == 0 {
                assert_eq!(drawn_subject_slot(s), Some(want_slot));
                verified_slot = true;
            }
            if seat == 0 && a.kind == "trigger_order" {
                saw_order = true;
                assert_eq!(a.options.len(), 2);
                assert_eq!(a.options[0].card, Some(i64::from(TRIG_A)));
                assert_eq!(a.options[1].card, Some(i64::from(TRIG_A)));
                assert_eq!(a.options[0].n, Some(0));
                assert_eq!(a.options[1].n, Some(1));
                assert_ne!(a.options[0].id, a.options[1].id);
                return Act::Pick(a.options[pick_idx].id);
            }
            if seat == 0 && a.turn == 1 && a.kind == "priority" && a.stack == 0 {
                let id = match step_n {
                    0 => cast_id(a, TRIG_A),
                    1 => cast_id(a, tuck),
                    2 | 3 => cast_id(a, TRIG_A),
                    _ => None,
                };
                if let Some(id) = id {
                    step_n += 1;
                    return Act::Pick(id);
                }
            }
            Act::Default
        });
        assert!(verified_slot);
        let srcs = stack_srcs(&mut s, 0);
        (told, srcs)
    };

    for pick_idx in [0usize, 1] {
        let (wa, sa) = run(TUCK, 1, pick_idx);
        let (wb, sb) = run(TUCK_BOT, 9, pick_idx);
        assert_eq!(sa.len(), 2);
        if pick_idx == 1 {
            assert_eq!(sa[0], 5);
            assert!(sa[1] >= SLOTS);
            assert_eq!(sb[0], 5);
            assert!(sb[1] >= SLOTS);
        } else {
            assert!(sa[0] >= SLOTS);
            assert_eq!(sa[1], 5);
            assert!(sb[0] >= SLOTS);
            assert_eq!(sb[1], 5);
        }
        assert_worlds_equal(&format!("two_alike_pick_{pick_idx}"), &wa, &wb, &[0, 1, 2, 3, N], true);
    }
}

// ============================================================================
// CHECK 5: Trigger whose source has left the battlefield (died to graveyard)
// ============================================================================
#[test]
fn check_05_trigger_whose_source_left_to_graveyard() {
    let run = |tuck: u16, want_slot: u16, pick_idx: usize| -> Told {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, DIES_A, WRATH, PLAIN, PLAIN, DIES_B, PLAIN, PLAIN, DIES_A, DIES_A];
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut script = [DIES_A, tuck, DIES_B, DIES_A, WRATH].into_iter().peekable();
        let mut saw_order = false;
        let mut verified_slot = false;
        step_until(&mut s, &mut told, |s, seat, a| {
            if seat == 0 && saw_order && a.kind == "priority" && a.stack == 2 {
                return Act::Stop;
            }
            if !verified_slot && seat == 0 && script.peek() == Some(&DIES_B) && a.kind == "priority" && a.stack == 0 {
                assert_eq!(drawn_subject_slot(s), Some(want_slot));
                verified_slot = true;
            }
            if seat == 0 && a.kind == "trigger_order" {
                saw_order = true;
                assert_eq!(a.options.len(), 2);
                assert_eq!(a.options[0].card, Some(i64::from(DIES_B)));
                assert_eq!(a.options[1].card, Some(i64::from(DIES_A)));
                assert_eq!(a.options[0].n, Some(0));
                assert_eq!(a.options[1].n, Some(1));
                return Act::Pick(a.options[pick_idx].id);
            }
            if seat == 0 && a.turn == 1
                && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                    script.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        assert!(verified_slot);
        told
    };

    // Normalizes only the order of simultaneous `WRATH` graveyard `move` events (cause 1) when
    // both moving cards have independent drawn numbers for an opponent/PUBLIC; every other line
    // and every other event is compared verbatim.
    let sort_wrath_gy_moves = |v: &mut Value| {
        let is_gy_move = |x: &Value| {
            matches!(
                x,
                Value::Obj(m)
                    if m.iter().any(|(k, v)| k == "k" && v == &Value::Str("move".into()))
                        && m.iter().any(|(k, v)| k == "cause" && v == &Value::Int(1))
                        && m.iter().any(|(k, v)| k == "to" && matches!(v, Value::Obj(tm) if tm.iter().any(|(tk, tv)| tk == "z" && tv == &Value::Str("graveyard".into()))))
            )
        };
        if let Value::Obj(fields) = v {
            for (k, val) in fields.iter_mut() {
                if k == "events" && let Value::Arr(evs) = val {
                    let mut i = 0;
                    while i < evs.len() {
                        if is_gy_move(&evs[i]) {
                            let start = i;
                            while i < evs.len() && is_gy_move(&evs[i]) {
                                i += 1;
                            }
                            evs[start..i].sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
                        } else {
                            i += 1;
                        }
                    }
                }
            }
        }
    };

    for pick_idx in [0usize, 1] {
        let wa = run(TUCK, 1, pick_idx);
        let wb = run(TUCK_BOT, 9, pick_idx);
        // Reader 0 knows DIES_B as slot 5 (not drawn) and DIES_A as drawn: exact line-by-line match.
        assert_worlds_equal(&format!("source_left_gy_pick_{pick_idx}"), &wa, &wb, &[0], true);
        // For opponents and PUBLIC, both DIES_A and DIES_B have independent drawn numbers, so
        // compare every line verbatim except the relative order of those two simultaneous moves,
        // and verify those two moves are strictly sorted by told drawn number.
        for who in [1usize, 2, 3, N] {
            let mut na = Norm::new(true);
            let mut nb = Norm::new(true);
            let mut va = na.normalize(&wa[who]);
            let mut vb = nb.normalize(&wb[who]);
            assert_eq!(va.len(), vb.len(), "source_left_gy_pick_{pick_idx}: reader {who} count");
            for (i, (la, lb)) in va.iter_mut().zip(vb.iter_mut()).enumerate() {
                sort_wrath_gy_moves(la);
                sort_wrath_gy_moves(lb);
                assert_eq!(
                    la, lb,
                    "source_left_gy_pick_{pick_idx}: reader {who} differs at line {i}\nRAW A: {}\nRAW B: {}",
                    wa[who][i], wb[who][i]
                );
            }
            for (tag, lines) in [("A", &wa[who]), ("B", &wb[who])] {
                let wrath_upd = lines
                    .iter()
                    .find(|l| l.contains("\"z\":\"graveyard\"") && l.contains("\"cause\":1"))
                    .expect("wrath graveyard move");
                let v = wire::read(wrath_upd).expect("json");
                let gy_moves: Vec<i64> = v
                    .get("events")
                    .and_then(Value::arr)
                    .expect("events")
                    .iter()
                    .filter(|e| {
                        e.get("k").and_then(Value::str) == Some("move")
                            && e.get("cause").and_then(Value::int) == Some(1)
                    })
                    .map(|e| e.get("obj").and_then(|o| o.get("o")).and_then(Value::int).expect("o"))
                    .collect();
                assert_eq!(gy_moves.len(), 2, "reader {who} {tag}: {gy_moves:?}");
                assert!(
                    gy_moves.iter().all(|&n| n >= SLOTS) && gy_moves.is_sorted(),
                    "reader {who} {tag}: simultaneous graveyard moves must be in drawn-number order: {gy_moves:?}"
                );
            }
        }
    }
}

// ============================================================================
// CHECK 6: Trigger whose source left INTO SHUFFLED LIBRARY and was possibly drawn!
// World A (`TUCK`): slot 1 (LTB_A) is tucked to top, shuffled with slot 9 (LTB_A), and slot 1 is drawn.
// World B (`TUCK_BOT`): slot 1 (LTB_A) is tucked to bottom, shuffled with slot 9 (LTB_A), and slot 9 is drawn (slot 1 stays in library!).
// Tests whether `trigger_order` `"src"` or `PushAbility` `"with"` leaks whether slot 1 or slot 9 was drawn!
// ============================================================================
#[test]
fn check_06_trigger_whose_source_left_into_shuffled_library() {
    let run = |tuck: u16, want_drawn_slot: u16| -> Told {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, LTB_A, PLAIN, PLAIN, PLAIN, DRAW_TRIG, PLAIN, PLAIN, LTB_A, LTB_A];
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut script = [LTB_A, DRAW_TRIG, tuck].into_iter().peekable();
        let mut saw_order = false;
        step_until(&mut s, &mut told, |s, seat, a| {
            if seat == 0 && saw_order && a.kind == "priority" && a.stack == 2 {
                return Act::Stop;
            }
            if seat == 0 && a.kind == "trigger_order" {
                let hid = s.hidden_from(0);
                let other = if want_drawn_slot == 1 { 9u16 } else { 1u16 };
                assert!(!hid.contains(&want_drawn_slot) && hid.contains(&other), "hid={hid:?}");
                saw_order = true;
                return Act::Pick(a.options[0].id);
            }
            if seat == 0 && a.turn == 1
                && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                    script.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        told
    };

    let wa = run(TUCK, 1);
    let wb = run(TUCK_BOT, 9);
    assert_worlds_equal("source_left_shuffled_library", &wa, &wb, &[0, 1, 2, 3, N], true);
}

// ============================================================================
// CHECK 7: Draw of TWO cards and of THREE cards
// ============================================================================
#[test]
fn check_07_draw_of_two_and_three_cards() {
    for draw_card in [DRAW2, DRAW3] {
        let want_n = if draw_card == DRAW2 { 2usize } else { 3usize };
        // Build a deck where library after ExileTopFaceDown(slot 8) + tuck has 2 FREE and (want_n) PLAINs.
        // World A (TUCK_ND, LibraryTop): slot 1 is at pos 0 -> find `ds_a` where draw draws [FREE, PLAIN(, PLAIN)] (FREE in slot 1).
        // World B (TUCK_ND_BOT, LibraryBottom): slot 9 is at pos 0, slot 1 is at the end -> find `ds_b` where draw draws [FREE, PLAIN(, PLAIN)] (FREE in slot 9).
        let make_decks = |tuck_nd: u16| {
            let mut decks = vec![vec![PLAIN; 14]; N];
            let mut d0 = vec![tuck_nd, FREE, draw_card, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, PLAIN];
            d0.extend(std::iter::repeat_n(PLAIN, want_n));
            d0.push(FREE);
            decks[0] = d0;
            decks
        };
        let find_draw_seed = |tuck_nd: u16, want_slot: u16| -> u64 {
            let decks = make_decks(tuck_nd);
            for ds in 1u64..300 {
                let mut s = start_with(decks.clone(), decks.clone(), ds, 11);
                let mut told = Told::default();
                let mut script = [FREE, tuck_nd, draw_card].into_iter().peekable();
                let mut drawn_done = false;
                step_until(&mut s, &mut told, |_, seat, a| {
                    if seat == 0 && drawn_done && a.kind == "priority" && a.stack == 0 {
                        return Act::Stop;
                    }
                    if seat == 0 && a.turn == 1
                        && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                            if c == draw_card {
                                drawn_done = true;
                            }
                            script.next();
                            return Act::Pick(id);
                        }
                    Act::Default
                });
                let last_upd = told[0]
                    .iter()
                    .rev()
                    .find(|l| l.contains("\"k\":\"draw\""))
                    .expect("draw update");
                let v = wire::read(last_upd).expect("json");
                let draws: Vec<Option<i64>> = v
                    .get("events")
                    .and_then(Value::arr)
                    .expect("events")
                    .iter()
                    .filter(|e| e.get("k").and_then(Value::str) == Some("draw"))
                    .map(|e| e.get("obj").and_then(|o| o.get("card")).and_then(Value::int))
                    .collect();
                let mut want_cards = vec![Some(i64::from(FREE))];
                want_cards.resize(want_n, Some(i64::from(PLAIN)));
                if draws == want_cards && drawn_subject_slot(&s) == Some(want_slot) {
                    return ds;
                }
            }
            panic!("no draw seed for draw_card={draw_card} tuck_nd={tuck_nd}");
        };

        let ds_1 = find_draw_seed(TUCK_ND, 1);
        let ds_9 = find_draw_seed(TUCK_ND_BOT, 9);

        let run = |tuck_nd: u16, ds: u64| -> Told {
            let decks = make_decks(tuck_nd);
            let mut s = start_with(decks.clone(), decks, ds, 11);
            let mut told = Told::default();
            let mut script = [FREE, tuck_nd, draw_card].into_iter().peekable();
            let mut drawn_done = false;
            let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
                if seat == 0 && drawn_done && a.kind == "priority" && a.stack == 0 {
                    return Act::Stop;
                }
                if seat == 0 && a.turn == 1
                    && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                        if c == draw_card {
                            drawn_done = true;
                        }
                        script.next();
                        return Act::Pick(id);
                    }
                Act::Default
            });
            let casts: Vec<i64> = a
                .options
                .iter()
                .filter(|o| o.act == "cast")
                .filter_map(|o| o.card)
                .collect();
            assert_eq!(
                casts,
                vec![i64::from(OTHER), i64::from(FREE)],
                "draw {draw_card}: OTHER before FREE"
            );
            for q in 0..N as u8 {
                told[usize::from(q)].extend(s.resync(q));
            }
            told[N].extend(s.resync_watch());
            told
        };

        let wa = run(TUCK_ND, ds_1);
        let wb = run(TUCK_ND_BOT, ds_9);
        assert_worlds_equal(&format!("draw_card_{draw_card}"), &wa, &wb, &[0, 1, 2, 3, N], true);
    }
}

// ============================================================================
// CHECK 8: Reconnect (`resync`) in the middle of a `TriggerOrder` question
// ============================================================================
#[test]
fn check_08_reconnect_in_the_middle_of_trigger_order() {
    let run = |tuck: u16, want_slot: u16| -> Told {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, TRIG_A, PLAIN, PLAIN, PLAIN, TRIG_B, TRIG_C, PLAIN, TRIG_A, TRIG_A];
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut script = [TRIG_A, tuck, TRIG_B, TRIG_C, TRIG_A].into_iter().peekable();
        let mut verified = false;
        let (seat, a1) = step_until(&mut s, &mut told, |s, seat, a| {
            if seat == 0 && a.kind == "trigger_order" {
                return Act::Stop;
            }
            if !verified && seat == 0 && script.peek() == Some(&TRIG_B) && a.kind == "priority" && a.stack == 0 {
                assert_eq!(drawn_subject_slot(s), Some(want_slot));
                verified = true;
            }
            if seat == 0 && a.turn == 1
                && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                    script.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        assert!(verified);
        assert_eq!((seat, a1.options.len()), (0, 3));

        for q in 0..N as u8 {
            told[usize::from(q)].extend(s.resync(q));
        }
        told[N].extend(s.resync_watch());

        let r1 = s.resync(0).pop().expect("resynced decision 1");
        let ra1 = wire::read_ask(&wire::read(&r1).expect("json")).expect("ask 1");
        assert_eq!(ra1.options.len(), 3);
        s.answer(0, &Answer { tag: ra1.tag, ids: vec![ra1.options[2].id] })
            .unwrap_or_else(|e| panic!("first order: {}", e.reason()));
        drain(&mut s, &mut told);

        for q in 0..N as u8 {
            told[usize::from(q)].extend(s.resync(q));
        }
        told[N].extend(s.resync_watch());

        let r2 = s.resync(0).pop().expect("resynced decision 2");
        let ra2 = wire::read_ask(&wire::read(&r2).expect("json")).expect("ask 2");
        assert_eq!(ra2.options.len(), 2);
        assert_eq!(ra2.options[0].n, Some(0));
        assert_eq!(ra2.options[1].n, Some(1));
        s.answer(0, &Answer { tag: ra2.tag, ids: vec![ra2.options[1].id] })
            .unwrap_or_else(|e| panic!("second order: {}", e.reason()));
        drain(&mut s, &mut told);

        let srcs = stack_srcs(&mut s, 0);
        assert_eq!(srcs.len(), 3);
        assert_eq!(srcs[0], 5);
        assert_eq!(srcs[1], 6);
        assert!(srcs[2] >= SLOTS);
        told
    };

    let wa = run(TUCK, 1);
    let wb = run(TUCK_BOT, 9);
    assert_worlds_equal("reconnect_mid_trigger_order", &wa, &wb, &[0, 1, 2, 3, N], true);
}

// ============================================================================
// CHECK 9: A player who left during `TriggerOrder` (non-active leaver & active leaver)
// ============================================================================
#[test]
fn check_09_player_who_left_during_trigger_order() {
    let run_leaver = |tuck: u16, leaver: u8| -> Told {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, TRIG_A, PLAIN, PLAIN, PLAIN, TRIG_B, TRIG_C, PLAIN, TRIG_A, TRIG_A];
        decks[1][2] = TRIG_B;
        decks[1][3] = TRIG_C;
        decks[2][2] = TRIG_B;
        decks[2][3] = TRIG_C;
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut s0 = [TRIG_A, tuck, TRIG_B, TRIG_C, TRIG_A].into_iter().peekable();
        let mut s1 = [TRIG_B, TRIG_C].into_iter().peekable();
        let mut s2 = [TRIG_B, TRIG_C].into_iter().peekable();
        let (seat, a) = step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && a.kind == "trigger_order" {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 {
                if let Some(&c) = s0.peek() && let Some(id) = cast_id(a, c) {
                    s0.next();
                    return Act::Pick(id);
                }
            } else if seat == 1 && a.turn == 2 {
                if let Some(&c) = s1.peek() && let Some(id) = cast_id(a, c) {
                    s1.next();
                    return Act::Pick(id);
                }
            } else if seat == 2 && a.turn == 3
                && let Some(&c) = s2.peek() && let Some(id) = cast_id(a, c) {
                    s2.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        assert_eq!((seat, a.options.len()), (0, 3));
        s.answer(0, &Answer { tag: a.tag, ids: vec![a.options[2].id] })
            .unwrap_or_else(|e| panic!("first: {}", e.reason()));
        drain(&mut s, &mut told);

        s.concede(leaver).unwrap_or_else(|e| panic!("concede {leaver}: {}", e.reason()));

        step_until(&mut s, &mut told, |_, _seat, a| {
            if a.kind == "priority" {
                return Act::Stop;
            }
            if a.kind == "trigger_order" {
                return Act::Pick(a.options[0].id);
            }
            Act::Default
        });
        for q in 0..N as u8 {
            told[usize::from(q)].extend(s.resync(q));
        }
        told[N].extend(s.resync_watch());
        told
    };

    let (wa1, wb1) = (run_leaver(TUCK, 1), run_leaver(TUCK_BOT, 1));
    assert_worlds_equal("seat1_leaves_mid_trigger_order", &wa1, &wb1, &[0, 1, 2, 3, N], true);

    let (wa0, wb0) = (run_leaver(TUCK, 0), run_leaver(TUCK_BOT, 0));
    // For every reader (0, 1, 2, 3, PUBLIC): every line before `seat_leaves` and every line after
    // `seat_leaves` matches line-by-line, and on `seat_leaves` itself all drawn objects of seat 0
    // come after known slots in strictly ascending drawn-number order (no slot order leak).
    for who in [0usize, 1, 2, 3, N] {
        let leave_a = wa0[who]
            .iter()
            .position(|l| l.contains("\"k\":\"seat_leaves\""))
            .expect("seat_leaves A");
        let leave_b = wb0[who]
            .iter()
            .position(|l| l.contains("\"k\":\"seat_leaves\""))
            .expect("seat_leaves B");
        assert_eq!(leave_a, leave_b, "reader {who}: seat_leaves line index");
        assert_eq!(
            Norm::new(true).normalize(&wa0[who][..leave_a]),
            Norm::new(true).normalize(&wb0[who][..leave_b]),
            "reader {who}: before seat_leaves"
        );
        assert_eq!(
            Norm::new(true).normalize(&wa0[who][leave_a + 1..]),
            Norm::new(true).normalize(&wb0[who][leave_b + 1..]),
            "reader {who}: after seat_leaves"
        );
        for (tag, line) in [("A", &wa0[who][leave_a]), ("B", &wb0[who][leave_b])] {
            let v = wire::read(line).expect("json");
            let moves: Vec<i64> = v
                .get("events")
                .and_then(Value::arr)
                .expect("events")
                .iter()
                .filter(|e| e.get("k").and_then(Value::str) == Some("move"))
                .map(|e| e.get("obj").and_then(|o| o.get("o")).and_then(Value::int).expect("o"))
                .collect();
            let first_drawn = moves.iter().position(|&n| n >= SLOTS).unwrap_or(moves.len());
            assert!(
                moves[..first_drawn].iter().all(|&n| n < SLOTS),
                "reader {who} {tag}: known slots precede drawn: {moves:?}"
            );
            assert!(
                moves[first_drawn..].iter().all(|&n| n >= SLOTS) && moves[first_drawn..].is_sorted(),
                "reader {who} {tag}: drawn objects sorted after known slots: {moves:?}"
            );
            if who == 0 {
                assert_eq!(&moves[..first_drawn], &[0, 2, 3, 4, 5, 6, 7], "{tag}: {moves:?}");
            }
        }
    }
}

// ============================================================================
// CHECK 10: Face-down cards + triggers (swapping two face-down manifested cards)
// ============================================================================
#[test]
fn check_10_face_down_cards_and_triggers() {
    let mut decks = vec![vec![PLAIN; 14]; N];
    decks[0] = vec![
        DOWN, ETB_TRIG, PLAIN, PLAIN, PLAIN, TRIG_B, PLAIN, PLAIN,
        FREE, OTHER, PLAIN, PLAIN, PLAIN, PLAIN,
    ];
    let mut lib_b = decks.clone();
    lib_b[0].swap(8, 9);

    let run = |libs: Vec<Vec<u16>>| -> Told {
        let mut s = start_with(decks.clone(), libs, 1, 7);
        let mut told = Told::default();
        let mut script = [ETB_TRIG, DOWN].into_iter().peekable();
        let mut saw_order = false;
        step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && saw_order && a.kind == "priority" && a.stack == 2 {
                return Act::Stop;
            }
            if seat == 0 && a.kind == "trigger_order" {
                saw_order = true;
                assert_eq!(a.options.len(), 2);
                assert_eq!(a.options[0].n, Some(0));
                assert_eq!(a.options[1].n, Some(1));
                return Act::Pick(a.options[1].id);
            }
            if seat == 0 && a.turn == 1
                && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                    script.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        for q in 0..N as u8 {
            told[usize::from(q)].extend(s.resync(q));
        }
        told[N].extend(s.resync_watch());
        told
    };

    let wa = run(decks.clone());
    let wb = run(lib_b);
    assert_worlds_equal("face_down_etb_triggers", &wa, &wb, &[1, 2, 3, N], false);
    assert!(wa[0].iter().any(|l| l.contains(&format!("\"card\":{FREE},"))));
    assert!(wa[0].iter().any(|l| l.contains(&format!("\"card\":{OTHER},"))));
}

// ============================================================================
// CHECK 11: Record, `FileSink`/`resume`, `export`/`Session::replay`, and `answer_chain`
// ============================================================================
#[test]
fn check_11_record_replay_resync_and_chain_for_trigger_order() {
    let base = std::env::var_os("TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(std::path::PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("gx-r153-rec-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));

    for (label, tuck) in [("slot1", TUCK), ("slot9", TUCK_BOT)] {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, TRIG_A, PLAIN, PLAIN, PLAIN, TRIG_B, TRIG_C, PLAIN, TRIG_A, TRIG_A];
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let names = s.card_names().to_vec();
        let pins = Pins::current(&names);
        let game_id = format!("r153-{label}");
        let hdr = Header {
            game: game_id.clone(),
            pins: pins.clone(),
            seats: vec!["human".into(); N],
            setup: s.setup().clone(),
            source: None,
        };
        let sink = FileSink::create(&dir, &hdr, false).unwrap_or_else(|e| panic!("{e}"));
        s.set_sink(Box::new(sink));

        let mut told = Told::default();
        let mut script = [TRIG_A, tuck, TRIG_B, TRIG_C, TRIG_A].into_iter().peekable();
        let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && a.kind == "trigger_order" {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1
                && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                    script.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        assert_eq!(a.options.len(), 3);
        let groups = vec![vec![a.options[2].id], vec![a.options[0].id], vec![a.options[1].id]];
        let applied = s
            .answer_chain(0, a.tag, &groups)
            .unwrap_or_else(|e| panic!("{label}: {}", e.reason()));
        assert_eq!(applied, 2, "{label}: applied 2 decisions");

        let srcs = stack_srcs(&mut s, 0);
        assert_eq!(srcs.len(), 3);
        assert_eq!(srcs[0], 6, "{label}: TRIG_C on top");
        assert_eq!(srcs[1], 5, "{label}: TRIG_B middle");
        assert!(srcs[2] >= SLOTS, "{label}: drawn TRIG_A bottom");

        let exported = s.export();
        let mut replayed = Session::replay(book(), names.clone(), &exported)
            .unwrap_or_else(|e| panic!("{label} replay: {e}"));
        replayed.watch(PUBLIC).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(replayed.chain(), s.chain(), "{label}: replay chain");
        assert_eq!(replayed.entries(), s.entries(), "{label}: replay entries");

        let rec_path = record::path(&dir, &game_id);
        let (_, mut resumed) = record::resume(book(), names, &pins, &rec_path, false)
            .unwrap_or_else(|e| panic!("{label} resume: {e}"));
        resumed.watch(PUBLIC).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(resumed.chain(), s.chain(), "{label}: resume chain");
        assert_eq!(resumed.entries(), s.entries(), "{label}: resume entries");
        let strip_seq = |lines: Vec<String>| -> Vec<String> {
            lines
                .into_iter()
                .map(|l| l[l.find("\"view\":").expect("view")..].to_string())
                .collect()
        };
        for q in 0..N as u8 {
            assert_eq!(strip_seq(replayed.resync(q)), strip_seq(s.resync(q)), "{label} replay resync seat {q}");
            assert_eq!(strip_seq(resumed.resync(q)), strip_seq(s.resync(q)), "{label} resume resync seat {q}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ============================================================================
// CHECK 12: DeclareAttackers hides slot order for BOTH own and stolen drawn creatures (#7947)
// ============================================================================
#[test]
fn check_12_declare_attackers_hides_slot_order_for_own_and_stolen() {
    let run_own = |tuck: u16| -> Vec<i64> {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, FREE, PLAIN, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut script = [FREE, tuck, OTHER, FREE].into_iter().peekable();
        let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1
                && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                    script.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        a.options
            .iter()
            .filter(|o| o.act == "attack" && o.target_seat == Some(1))
            .filter_map(|o| o.card)
            .collect()
    };
    assert_eq!(run_own(TUCK), vec![i64::from(OTHER), i64::from(FREE)], "slot 1 own attacker order");
    assert_eq!(run_own(TUCK_BOT), vec![i64::from(OTHER), i64::from(FREE)], "slot 9 own attacker order");

    // Stolen drawn FREE (slot 1 vs 9) beside Seat 1's own known OTHER: always [OTHER, FREE].
    let run_stolen_beside_own = |tuck: u16| -> Vec<i64> {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, FREE, PLAIN, PLAIN, PLAIN, PLAIN, PLAIN, PLAIN, FREE, FREE];
        decks[1][2] = STEAL;
        decks[1][3] = OTHER;
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut s0 = [FREE, tuck, FREE].into_iter().peekable();
        let mut s1 = [OTHER, STEAL].into_iter().peekable();
        let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 1 && a.kind == "declare_attackers" && a.turn == 6 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 {
                if let Some(&c) = s0.peek() && let Some(id) = cast_id(a, c) {
                    s0.next();
                    return Act::Pick(id);
                }
            } else if seat == 1 && a.turn == 2
                && let Some(&c) = s1.peek() && let Some(id) = cast_id(a, c) {
                    s1.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        a.options
            .iter()
            .filter(|o| o.act == "attack" && o.target_seat == Some(0))
            .filter_map(|o| o.card)
            .collect()
    };
    assert_eq!(run_stolen_beside_own(TUCK), vec![i64::from(OTHER), i64::from(FREE)], "slot 1 stolen beside own");
    assert_eq!(run_stolen_beside_own(TUCK_BOT), vec![i64::from(OTHER), i64::from(FREE)], "slot 9 stolen beside own");

    // Two stolen drawn creatures (both from Seat 0): attack options are strictly sorted by told id.
    let run_stolen_two_drawn = |tuck: u16| -> Vec<u32> {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, FREE, PLAIN, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
        decks[1][2] = STEAL;
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut s0 = [FREE, tuck, OTHER, FREE].into_iter().peekable();
        let mut s1_stole = false;
        let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 1 && a.kind == "declare_attackers" && a.turn == 6 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 {
                if let Some(&c) = s0.peek() && let Some(id) = cast_id(a, c) {
                    s0.next();
                    return Act::Pick(id);
                }
            } else if seat == 1 && a.turn == 2 && !s1_stole && let Some(id) = cast_id(a, STEAL) {
                s1_stole = true;
                return Act::Pick(id);
            }
            Act::Default
        });
        a.options
            .iter()
            .filter(|o| o.act == "attack")
            .map(|o| o.id)
            .collect()
    };
    for (tag, ids) in [("slot1", run_stolen_two_drawn(TUCK)), ("slot9", run_stolen_two_drawn(TUCK_BOT))] {
        assert_eq!(ids.len(), 6, "{tag}: 2 stolen attackers x 3 opponents");
        assert!(ids.is_sorted(), "{tag}: stolen attack options must be in told-id order: {ids:?}");
    }
}

// ============================================================================
// CHECK 13: Owner of a stolen trigger permanent leaves during controller's TriggerOrder!
// Seat 0 concedes while Seat 1 is ordering triggers from Seat 0's stolen TRIG_A (slot 1 vs 9)
// + Seat 1's TRIG_B + TRIG_C. Freeing Seat 0's slots lets Seat 1's first pushed stack ability
// reuse slot 0, and Seat 1's second pushed ability reuse slot 1!
// ============================================================================
#[test]
fn check_13_stolen_source_owner_leaves_mid_trigger_order() {
    let run = |tuck: u16| -> Told {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, TRIG_A, PLAIN, PLAIN, PLAIN, PLAIN, PLAIN, PLAIN, TRIG_A, TRIG_A];
        decks[1][2] = STEAL;
        decks[1][3] = TRIG_B;
        decks[1][4] = TRIG_C;
        decks[1][5] = TRIG_B;
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut s0 = [TRIG_A, tuck, TRIG_A].into_iter().peekable();
        let mut s1 = [STEAL, TRIG_B, TRIG_C, TRIG_B].into_iter().peekable();
        let (seat, a) = step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 1 && a.kind == "trigger_order" {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 {
                if let Some(&c) = s0.peek() && let Some(id) = cast_id(a, c) {
                    s0.next();
                    return Act::Pick(id);
                }
            } else if seat == 1 && a.turn == 2
                && let Some(&c) = s1.peek() && let Some(id) = cast_id(a, c) {
                    s1.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        assert_eq!((seat, a.options.len()), (1, 4));
        // Seat 0 concedes! Slots 0..10 are freed (including slot 1 in World A, slot 9 in World B)!
        s.concede(0).unwrap_or_else(|e| panic!("concede 0: {}", e.reason()));
        drain(&mut s, &mut told);

        // Seat 1 picks 2 known triggers one by one -> free_slot allocates slot 0, THEN SLOT 1!
        // In World A, slot 1 is the departed source's slot (NOW REUSED BY SEAT 1's STACK ABILITY!).
        // In World B, slot 9 is still EMPTY!
        for step in 0..3 {
            let dec = s.resync(1).pop().expect("dec");
            told[1].push(dec.clone());
            let ask = wire::read_ask(&wire::read(&dec).expect("json")).expect("ask");
            if ask.kind != "trigger_order" {
                break;
            }
            s.answer(1, &Answer { tag: ask.tag, ids: vec![ask.options[0].id] })
                .unwrap_or_else(|e| panic!("step {step}: {}", e.reason()));
            drain(&mut s, &mut told);
        }
        for q in 1..N as u8 {
            told[usize::from(q)].extend(s.resync(q));
        }
        told[N].extend(s.resync_watch());
        told
    };

    let wa = run(TUCK);
    let wb = run(TUCK_BOT);
    for who in [1usize, 2, 3, N] {
        let leave_a = wa[who]
            .iter()
            .position(|l| l.contains("\"k\":\"seat_leaves\""))
            .expect("seat_leaves A");
        let leave_b = wb[who]
            .iter()
            .position(|l| l.contains("\"k\":\"seat_leaves\""))
            .expect("seat_leaves B");
        assert_eq!(leave_a, leave_b, "reader {who}: seat_leaves index");
        assert_eq!(
            Norm::new(true).normalize(&wa[who][..leave_a]),
            Norm::new(true).normalize(&wb[who][..leave_b]),
            "reader {who}: before seat_leaves"
        );
        assert_eq!(
            Norm::new(true).normalize(&wa[who][leave_a + 1..]),
            Norm::new(true).normalize(&wb[who][leave_b + 1..]),
            "reader {who}: after seat_leaves"
        );
        // On the `seat_leaves` line itself: drawn leave-moves are sorted by drawn number (not slot
        // order), and every stack ability reusing a freed slot gets a fresh drawn number distinct
        // from every departed object's number.
        for (tag, line) in [("A", &wa[who][leave_a]), ("B", &wb[who][leave_b])] {
            let v = wire::read(line).expect("json");
            let evs = v.get("events").and_then(Value::arr).expect("events");
            let moves: Vec<i64> = evs
                .iter()
                .filter(|e| e.get("k").and_then(Value::str) == Some("move"))
                .map(|e| e.get("obj").and_then(|o| o.get("o")).and_then(Value::int).expect("o"))
                .collect();
            let first_drawn = moves.iter().position(|&n| n >= SLOTS).unwrap_or(moves.len());
            assert!(
                moves[first_drawn..].iter().all(|&n| n >= SLOTS) && moves[first_drawn..].is_sorted(),
                "reader {who} {tag}: drawn leave moves sorted: {moves:?}"
            );
            let abils: Vec<i64> = evs
                .iter()
                .filter(|e| e.get("k").and_then(Value::str) == Some("ability"))
                .map(|e| e.get("obj").and_then(|o| o.get("o")).and_then(Value::int).expect("o"))
                .collect();
            for &o in &abils {
                assert!(o >= SLOTS, "reader {who} {tag}: reused freed slot must get drawn number: {abils:?}");
                assert!(!moves.contains(&o), "reader {who} {tag}: reused slot must not alias departed {o}: moves={moves:?}");
            }
        }
    }
}

// ============================================================================
// CHECK 14: Many simultaneous triggers (16 triggers including a drawn card) via answer_chain
// ============================================================================
#[test]
fn check_14_many_triggers_chain_and_single() {
    let run = |tuck: u16| -> Told {
        let mut decks = vec![vec![PLAIN; 12]; N];
        // 5 MULTI_TRIG (3 upkeep triggers each = 15 triggers) + 1 drawn TRIG_A (slot 1 vs 9) = 16 triggers!
        decks[0] = vec![
            tuck, TRIG_A, MULTI_TRIG, MULTI_TRIG, MULTI_TRIG, MULTI_TRIG, MULTI_TRIG, PLAIN,
            TRIG_A, TRIG_A,
        ];
        let mut s = start_with(decks.clone(), decks, 1, 7);
        let mut told = Told::default();
        let mut script = [
            TRIG_A, tuck, MULTI_TRIG, MULTI_TRIG, MULTI_TRIG, MULTI_TRIG, MULTI_TRIG, TRIG_A,
        ]
        .into_iter()
        .peekable();
        let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && a.kind == "trigger_order" {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1
                && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                    script.next();
                    return Act::Pick(id);
                }
            Act::Default
        });
        let m = a.options.len();
        assert_eq!(m, 16, "expected 16 simultaneous triggers, got {m}");
        let ns: Vec<Option<i64>> = a.options.iter().map(|o| o.n).collect();
        let want: Vec<Option<i64>> = (0..m as i64).map(Some).collect();
        assert_eq!(ns, want);
        assert_eq!(a.options[m - 1].card, Some(i64::from(TRIG_A)));

        let groups: Vec<Vec<u32>> = a.options.iter().rev().map(|o| vec![o.id]).collect();
        let applied = s
            .answer_chain(0, a.tag, &groups)
            .unwrap_or_else(|e| panic!("{}", e.reason()));
        assert_eq!(applied, m - 1);
        drain(&mut s, &mut told);
        let srcs = stack_srcs(&mut s, 0);
        assert_eq!(srcs.len(), m);
        assert!(srcs[m - 1] >= SLOTS, "drawn TRIG_A at bottom: {srcs:?}");
        told
    };

    let wa = run(TUCK);
    let wb = run(TUCK_BOT);
    assert_worlds_equal("many_triggers_chain", &wa, &wb, &[0, 1, 2, 3, N], true);
}
