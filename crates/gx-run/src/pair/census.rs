//! The behaviour census (nets G2): what each seat did and when, counted by
//! playing a `gxgame/1` record again under the `Full` journal.
//!
//! Report only, and off the measurement path: `pair` never calls it. A
//! record is replayed from its choices exactly as [`record::replay`] does,
//! checked turn hash by turn hash, while a [`Watch`] keeps every event the
//! engine journals. Events are counted only once no undo mark is open, so a
//! cast the engine rolls back (CR 601.2, 734.1) is never counted.
//!
//! Each seat's [`Counts`] are named counters, summed per seed and arm by
//! the `census` binary and read into rates by `census reduce`:
//!
//! - `cast.<whose>.<step>.<stack>.<class>`: spells cast (CR 601.2i), by whose
//!   turn (`own`, `other`), step (CR 500.1), whether the stack held anything
//!   (`empty`, `resp`) and the printed class of the face cast; `flash.*` the
//!   same for a non-instant face with flash (CR 702.8a), `act.*` for
//!   activated abilities (CR 602.2), `tag.<counter|removal>.*` for spells the
//!   printed-facts table classes so.
//! - `land.<step>`, `land.drops`: lands played (CR 305.1); `landmiss.avail`
//!   own turns a land play was listed, `landmiss.missed` those with none
//!   played; `curve.<k>.n` and `curve.<k>.made`: the seat's `k`-th turn ended
//!   with `k` or more lands.
//! - `mana.made.<whose>`, `mana.spent.<whose>`: units added and spent
//!   (CR 106.4, 601.2h); `mana.lost.<whose>.<step>`: units in the pool when it
//!   emptied at a step's end (CR 500.4). `check.pool` counts settle points
//!   where the pool counted from events differs from the store's: always 0.
//! - Holding, at the seat's first priority in another seat's turn:
//!   `hold.windows`, `hold.open` (untapped mana sources, summed),
//!   `hold.castable` (an instant-speed card in hand was listed to cast),
//!   `hold.castable_cast` and `hold.castable_spent` (of those turns, the seat
//!   cast an instant-speed spell, or spent mana, before the turn ended),
//!   `hold.spent`.
//! - `delay.main`: instant-speed spells cast in a main phase on an empty
//!   stack; `delay.free`: those whose caster ended the turn with at least the
//!   spell's mana value in untapped sources. `idle.own`: untapped sources at
//!   the end of the seat's own turn, summed.
//! - `atk.turns`, `atk.took`, `atk.able`, `atk.decl`: own turns an attack
//!   was listed, those with one declared, the creatures listed, the attackers
//!   declared (CR 508.1); `blk.*` the same for blocks (CR 509.1).
//! - `mull.hands.<lands>`, `mull.took.<lands>`: opening hands by land count,
//!   and the mulligans taken on them (CR 103.5).
//! - `turns.own`, `turns.other`, `games`.
//!
//! Untapped sources are battlefield permanents whose printed face makes
//! mana (`gx_encode::facts`), one each, as `hbot` counts them.

use std::collections::BTreeMap;

use gx_core::control::{DecisionKind, step::id};
use gx_core::legal::operand::{Action, decode};
use gx_encode::facts::{FaceFacts, kind};
use gx_log::game::{Game, Header};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{Event, EventKind as K, mana, push_ability};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Cause, status};
use gx_view::ce::part::Program;

use super::game::{Live, N, St, Tables};
use super::record::{self, Tape};

/// One seat's named counters.
pub type Counts = BTreeMap<String, u64>;

/// Step names by step id (CR 500.1, `gx_core::control::step::id`).
const STEPS: [&str; 12] = [
    "untap",
    "upkeep",
    "draw",
    "main1",
    "combat",
    "attackers",
    "blockers",
    "damage",
    "endcombat",
    "main2",
    "end",
    "cleanup",
];
/// Own turns the land curve follows.
const CURVE: u32 = 6;
const ACTIVE: usize = core::mem::offset_of!(SeatHeader, active);

/// A step's name in the census keys (CR 500.1), `other` past the table.
pub fn step_name(s: u8) -> &'static str {
    STEPS.get(usize::from(s)).copied().unwrap_or("other")
}

/// A printed face's class: the first of land, creature, planeswalker,
/// instant, sorcery, artifact, enchantment its types hold (CR 205.2a).
pub fn class(types: u16) -> &'static str {
    let order = [
        (ty::LAND, "land"),
        (ty::CREATURE, "creature"),
        (ty::PLANESWALKER, "planeswalker"),
        (ty::INSTANT, "instant"),
        (ty::SORCERY, "sorcery"),
        (ty::ARTIFACT, "artifact"),
        (ty::ENCHANTMENT, "enchantment"),
    ];
    order
        .iter()
        .find(|(t, _)| types & t != 0)
        .map_or("other", |(_, n)| n)
}

/// An event and what the store said of its object after the answer that
/// journalled it.
#[derive(Clone, Copy, Debug)]
pub struct Note {
    /// The event.
    pub ev: Event,
    /// Objects on the stack at the decision whose answer journalled it.
    pub stack: u16,
    /// The object's card, face and controller.
    pub card: u16,
    /// Its face.
    pub face: u8,
    /// Its controller.
    pub controller: u8,
    /// It is a spell: a stack object with no stack source.
    pub spell: bool,
}

/// The `Full` log the census replays under: the events since the last
/// settle point, cut back on a rollback.
#[derive(Default)]
pub struct Watch {
    base: u64,
    evs: Vec<Event>,
    notes: Vec<Note>,
    stack: u16,
}

impl FullLog for Watch {
    fn append(&mut self, ev: &Event) {
        self.evs.push(*ev);
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.base + self.evs.len() as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        let tail = self.base + self.evs.len() as u64;
        if mark.ring_tail < self.base {
            return Err(FullLogError::Overwritten {
                mark: mark.ring_tail,
                oldest: self.base,
            });
        }
        if mark.ring_tail > tail {
            return Err(FullLogError::Ahead {
                mark: mark.ring_tail,
                tail,
            });
        }
        Ok(())
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.check(mark)?;
        let keep = (mark.ring_tail - self.base) as usize;
        self.evs.truncate(keep);
        self.notes.truncate(keep);
        Ok(())
    }
}

/// What a seat did this turn, closed at the next `TurnBegin`.
#[derive(Clone, Default)]
struct Turn {
    window: [bool; N],
    castable: [bool; N],
    cast_quick: [bool; N],
    spent: [bool; N],
    land_offered: [bool; N],
    land_played: [bool; N],
    atk_able: [Option<u64>; N],
    atk_took: [bool; N],
    blk_able: [Option<u64>; N],
    blk_took: [bool; N],
    /// Instant-speed main-phase casts on an empty stack: seat, mana value.
    delay: Vec<(usize, u8)>,
}

/// The counting side of a replay.
pub struct Census<'t> {
    t: &'t Tables,
    /// Each seat's counters.
    pub counts: [Counts; N],
    turn: Turn,
    open: bool,
    active: usize,
    step: u8,
    ending: Option<u8>,
    pool: [u64; N],
    own_turns: [u32; N],
    sources: [u64; N],
    lands: [u64; N],
    mulled: [bool; N],
    pushed: Vec<(u16, u16)>,
}

fn add(c: &mut Counts, key: impl Into<String>, n: u64) {
    if n != 0 {
        *c.entry(key.into()).or_insert(0) += n;
    }
}

impl<'t> Census<'t> {
    /// A census of the game `g` is at, before its first decision.
    pub fn new(g: &St, t: &'t Tables) -> Census<'t> {
        Census {
            t,
            counts: core::array::from_fn(|_| Counts::from([("games".to_owned(), 1)])),
            turn: Turn::default(),
            open: g.turn_plan.turn_no > 0,
            active: usize::from(g.header.seat_fields[ACTIVE]),
            step: g.turn_plan.cursor,
            ending: None,
            pool: [0; N],
            own_turns: [0; N],
            sources: [0; N],
            lands: [0; N],
            mulled: [false; N],
            pushed: Vec::new(),
        }
    }

    fn whose(&self, s: usize) -> &'static str {
        if s == self.active { "own" } else { "other" }
    }

    /// Reads the store at a decision: each seat's untapped sources and lands,
    /// and what `codes` offer the answerer; `i` is the answer.
    pub fn decision(&mut self, live: &Live, codes: &[u32], i: u16) -> u16 {
        let (g, t) = (&*live.g, self.t);
        let (bf, hand_of) = (zone::battlefield(N), |s: usize| zone::hand(s));
        let (mut stack, mut hand_lands) = (0u16, [0u64; N]);
        self.sources = [0; N];
        self.lands = [0; N];
        for sl in &g.slots {
            let c = usize::from(sl.controller());
            if sl.zone == zone::stack(N) {
                stack += 1;
            }
            if sl.card == 0 || c >= N {
                continue;
            }
            let land = t.book.face(sl.card, sl.face).types & ty::LAND != 0;
            if sl.zone == bf {
                let f = t.facts.get(sl.card, sl.face).or(t.facts.get(sl.card, 0));
                let makes = f.is_some_and(|f| f.produces != 0 || f.produces_any);
                self.sources[c] += u64::from(makes && sl.status & status::TAPPED == 0);
                self.lands[c] += u64::from(land);
            } else if let Some(s) = (0..N).find(|&s| sl.zone == hand_of(s)) {
                hand_lands[s] += u64::from(land);
            }
        }
        let dec = live.dec;
        let a = usize::from(dec.answerer).min(N - 1);
        let own = a == self.active;
        let (mut attackers, mut blockers) = (Vec::new(), Vec::new());
        let mut quick_in_hand = false;
        for &code in codes {
            match decode(code) {
                Action::PlayLand { .. } if own => self.turn.land_offered[a] = true,
                Action::Cast { slot, face, .. } => {
                    let sl = g
                        .slots
                        .get(usize::from(slot))
                        .filter(|sl| sl.zone == hand_of(a));
                    quick_in_hand |= sl
                        .and_then(|sl| t.facts.get(sl.card, face))
                        .is_some_and(|f| f.kind & (kind::INSTANT | kind::FLASH) != 0);
                }
                Action::Attack { slot, .. } => attackers.push(slot),
                Action::Block { slot, .. } => blockers.push(slot),
                _ => {}
            }
        }
        let c = &mut self.counts[a];
        if !own && dec.kind == DecisionKind::Priority && !self.turn.window[a] {
            self.turn.window[a] = true;
            self.turn.castable[a] = quick_in_hand;
            add(c, "hold.windows", 1);
            add(c, "hold.open", self.sources[a]);
        }
        for (list, able) in [
            (&mut attackers, &mut self.turn.atk_able[a]),
            (&mut blockers, &mut self.turn.blk_able[a]),
        ] {
            list.sort_unstable();
            list.dedup();
            if !list.is_empty() && able.is_none() {
                *able = Some(list.len() as u64);
            }
        }
        let chosen = codes.get(usize::from(i)).map(|&x| decode(x));
        match chosen {
            Some(Action::Attack { .. }) => {
                self.turn.atk_took[a] = true;
                add(c, "atk.decl", 1);
            }
            Some(Action::Block { .. }) => {
                self.turn.blk_took[a] = true;
                add(c, "blk.decl", 1);
            }
            Some(k @ (Action::Keep | Action::Mulligan)) if !self.mulled[a] => {
                self.mulled[a] = true;
                let n = hand_lands[a].min(7);
                add(c, format!("mull.hands.{n}"), 1);
                add(
                    c,
                    format!("mull.took.{n}"),
                    u64::from(k == Action::Mulligan),
                );
            }
            _ => {}
        }
        stack
    }

    /// Notes the events of the last answer from the store as it now is, and
    /// counts every noted event once no undo mark is open.
    pub fn settle(&mut self, g: &mut St, w: &mut Watch) {
        for ev in &w.evs[w.notes.len()..] {
            let o = ObjRef::from_u32(ev.a);
            let sl = g.slots.get(usize::from(o.slot));
            w.notes.push(Note {
                ev: *ev,
                stack: w.stack,
                card: sl.map_or(0, |s| s.card),
                face: sl.map_or(0, |s| s.face),
                controller: sl.map_or(u8::MAX, |s| s.controller()),
                spell: sl.is_some_and(|s| s.stack_source == 0),
            });
        }
        if g.mark_buffer.is_open() {
            return;
        }
        w.base += w.evs.len() as u64;
        w.evs.clear();
        let notes = core::mem::take(&mut w.notes);
        for n in &notes {
            self.event(n);
        }
        w.notes = notes;
        w.notes.clear();
        for (s, &have) in self.pool.iter().enumerate() {
            let cells = gx_core::mana::pool(g, s as u8);
            let store: u64 = cells.iter().map(|&c| u64::from(mana::count(c))).sum();
            if store != have {
                add(&mut self.counts[s], "check.pool", 1);
            }
        }
    }

    /// Counts one event, in journal order.
    pub fn event(&mut self, n: &Note) {
        let ev = &n.ev;
        let s = usize::from(ev.seat());
        let step = step_name(self.ending.unwrap_or(self.step));
        let k = ev.kind & 0x7f;
        if k == K::TurnBegin as u8 {
            self.close();
            self.open = true;
            self.active = s.min(N - 1);
        } else if k == K::StepBegin as u8 {
            self.step = ev.c() as u8;
            self.ending = None;
        } else if k == K::StepEnd as u8 {
            self.ending = Some(ev.c() as u8);
        } else if s < N && (k == K::AddMana as u8 || k == K::SpendMana as u8) {
            let units = u64::from((ev.c() >> 16) & 0xff);
            let key = mana::key_of(ev.c());
            let whose = self.whose(s);
            if k == K::AddMana as u8 && mana::ty(key) != mana::NO_TYPE {
                self.pool[s] += units;
                add(&mut self.counts[s], format!("mana.made.{whose}"), units);
            } else if k == K::SpendMana as u8 {
                self.pool[s] = self.pool[s].saturating_sub(units);
                self.turn.spent[s] = true;
                add(&mut self.counts[s], format!("mana.spent.{whose}"), units);
            }
        } else if s < N && k == K::EmptyPool as u8 {
            let lost = core::mem::take(&mut self.pool[s]);
            let key = format!("mana.lost.{}.{step}", self.whose(s));
            add(&mut self.counts[s], key, lost);
        } else if k == K::PushSpell as u8 {
            self.pushed.push((ObjRef::from_u32(ev.a).slot, n.stack));
        } else if k == K::CastCommitted as u8 && n.spell {
            let slot = ObjRef::from_u32(ev.a).slot;
            let at = self.pushed.iter().position(|p| p.0 == slot);
            let stack = at.map_or(n.stack, |i| self.pushed.swap_remove(i).1);
            self.cast(n, stack);
        } else if k == K::PushAbility as u8 && ev.flags() & push_ability::ACTIVATED_FLAG != 0 {
            let stack = if n.stack == 0 { "empty" } else { "resp" };
            let key = format!("act.{}.{}.{stack}", self.whose(s.min(N - 1)), step);
            add(&mut self.counts[s.min(N - 1)], key, 1);
        } else if k == K::ZoneMove as u8 && ev.cause == Cause::Play as u8 {
            let c = usize::from(n.controller).min(N - 1);
            self.turn.land_played[c] = true;
            add(&mut self.counts[c], format!("land.{step}"), 1);
            add(&mut self.counts[c], "land.drops", 1);
        }
    }

    fn cast(&mut self, n: &Note, stack: u16) {
        let s = usize::from(n.controller).min(N - 1);
        let types = if n.card == 0 {
            0
        } else {
            self.t.book.face(n.card, n.face).types
        };
        let f = self.t.facts.get(n.card, n.face).copied();
        let f = f.unwrap_or(FaceFacts::NONE);
        let instant = types & ty::INSTANT != 0;
        let quick = instant || f.has(kind::FLASH);
        let (whose, step) = (self.whose(s), step_name(self.step));
        let st = if stack == 0 { "empty" } else { "resp" };
        let c = &mut self.counts[s];
        add(c, format!("cast.{whose}.{step}.{st}.{}", class(types)), 1);
        if quick && !instant {
            add(c, format!("flash.{whose}.{step}.{st}"), 1);
        }
        for (bit, name) in [(kind::COUNTER, "counter"), (kind::REMOVAL, "removal")] {
            if f.has(bit) {
                add(c, format!("tag.{name}.{whose}.{step}.{st}"), 1);
            }
        }
        self.turn.cast_quick[s] |= quick && s != self.active;
        if quick && stack == 0 && (self.step == id::MAIN1 || self.step == id::MAIN2) {
            self.turn.delay.push((s, f.mv));
        }
    }

    /// Closes the turn in progress.
    fn close(&mut self) {
        if !self.open {
            return;
        }
        let a = self.active;
        let tn = core::mem::take(&mut self.turn);
        self.own_turns[a] += 1;
        let k = self.own_turns[a];
        let c = &mut self.counts[a];
        add(c, "turns.own", 1);
        add(c, "idle.own", self.sources[a]);
        if k <= CURVE {
            add(c, format!("curve.{k}.n"), 1);
            add(
                c,
                format!("curve.{k}.made"),
                u64::from(self.lands[a] >= u64::from(k)),
            );
        }
        if tn.land_offered[a] {
            add(c, "landmiss.avail", 1);
            add(c, "landmiss.missed", u64::from(!tn.land_played[a]));
        }
        if let Some(able) = tn.atk_able[a] {
            add(c, "atk.turns", 1);
            add(c, "atk.able", able);
            add(c, "atk.took", u64::from(tn.atk_took[a]));
        }
        for (s, c) in self.counts.iter_mut().enumerate() {
            if s == a {
                continue;
            }
            if tn.window[s] {
                add(c, "turns.other", 1);
                add(c, "hold.spent", u64::from(tn.spent[s]));
            }
            if tn.castable[s] {
                add(c, "hold.castable", 1);
                add(c, "hold.castable_cast", u64::from(tn.cast_quick[s]));
                add(c, "hold.castable_spent", u64::from(tn.spent[s]));
            }
            if let Some(able) = tn.blk_able[s] {
                add(c, "blk.turns", 1);
                add(c, "blk.able", able);
                add(c, "blk.took", u64::from(tn.blk_took[s]));
            }
        }
        for (s, mv) in tn.delay {
            add(&mut self.counts[s], "delay.main", 1);
            add(
                &mut self.counts[s],
                "delay.free",
                u64::from(self.sources[s] >= u64::from(mv)),
            );
        }
    }
}

/// Plays the recorded game `g` of run `h` again from its choices under the
/// `Full` journal and counts it: each seat's counters, by seat. `Err` is a
/// replay that differs from the record, named as [`record::replay`] names it.
pub fn count(t: &Tables, h: &Header, g: &Game) -> Result<[Counts; N], String> {
    let shift = record::replay_shift(t, h, g);
    let mut live = Live::begin_rotated(t, g.seed, shift)?;
    let mut c = Census::new(&live.g, t);
    let mut w = Watch::default();
    let mut tape = Tape::default();
    tape.after(&live.g, 0);
    let (mut used, mut out, mut r) = (0usize, false, Ok(()));
    while live.decisions < h.cap {
        let codes = live.codes(t);
        if codes.is_empty() {
            let (at, posed) = (live.decisions, live.dec.count);
            r = Err(format!("no legal answer at decision {at} ({posed} posed)"));
            break;
        }
        let Some(&i) = g.choices.get(used) else {
            out = true;
            break;
        };
        used += 1;
        tape.choice(i);
        w.stack = c.decision(&live, &codes, i);
        match live.apply_with::<Full, Watch>(t, i, &mut w) {
            Ok(more) => {
                c.settle(&mut live.g, &mut w);
                tape.after(&live.g, live.decisions);
                if !more {
                    break;
                }
            }
            Err(e) => {
                r = Err(e);
                break;
            }
        }
    }
    tape.end(&live.g);
    c.close();
    let got = r.map(|()| live.played());
    let again = tape.game(t.seats, g.seed, usize::from(g.rotation), &got);
    record::agree(g, &again, used, out)?;
    Ok(c.counts)
}
