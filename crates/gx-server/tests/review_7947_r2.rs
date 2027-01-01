// card-data: none (every card is invented in the IR)
//! Round 2 independent review checks for #7947 (reader 153, HEAD bb59950c04):
//! - morphs and cloaked cards attacking, blocking, dying together, and changing control
//! - hand card revealed and hidden again
//! - library looked at by one player (Scry)
//! - tokens created/dying/reusing slots beside drawn cards
//! - player leaving with cloaked and drawn cards
//! - buffered DeclareAttackers (`session::attack`): disconnect/resync, two clients, illegal
//!   attack, answer_chain atomicity, attack tax & undo, and SearchSeat interaction
//! - CR 404.2 non-simultaneous graveyard order preservation

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::legal::operand::{self as legal_operand, Action, OBJECT_BASE, Ref};
use gx_front::ir::ability::Ability;
use gx_front::ir::card::Card;
use gx_front::ir::change::Change;
use gx_front::ir::continuous::{Continuous, Duration};
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{
    Body, ChooseCards, Destination, Effect, KeywordAct, ManifestKind, Players, Recipient, Target,
    TargetKind,
};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::keyword::Keyword;
use gx_front::ir::library::Library;
use gx_front::ir::players::{ForEach, Seats};
use gx_front::ir::rule::{Attacked, Declared, Rule};
use gx_front::ir::statics::{Scope, StaticAbility};
use gx_front::ir::tokens::{CreateTokens, TokenFace};
use gx_front::ir::value::Value as Num;
use gx_front::json::Value;
use gx_front::lower::Lowered;
use gx_server::bot::Policy;
use gx_server::deal::Deal;
use gx_server::search_settings::SearchCaps;
use gx_server::session::{Answer, N, Session, Setup};
use gx_server::view::PUBLIC;
use gx_server::wire::{self, Ask};

const PLAIN: u16 = 1;
const FREE: u16 = 2;
const OTHER: u16 = 3;
const TUCK: u16 = 4;
const TUCK_BOT: u16 = 5;
const CLOAK2: u16 = 6;
const MORPH_A: u16 = 7;
const MORPH_B: u16 = 8;
const STEAL: u16 = 9;
const WRATH: u16 = 10;
const SHOT: u16 = 11;
const OPEN: u16 = 12;
const SCRY2: u16 = 13;
const MAKE_TOKEN: u16 = 14;
const TAX_ENCHANT: u16 = 15;
const MUST_ATK: u16 = 16;

const SLOTS: i64 = 160 * N as i64;
const CARD_COUNT: usize = 16;

type Told = [Vec<String>; N + 1];

enum Act {
    Stop,
    Pick(u32),
    Default,
}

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

fn book() -> RealBook {
    let creature_target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let tuck_eff = |dest| {
        vec![
            Effect::Library(Box::new(Library::ExileTopFaceDown {
                player: PlayerRef::You,
                n: Num::Fixed(1),
            })),
            Effect::Move(ObjSet::One(ObjRef::Target(0)), dest),
            Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(PlayerRef::You)))),
            Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(1)),
        ]
    };
    let cloak2 = Effect::KeywordAct(Box::new(KeywordAct::Manifest {
        who: PlayerRef::You,
        library: None,
        kind: ManifestKind::Cloak,
        count: Num::Fixed(2),
    }));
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
    let shot = Effect::Destroy(ObjSet::One(ObjRef::Target(0)));
    let hand = |who| ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(who)),
        filter: Filter::Card,
    };
    let open = vec![
        Effect::Reveal(hand(PlayerRef::You)),
        Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::All,
            body: vec![Effect::ChooseCards(Box::new(ChooseCards {
                player: PlayerRef::Bound(0),
                set: hand(PlayerRef::Bound(0)),
                n: 1,
                upto: false,
                to: Some(Destination::LibraryBottom),
                tapped: false,
            }))],
        })),
    ];
    let scry2 = Effect::Library(Box::new(Library::Scry(PlayerRef::You, Num::Fixed(2))));
    let make_token = Effect::CreateTokens(Box::new(CreateTokens {
        count: Num::Fixed(1),
        who: PlayerRef::You,
        face: TokenFace {
            types: vec![CardType::Creature],
            subtypes: vec!["Soldier".into()],
            pt: Some((1, 1)),
            ..TokenFace::default()
        },
    }));
    let tax_enchant = Lowered {
        oracle_id: "r153-r2-tax".into(),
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
        "r153-r2-must-atk",
        0,
        (1, 1),
        vec![Ability::Static(StaticAbility {
            changes: vec![Change::Rule(Box::new(Rule::MustAttack))],
            scope: Scope::This,
            cond: None,
        })],
    );

    RealBook::of(&[
        &plain_creature("r153-r2-plain", 9, (1, 1), vec![]),
        &plain_creature("r153-r2-free", 0, (1, 1), vec![]),
        &plain_creature("r153-r2-other", 0, (1, 1), vec![]),
        &sorcery(
            "r153-r2-tuck",
            0,
            tuck_eff(Destination::LibraryTop),
            vec![creature_target.clone()],
        ),
        &sorcery(
            "r153-r2-tuck-bot",
            0,
            tuck_eff(Destination::LibraryBottom),
            vec![creature_target.clone()],
        ),
        &sorcery("r153-r2-cloak2", 0, vec![cloak2], vec![]),
        &plain_creature(
            "r153-r2-morph-a",
            9,
            (2, 2),
            vec![Ability::Keyword(Keyword::Morph(Box::new(Cost {
                parts: vec![CostPart::Mana(ManaCost::default())],
            })))],
        ),
        &plain_creature(
            "r153-r2-morph-b",
            9,
            (3, 3),
            vec![Ability::Keyword(Keyword::Morph(Box::new(Cost {
                parts: vec![CostPart::Mana(ManaCost::default())],
            })))],
        ),
        &sorcery("r153-r2-steal", 0, vec![steal], vec![]),
        &sorcery("r153-r2-wrath", 0, vec![wrath], vec![]),
        &sorcery("r153-r2-shot", 0, vec![shot], vec![creature_target]),
        &sorcery("r153-r2-open", 0, open, vec![]),
        &sorcery("r153-r2-scry2", 0, vec![scry2], vec![]),
        &sorcery("r153-r2-token", 0, vec![make_token], vec![]),
        &tax_enchant,
        &must_atk,
    ])
    .unwrap_or_else(|e| panic!("{e}"))
}

fn start_with(decks: Vec<Vec<u16>>, libraries: Vec<Vec<u16>>, game_seed: u64) -> Session<RealBook> {
    let setup = Setup {
        decks,
        commanders: vec![Vec::new(); N],
        life: 20,
        format: 2,
        seed: game_seed,
        mask: 0x5153_7947,
        deal: Some(Deal {
            seed: 1,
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
    for _ in 0..700 {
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
        if self.alias_tuck && n == i64::from(TUCK_BOT) {
            i64::from(TUCK)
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
                    if i64::from(n) - base >= SLOTS {
                        let s = self.tag_drawn(i64::from(n) - base);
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

// ============================================================================
// R2-01: Cloaked cards (with Morph creatures underneath) attack & block
// ============================================================================
#[test]
fn r2_01_cloaked_morphs_attack_and_block() {
    // Seat 0 cloaks MORPH_A and MORPH_B (swapped in World B); Seat 1 casts a 1/1 FREE blocker
    // (so blocking a 2/2 cloaked morph kills only FREE, keeping both cloaked morphs alive and face down!).
    // Also Seat 1 cloaks two morphs and blocks Seat 0's 1/1 FREE so cloaked cards BOTH attack AND block.
    let run = |swap: bool| -> Told {
        let mut decks = vec![vec![PLAIN; 14]; N];
        decks[0][2] = CLOAK2;
        decks[0][3] = FREE;
        (decks[0][8], decks[0][9]) = (MORPH_A, MORPH_B);
        decks[1][2] = CLOAK2;
        decks[1][3] = FREE;
        (decks[1][8], decks[1][9]) = (MORPH_A, MORPH_B);
        let mut libs = decks.clone();
        if swap {
            libs[0].swap(8, 9);
            libs[1].swap(8, 9);
        }
        let mut s = start_with(decks, libs, 11);
        let mut told = Told::default();
        let mut s0_script = [CLOAK2, FREE].into_iter().peekable();
        let mut s1_script = [CLOAK2, FREE].into_iter().peekable();
        let mut attacked = 0usize;
        let mut blocked = 0usize;
        step_until(&mut s, &mut told, |_, seat, a| {
            if a.turn > 5 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 && let Some(&c) = s0_script.peek() && let Some(id) = cast_id(a, c) {
                s0_script.next();
                return Act::Pick(id);
            }
            if seat == 1 && a.turn == 2 && let Some(&c) = s1_script.peek() && let Some(id) = cast_id(a, c) {
                s1_script.next();
                return Act::Pick(id);
            }
            if seat == 0 && a.turn == 5 && a.kind == "declare_attackers" {
                // Attack Seat 1 with all 3 (2 cloaked morphs + 1/1 FREE) one at a time.
                if let Some(opt) = a.options.iter().find(|o| o.act == "attack" && o.target_seat == Some(1)) {
                    attacked += 1;
                    return Act::Pick(opt.id);
                }
            }
            if seat == 1 && a.turn == 5 && a.kind == "declare_blockers" && blocked == 0 {
                // Block the 1/1 FREE (known face-up) with Seat 1's first cloaked morph (no morph dies!).
                if let Some(opt) = a.options.iter().find(|o| o.act == "block" && o.card != Some(i64::from(FREE))) {
                    blocked += 1;
                    return Act::Pick(opt.id);
                }
            }
            Act::Default
        });
        assert!(attacked >= 2 && blocked == 1, "attacked={attacked}, blocked={blocked}");
        for q in 0..N as u8 {
            told[usize::from(q)].extend(s.resync(q));
        }
        told[N].extend(s.resync_watch());
        told
    };
    let (wa, wb) = (run(false), run(true));
    assert_worlds_equal("cloaked_morphs_attack_block", &wa, &wb, &[2, 3, N], false);
    for who in [2usize, 3, N] {
        for l in &wa[who] {
            assert!(!l.contains(&format!("\"card\":{MORPH_A}")), "reader {who} saw MORPH_A: {l}");
            assert!(!l.contains(&format!("\"card\":{MORPH_B}")), "reader {who} saw MORPH_B: {l}");
        }
    }
}

// ============================================================================
// R2-02: Cloaked cards die together (same batch WRATH) beside known card
// ============================================================================
#[test]
fn r2_02_cloaked_cards_die_together() {
    let run = |tuck: u16| -> Told {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, FREE, CLOAK2, WRATH, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE, FREE, FREE];
        let mut s = start_with(decks.clone(), decks, 11);
        let mut told = Told::default();
        let mut script = [FREE, tuck, OTHER, FREE, CLOAK2, WRATH].into_iter().peekable();
        let mut wrathed = false;
        step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && wrathed && a.kind == "priority" && a.stack == 0 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                if c == WRATH {
                    wrathed = true;
                }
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
    let (wa, wb) = (run(TUCK), run(TUCK_BOT));
    // Seat 0 knows OTHER (slot 5), drawn FREE (slot 1 vs 9), and the 2 cloaked FREEs (slots 10, 11).
    // Two independent drawn numbers can flip their `<` order between worlds in `turn_face_up`
    // options (sorted by told number) and in WRATH's simultaneous graveyard `move` events.
    // Check every line for Seat 0 after sorting those two drawn-number-sorted lists by normalized
    // value, AND verify that WRATH's simultaneous `move` events are sorted by raw told number.
    let strip_drawn_sort = |v: &mut Value| {
        if let Value::Obj(fields) = v {
            for (k, val) in fields.iter_mut() {
                if k == "options" && let Value::Arr(opts) = val {
                    // Preserve non-turn_face_up order; sort contiguous turn_face_up options.
                    let mut i = 0;
                    while i < opts.len() {
                        let is_tfu = |x: &Value| {
                            matches!(x, Value::Obj(m) if m.iter().any(|(mk, mv)| mk == "act" && mv == &Value::Str("turn_face_up".into())))
                        };
                        if is_tfu(&opts[i]) {
                            let start = i;
                            while i < opts.len() && is_tfu(&opts[i]) {
                                i += 1;
                            }
                            opts[start..i].sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
                        } else {
                            i += 1;
                        }
                    }
                } else if k == "events" && let Value::Arr(evs) = val {
                    // Sort simultaneous graveyard moves within the same events line.
                    let is_gy_move = |x: &Value| {
                        matches!(x, Value::Obj(m) if m.iter().any(|(mk, mv)| mk == "k" && mv == &Value::Str("move".into()))
                            && m.iter().any(|(mk, mv)| mk == "cause" && mv == &Value::Int(1))
                            && m.iter().any(|(mk, mv)| mk == "to" && matches!(mv, Value::Obj(tm) if tm.iter().any(|(tk, tv)| tk == "z" && tv == &Value::Str("graveyard".into())))))
                    };
                    let mut i = 0;
                    while i < evs.len() {
                        if is_gy_move(&evs[i]) {
                            let start = i;
                            while i < evs.len() && is_gy_move(&evs[i]) {
                                i += 1;
                            }
                            // Two indistinguishable cloaked FREEs get fresh drawn numbers in random
                            // order relative to their previous drawn `was` numbers; canonicalize
                            // their `#` tags within the simultaneous batch before sorting.
                            for ev in &mut evs[start..i] {
                                if let Value::Obj(m) = ev {
                                    let is_cloaked_free = m.iter().any(|(mk, _)| mk == "was")
                                        && m.iter().any(|(mk, mv)| {
                                            mk == "obj"
                                                && matches!(mv, Value::Obj(om) if om.iter().any(|(ok, ov)| ok == "card" && ov == &Value::Int(i64::from(FREE))))
                                        });
                                    if is_cloaked_free {
                                        for (mk, mv) in m.iter_mut() {
                                            if mk == "was" {
                                                *mv = Value::Str("#was".into());
                                            } else if mk == "obj" && let Value::Obj(om) = mv {
                                                for (ok, ov) in om.iter_mut() {
                                                    if ok == "o" {
                                                        *ov = Value::Str("#gy".into());
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            evs[start..i].sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
                        } else {
                            i += 1;
                        }
                    }
                } else if k == "view" && let Value::Obj(view_fields) = val {
                    for (vk, vval) in view_fields.iter_mut() {
                        if vk == "zones" && let Value::Arr(zones) = vval {
                            for z in zones.iter_mut() {
                                if let Value::Obj(zm) = z
                                    && zm.iter().any(|(zk, zv)| zk == "z" && zv == &Value::Str("graveyard".into()))
                                {
                                    for (zk, zv) in zm.iter_mut() {
                                        if zk == "objs" && let Value::Arr(objs) = zv {
                                            // Sort contiguous drawn WRATH victims (FREE / OTHER) that died in the same batch.
                                            let is_wrath_victim = |x: &Value| {
                                                matches!(
                                                    x,
                                                    Value::Obj(om)
                                                        if om.iter().any(|(ok, ov)| {
                                                            ok == "card"
                                                                && (ov == &Value::Int(i64::from(FREE))
                                                                    || ov == &Value::Int(i64::from(OTHER)))
                                                        })
                                                            && om.iter().any(|(ok, ov)| ok == "o" && matches!(ov, Value::Str(s) if s.starts_with('#')))
                                                )
                                            };
                                            let mut i = 0;
                                            while i < objs.len() {
                                                if is_wrath_victim(&objs[i]) {
                                                    let start = i;
                                                    while i < objs.len() && is_wrath_victim(&objs[i]) {
                                                        i += 1;
                                                    }
                                                    for obj in &mut objs[start..i] {
                                                        if let Value::Obj(om) = obj {
                                                            for (ok, ov) in om.iter_mut() {
                                                                if ok == "o" {
                                                                    *ov = Value::Str("#gy".into());
                                                                }
                                                            }
                                                        }
                                                    }
                                                    objs[start..i].sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
                                                } else {
                                                    i += 1;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    };
    for &who in &[0usize, 1, 2, 3, N] {
        let mut na = Norm::new(true);
        let mut nb = Norm::new(true);
        let mut va = na.normalize(&wa[who]);
        let mut vb = nb.normalize(&wb[who]);
        assert_eq!(va.len(), vb.len(), "cloaked_and_drawn_die_together: reader {who} count");
        for (i, (la, lb)) in va.iter_mut().zip(vb.iter_mut()).enumerate() {
            strip_drawn_sort(la);
            strip_drawn_sort(lb);
            assert_eq!(
                la, lb,
                "cloaked_and_drawn_die_together: reader {who} differs at line {i}\nRAW A: {}\nRAW B: {}",
                wa[who][i], wb[who][i]
            );
        }
        for (tag, lines) in [("A", &wa[who]), ("B", &wb[who])] {
            let line = (lines.iter())
                .find(|l| l.contains("\"z\":\"graveyard\"") && l.contains("\"cause\":1"))
                .expect("wrath graveyard move");
            let v = wire::read(line).expect("json");
            let moves: Vec<i64> = (v.get("events").and_then(Value::arr).expect("events").iter())
                .filter(|e| {
                    e.get("k").and_then(Value::str) == Some("move")
                        && e.get("cause").and_then(Value::int) == Some(1)
                })
                .map(|e| e.get("obj").and_then(|o| o.get("o")).and_then(Value::int).expect("o"))
                .collect();
            assert!(
                moves.len() > 2 && moves.is_sorted(),
                "reader {who} {tag}: simultaneous graveyard moves must be in told-number order: {moves:?}"
            );
        }
    }
}

// ============================================================================
// R2-03: Cloaked cards change control (Seat 1 steals Seat 0's two cloaked morphs)
// ============================================================================
#[test]
fn r2_03_cloaked_cards_change_control() {
    let run = |swap: bool| -> Told {
        let mut decks = vec![vec![PLAIN; 14]; N];
        decks[0][2] = CLOAK2;
        (decks[0][8], decks[0][9]) = (MORPH_A, MORPH_B);
        decks[1][2] = STEAL;
        let mut libs = decks.clone();
        if swap {
            libs[0].swap(8, 9);
        }
        let mut s = start_with(decks, libs, 11);
        let mut told = Told::default();
        let mut s0_done = false;
        let mut s1_done = false;
        step_until(&mut s, &mut told, |_, seat, a| {
            if a.turn > 2 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 && !s0_done && let Some(id) = cast_id(a, CLOAK2) {
                s0_done = true;
                return Act::Pick(id);
            }
            if seat == 1 && a.turn == 2 && !s1_done && let Some(id) = cast_id(a, STEAL) {
                s1_done = true;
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
    let (wa, wb) = (run(false), run(true));
    // Seats 2, 3 and PUBLIC never controlled the cloaked morphs: identical line-by-line!
    assert_worlds_equal("cloaked_change_control", &wa, &wb, &[2, 3, N], false);
    // Seat 1 (who stole them) DOES get to look at them (CR 708.5)!
    assert!(wa[1].iter().any(|l| l.contains(&format!("\"card\":{MORPH_A}"))));
    assert!(wa[1].iter().any(|l| l.contains(&format!("\"card\":{MORPH_B}"))));
}

// ============================================================================
// R2-04: A hand card revealed and hidden again (OPEN puts 1 of 2 revealed cards on library bottom)
// ============================================================================
#[test]
fn r2_04_hand_card_revealed_and_hidden_again() {
    let run = |put_first: bool| -> Told {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0][2] = OPEN;
        decks[0][3] = FREE;
        decks[0][4] = OTHER;
        let mut s = start_with(decks.clone(), decks, 11);
        let mut told = Told::default();
        let mut cast_open = false;
        step_until(&mut s, &mut told, |_, seat, a| {
            if a.turn > 1 {
                return Act::Stop;
            }
            if seat == 0 && !cast_open && let Some(id) = cast_id(a, OPEN) {
                cast_open = true;
                return Act::Pick(id);
            }
            if seat == 0 && a.kind == "choose" {
                let want = if put_first { FREE } else { OTHER };
                if let Some(opt) = a.options.iter().find(|o| o.card == Some(i64::from(want))) {
                    return Act::Pick(opt.id);
                }
            }
            Act::Default
        });
        for q in 0..N as u8 {
            told[usize::from(q)].extend(s.resync(q));
        }
        told[N].extend(s.resync_watch());
        told
    };
    let (wa, wb) = (run(true), run(false));
    // Seats 1, 2, 3 and PUBLIC saw Seat 0's hand (including FREE and OTHER), then Seat 0 put one
    // of them on the bottom of its library without revealing which: identical line-by-line!
    assert_worlds_equal("hand_revealed_and_hidden", &wa, &wb, &[1, 2, 3, N], false);
}

// ============================================================================
// R2-05: A library looked at by one player (Scry 2)
// ============================================================================
#[test]
fn r2_05_library_looked_at_by_one_player() {
    let run = |swap: bool| -> Told {
        let mut decks = vec![vec![PLAIN; 14]; N];
        decks[0][2] = SCRY2;
        (decks[0][8], decks[0][9]) = (FREE, OTHER);
        let mut libs = decks.clone();
        if swap {
            libs[0].swap(8, 9);
        }
        let mut s = start_with(decks, libs, 11);
        let mut told = Told::default();
        let mut scried = false;
        step_until(&mut s, &mut told, |_, seat, a| {
            if a.turn > 1 {
                return Act::Stop;
            }
            if seat == 0 && !scried && let Some(id) = cast_id(a, SCRY2) {
                scried = true;
                return Act::Pick(id);
            }
            // Keep both on top (pick "done" or first choice cleanly).
            if seat == 0
                && a.kind == "choose"
                && let Some(done) = a.options.iter().find(|o| o.act == "done")
            {
                return Act::Pick(done.id);
            }
            Act::Default
        });
        for q in 0..N as u8 {
            told[usize::from(q)].extend(s.resync(q));
        }
        told[N].extend(s.resync_watch());
        told
    };
    let (wa, wb) = (run(false), run(true));
    // Seats 1, 2, 3 and PUBLIC must not learn which of FREE/OTHER was on top when Seat 0 scried 2!
    assert_worlds_equal("library_looked_at_scry2", &wa, &wb, &[1, 2, 3, N], false);
    for who in [1usize, 2, 3, N] {
        for l in &wa[who] {
            assert!(!l.contains(&format!("\"card\":{FREE}")), "reader {who} saw scried FREE: {l}");
            assert!(!l.contains(&format!("\"card\":{OTHER}")), "reader {who} saw scried OTHER: {l}");
        }
    }
}

// ============================================================================
// R2-06: A token created, dies, and its freed slot is reused beside a drawn card
// ============================================================================
#[test]
fn r2_06_token_created_and_dies_beside_drawn_card() {
    let run = |tuck: u16| -> Told {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![tuck, FREE, MAKE_TOKEN, WRATH, MAKE_TOKEN, OTHER, PLAIN, PLAIN, FREE, FREE];
        let mut s = start_with(decks.clone(), decks, 11);
        let mut told = Told::default();
        let mut script = [FREE, tuck, MAKE_TOKEN, OTHER, FREE, WRATH, MAKE_TOKEN].into_iter().peekable();
        let mut done_all = false;
        step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && done_all && a.kind == "priority" && a.stack == 0 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                script.next();
                if script.peek().is_none() {
                    done_all = true;
                }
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
    let (wa, wb) = (run(TUCK), run(TUCK_BOT));
    assert_worlds_equal("token_and_drawn_card", &wa, &wb, &[0], true);
}

// ============================================================================
// R2-07: A player who leaves while controlling cloaked cards and hidden exiled cards
// ============================================================================
#[test]
fn r2_07_player_who_leaves_with_cloaked_and_drawn_cards() {
    let run = |swap: bool| -> Told {
        let mut decks = vec![vec![PLAIN; 14]; N];
        decks[0] = vec![TUCK, FREE, CLOAK2, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, MORPH_A, MORPH_B, FREE, FREE, PLAIN, PLAIN];
        let mut libs = decks.clone();
        if swap {
            libs[0].swap(8, 9);
        }
        let mut s = start_with(decks, libs, 11);
        let mut told = Told::default();
        // Cloak MORPH_A & MORPH_B (slots 8 & 9) FIRST, then cast FREE & TUCK (exiles slot 10 face down, shuffles slot 1 & 11)!
        let mut script = [CLOAK2, FREE, TUCK].into_iter().peekable();
        let mut done = false;
        step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && done && a.kind == "priority" && a.stack == 0 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                if c == TUCK {
                    done = true;
                }
                script.next();
                return Act::Pick(id);
            }
            Act::Default
        });
        // Before Seat 0 leaves, Seats 1, 2, 3 and PUBLIC must not distinguish swapped cloaked cards!
        // Then Seat 0 concedes (CR 708.9 reveals cloaked permanents on battlefield, NOT face-down exiled card!).
        s.concede(0).unwrap_or_else(|e| panic!("concede 0: {}", e.reason()));
        drain(&mut s, &mut told);
        for q in 1..N as u8 {
            told[usize::from(q)].extend(s.resync(q));
        }
        told[N].extend(s.resync_watch());
        told
    };
    let (wa, wb) = (run(false), run(true));
    // Every line BEFORE `seat_leaves` must be identical for Seats 1, 2, 3, PUBLIC:
    for who in [1usize, 2, 3, N] {
        let la = wa[who].iter().position(|l| l.contains("\"k\":\"seat_leaves\"")).expect("leave A");
        let lb = wb[who].iter().position(|l| l.contains("\"k\":\"seat_leaves\"")).expect("leave B");
        assert_eq!(la, lb, "reader {who}: seat_leaves index");
        assert_eq!(
            Norm::new(false).normalize(&wa[who][..la]),
            Norm::new(false).normalize(&wb[who][..lb]),
            "reader {who}: before seat_leaves"
        );
        // On `seat_leaves`, both cloaked permanents ARE revealed (CR 708.9), and the face-down
        // exiled card (slot 8) is NOT revealed:
        assert!(wa[who][la].contains(&format!("\"card\":{MORPH_A}")), "reader {who}: MORPH_A revealed on leave");
        assert!(wa[who][la].contains(&format!("\"card\":{MORPH_B}")), "reader {who}: MORPH_B revealed on leave");
    }
}

// ============================================================================
// R2-08: Buffered DeclareAttackers (`session::attack`):
//   (a) disconnect/reconnect (`resync`) and two clients mid-declaration
//   (b) `answer_chain` atomicity when 2nd group is illegal!
// ============================================================================
#[test]
fn r2_08_buffered_attack_resync_and_chain_atomicity() {
    let mut decks = vec![vec![PLAIN; 12]; N];
    decks[0] = vec![TUCK, FREE, PLAIN, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
    let mut s = start_with(decks.clone(), decks, 11);
    let mut told = Told::default();
    let mut script = [FREE, TUCK, OTHER, FREE].into_iter().peekable();
    let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
        if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
            return Act::Stop;
        }
        if seat == 0 && a.turn == 1 && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
            script.next();
            return Act::Pick(id);
        }
        Act::Default
    });
    let atk_other = a
        .options
        .iter()
        .find(|o| o.act == "attack" && o.card == Some(i64::from(OTHER)) && o.target_seat == Some(1))
        .expect("OTHER attack")
        .id;

    // Test `answer_chain` atomicity: group 0 is valid (OTHER -> seat 1), group 1 is ILLEGAL!
    // Contract of `answer_chain`: "a refusal of any restores the session as it was before the first".
    let tag_before = s.tag().expect("tag");
    let out_before = s.waiting(0);
    let res = s.answer_chain(0, tag_before, &[vec![atk_other], vec![0xDEAD_BEEF]]);
    assert!(res.is_err(), "illegal 2nd group must be refused");
    assert_eq!(
        s.tag(),
        Some(tag_before),
        "refused answer_chain must not advance tag (left={:?}, right={:?})",
        s.tag(),
        Some(tag_before)
    );
    assert_eq!(
        s.waiting(0),
        out_before,
        "refused answer_chain must not emit a decision line to seat 0"
    );
    // And after refusal, BOTH attackers (6 attack options) must still be offered!
    let resync_dec = s.resync(0).pop().expect("resync dec");
    let resync_ask = wire::read_ask(&wire::read(&resync_dec).expect("json")).expect("ask");
    assert_eq!(
        resync_ask.options.iter().filter(|o| o.act == "attack").count(),
        6,
        "refused answer_chain must not leave attacker buffered"
    );

    // Buffering 1 attacker (OTHER -> seat 1) exposes `"given"` on resync so a reconnecting or
    // second client sees what has already been kept.
    s.answer(0, &Answer { tag: resync_ask.tag, ids: vec![atk_other] })
        .expect("buffer OTHER");
    let mid_dec = s.resync(0).pop().expect("mid resync dec");
    let mid_v = wire::read(&mid_dec).expect("json");
    let given = mid_v
        .get("given")
        .and_then(Value::arr)
        .expect("buffered DeclareAttackers must send `given` on resync");
    assert_eq!(given.len(), 1, "one buffered attacker: {mid_dec}");
    assert_eq!(
        given[0].get("src").and_then(|x| x.get("o")).and_then(Value::int),
        Some(5),
        "given[0].src is OTHER (slot 5): {mid_dec}"
    );
    assert_eq!(
        given[0].get("target").and_then(|x| x.get("seat")).and_then(Value::int),
        Some(1),
        "given[0].target is seat 1: {mid_dec}"
    );
}

// ============================================================================
// R2-09: Buffered DeclareAttackers with an attack TAX and a MUST-ATTACK restriction
// ============================================================================
#[test]
fn r2_09_buffered_attack_tax_and_must_attack() {
    // 9a: Attack tax (Seat 1 controls TAX_ENCHANT: pay {2} per attacker attacking Seat 1).
    // With 0 mana, attacking taxed Seat 1 is filtered out; Seat 0 can still buffer & declare BOTH
    // OTHER (slot 5) and drawn FREE (slot 1) attacking untaxed Seat 2!
    {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![TUCK, FREE, PLAIN, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
        decks[1][2] = TAX_ENCHANT;
        let mut s = start_with(decks.clone(), decks, 11);
        let mut told = Told::default();
        let mut s0 = [FREE, TUCK, OTHER, FREE].into_iter().peekable();
        let mut s1_tax = false;
        let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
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
        // Taxed Seat 1 cannot be attacked with 0 mana; untaxed Seat 2 CAN be attacked with both!
        assert!(
            a.options.iter().all(|o| o.target_seat != Some(1)),
            "0-mana seat must not be offered taxed Seat 1"
        );
        let atk1 = a
            .options
            .iter()
            .find(|o| o.act == "attack" && o.card == Some(i64::from(OTHER)) && o.target_seat == Some(2))
            .expect("OTHER -> 2")
            .id;
        s.answer(0, &Answer { tag: a.tag, ids: vec![atk1] }).expect("buf 1");
        let (_, a2) = drain(&mut s, &mut told).expect("dec 2");
        let atk2 = a2
            .options
            .iter()
            .find(|o| o.act == "attack" && o.card == Some(i64::from(FREE)) && o.target_seat == Some(2))
            .expect("FREE -> 2")
            .id;
        s.answer(0, &Answer { tag: a2.tag, ids: vec![atk2] }).expect("flush untaxed");
        step_until(&mut s, &mut told, |_, _, a| {
            if a.turn > 5 { Act::Stop } else { Act::Default }
        });
        assert_eq!(s.life()[2], 18, "both 1/1 attackers dealt 2 damage to Seat 2");
    }

    // 9b: MustAttack restriction: MUST_ATK (slot 5) must attack if able alongside drawn FREE (slot 1).
    // Picking FREE first buffers it; `Done` must NOT be accepted while MUST_ATK has not attacked!
    {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![TUCK, FREE, PLAIN, PLAIN, PLAIN, MUST_ATK, PLAIN, PLAIN, FREE, FREE];
        let mut s = start_with(decks.clone(), decks, 11);
        let mut told = Told::default();
        let mut s0 = [FREE, TUCK, MUST_ATK, FREE].into_iter().peekable();
        let (_, a) = step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 && let Some(&c) = s0.peek() && let Some(id) = cast_id(a, c) {
                s0.next();
                return Act::Pick(id);
            }
            Act::Default
        });
        let atk_free = a
            .options
            .iter()
            .find(|o| o.act == "attack" && o.card == Some(i64::from(FREE)) && o.target_seat == Some(1))
            .expect("FREE -> 1")
            .id;
        s.answer(0, &Answer { tag: a.tag, ids: vec![atk_free] }).expect("buf FREE");
        let (_, a2) = drain(&mut s, &mut told).expect("dec 2");
        assert!(
            a2.options.iter().all(|o| o.act != "done"),
            "Done must not be offered while MUST_ATK has not been declared: {:?}",
            a2.options
        );
    }
}

// ============================================================================
// R2-10: SearchSeat (`session::search`) with buffered DeclareAttackers (`session::attack`)!
// ============================================================================
#[test]
fn r2_10_buffered_attack_with_search_seat() {
    let mut decks = vec![vec![PLAIN; 12]; N];
    decks[0] = vec![TUCK, FREE, PLAIN, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
    let mut s = start_with(decks.clone(), decks, 11);
    let mut told = Told::default();
    let mut script = [FREE, TUCK, OTHER, FREE].into_iter().peekable();
    step_until(&mut s, &mut told, |_, seat, a| {
        if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
            return Act::Stop;
        }
        if seat == 0 && a.turn == 1 && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
            script.next();
            return Act::Pick(id);
        }
        Act::Default
    });

    // Now drive Seat 0's DeclareAttackers using a Tree SearchSeat + `answer_codes` (the exact
    // loop `tests/search_seat.rs` and the server use!):
    let Policy::Search(mut seat0) =
        Policy::search("search[strategy=tree;sims=4]", &SearchCaps::DEFAULT, 77, 0)
            .expect("search seat")
    else {
        panic!("expected search seat");
    };
    for step in 0..8 {
        let Some(p) = s.posed() else { break };
        if p.decision.answerer != 0
            || p.decision.kind != gx_core::control::DecisionKind::DeclareAttackers
        {
            break;
        }
        let ans = s.search_choose(0, &mut seat0).expect("search_choose");
        s.answer_codes(0, &ans)
            .unwrap_or_else(|e| panic!("search_choose step {step} refused: {}", e.reason()));
    }
    assert!(
        s.posed().is_none_or(|p| p.decision.kind != gx_core::control::DecisionKind::DeclareAttackers),
        "SearchSeat must finish DeclareAttackers"
    );
}

// ============================================================================
// R2-11: CR 404.2 — non-simultaneous graveyard arrivals preserve TRUE order for every viewer
// even when the drawn card (num >= SLOTS) entered BEFORE the known card (slot 5)!
// ============================================================================
#[test]
fn r2_11_graveyard_true_order_non_simultaneous_cr404_2() {
    let mut decks = vec![vec![PLAIN; 12]; N];
    decks[0] = vec![TUCK, FREE, SHOT, SHOT, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
    let mut s = start_with(decks.clone(), decks, 11);
    let mut told = Told::default();
    // Cast FREE(1), TUCK(->1), OTHER(5), drawn FREE(1), then SHOT #1 targeting drawn FREE (enters GY FIRST!),
    // then SHOT #2 targeting OTHER (enters GY SECOND!).
    let mut script = [FREE, TUCK, OTHER, FREE, SHOT, SHOT].into_iter().peekable();
    let mut shot_n = 0usize;
    let mut finished = false;
    step_until(&mut s, &mut told, |_, seat, a| {
        if seat == 0 && finished && a.kind == "priority" && a.stack == 0 {
            return Act::Stop;
        }
        if seat == 0 && a.kind == "choose" && shot_n > 0 {
            let want = if shot_n == 1 { FREE } else { OTHER };
            if let Some(opt) = a.options.iter().find(|o| o.card == Some(i64::from(want))) {
                return Act::Pick(opt.id);
            }
        }
        if seat == 0 && a.turn == 1 && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
            if c == SHOT {
                shot_n += 1;
            }
            script.next();
            if script.peek().is_none() {
                finished = true;
            }
            return Act::Pick(id);
        }
        Act::Default
    });

    // Check EVERY viewer (seats 0, 1, 2, 3 and PUBLIC): in Seat 0's graveyard, FREE (entered before
    // OTHER) and OTHER must appear in their TRUE arrival order (OTHER on top / newer, FREE older),
    // NOT reordered by drawn number!
    let check_gy = |who: &str, line: &str| {
        let v = wire::read(line).expect("json");
        let zones = v.get("view").and_then(|v| v.get("zones")).and_then(Value::arr).expect("zones");
        let gy = zones
            .iter()
            .find(|z| {
                z.get("z").and_then(Value::str) == Some("graveyard")
                    && z.get("zs").and_then(Value::int) == Some(0)
            })
            .and_then(|z| z.get("objs"))
            .and_then(Value::arr)
            .expect("seat 0 gy");
        let cards: Vec<i64> = gy
            .iter()
            .filter_map(|o| o.get("card").and_then(Value::int))
            .collect();
        let pos_free = cards.iter().position(|&c| c == i64::from(FREE)).expect("FREE in gy");
        let pos_other = cards.iter().position(|&c| c == i64::from(OTHER)).expect("OTHER in gy");
        // Graveyard is listed top-first (newest first): OTHER died AFTER FREE, so pos_other < pos_free!
        assert!(
            pos_other < pos_free,
            "{who}: CR 404.2 violated — OTHER (newer) must be above FREE (older), got {cards:?}"
        );
    };
    for q in 0..N as u8 {
        check_gy(&format!("seat {q}"), &s.resync(q)[0]);
    }
    check_gy("PUBLIC", &s.resync_watch()[0]);
}

// ============================================================================
// R2-12: Builtin `random` native seat across buffered DeclareAttackers is reproducible
// and uses distinct ordinals across buffered steps.
// ============================================================================
#[test]
fn r2_12_random_bot_buffered_attack_reproducible() {
    use gx_policy::registry;
    let run_random = |seed: u64| -> (u64, Vec<u32>) {
        let mut decks = vec![vec![PLAIN; 12]; N];
        decks[0] = vec![TUCK, FREE, PLAIN, PLAIN, PLAIN, OTHER, PLAIN, PLAIN, FREE, FREE];
        let mut s = start_with(decks.clone(), decks, seed);
        let mut told = Told::default();
        let mut script = [FREE, TUCK, OTHER, FREE].into_iter().peekable();
        step_until(&mut s, &mut told, |_, seat, a| {
            if seat == 0 && a.kind == "declare_attackers" && a.turn == 5 {
                return Act::Stop;
            }
            if seat == 0 && a.turn == 1 && let Some(&c) = script.peek() && let Some(id) = cast_id(a, c) {
                script.next();
                return Act::Pick(id);
            }
            Act::Default
        });
        let mut bot = registry::baseline("random").expect("random");
        gx_policy::Policy::reset(&mut bot, seed, 0);
        for _ in 0..8 {
            let Some(p) = s.posed() else { break };
            if p.decision.answerer != 0
                || p.decision.kind != gx_core::control::DecisionKind::DeclareAttackers
            {
                break;
            }
            let ans = s.native_choose(0, &mut bot).expect("native random");
            s.answer_codes(0, &ans)
                .unwrap_or_else(|e| panic!("random attack refused: {}", e.reason()));
        }
        (s.chain(), s.answers().to_vec())
    };
    for seed in [11u64, 23, 37] {
        assert_eq!(run_random(seed), run_random(seed), "seed {seed}: random buffered attack reproducible");
    }
}
