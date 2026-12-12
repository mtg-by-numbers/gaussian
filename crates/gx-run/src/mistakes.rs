//! `gx-run::mistakes`: per-arm visible mistake and game-length counters over
//! recorded `gxgame/1` games.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-run`) and
//! `docs/search-bot.md`.
//!
//! Each counter is a fact about the board, not a judgement: some of these
//! plays are right. Report-only; off unless asked, with zero cost on `pair`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use gx_core::control::{Decision, DecisionKind, step::id};
use gx_core::legal::operand::{Action, Ref, decode};
use gx_encode::facts::{CardFacts, kind};
use gx_log::game::{End, Game, Header};
use gx_prog::subtype_kinds::ty;
use gx_state::event::mana;
use gx_state::facts;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::chars::kw;

use crate::pair::game::{Live, N, St, Tables};
use crate::pair::record;
use crate::pair::stats::{self, Estimate};

const ACTIVE: usize = core::mem::offset_of!(SeatHeader, active);

/// Mistake and game-length counters for one seat (or summed across a block).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeatCounts {
    /// Non-stalled games counted.
    pub games: u64,
    /// Games that ended at the decision cap (`End::Capped`).
    pub capped: u64,
    /// Table rounds summed across those games.
    pub rounds: u64,
    /// Completed own turns counted.
    pub own_turns: u64,
    /// Own turns ended holding a castable creature in hand.
    pub held_creature: u64,
    /// Own turns ended with unspent mana and a castable spell in hand.
    pub unspent_mana: u64,
    /// Own turns ended with a playable land in hand and a land drop unused.
    pub missed_land: u64,
    /// Own turns where attackers could have dealt lethal damage to an opponent
    /// with no untapped creature, and no declared attack was lethal.
    pub lethal_missed: u64,
    /// Own turns where nobody attacked although an opponent with no untapped
    /// creature could have been.
    pub open_attack: u64,
    /// Declarations where this seat took no block with an untapped creature
    /// able to, facing an unblocked attacker total at least its life.
    pub missed_block: u64,
}

impl SeatCounts {
    /// Adds `other`'s counts into `self`.
    pub fn add(&mut self, other: &SeatCounts) {
        self.games += other.games;
        self.capped += other.capped;
        self.rounds += other.rounds;
        self.own_turns += other.own_turns;
        self.held_creature += other.held_creature;
        self.unspent_mana += other.unspent_mana;
        self.missed_land += other.missed_land;
        self.lethal_missed += other.lethal_missed;
        self.open_attack += other.open_attack;
        self.missed_block += other.missed_block;
    }
}

#[derive(Clone, Copy, Debug)]
struct HandSpell {
    slot: u16,
    mv: u8,
    creature: bool,
}

#[derive(Default)]
struct TurnState {
    active: usize,
    turn_no: u32,
    main_lands: Vec<u16>,
    main_spells: Vec<HandSpell>,
    main_sources: u64,
    main_pool: u64,
    last_sources: u64,
    last_hand: Vec<u16>,
    /// The first attack list of the turn: `(attacker, seat attacked)`.
    atk_opts: Vec<(u16, u8)>,
    atk_seen: bool,
    atk_done: bool,
    /// Defenders whose declaration is lethal and open, and defenders seen.
    blk_pending: u8,
    blk_seen: u8,
}

/// Per-game tracker over decisions and store transitions.
#[derive(Default)]
pub struct Tracker {
    /// Accumulated counts per seat.
    pub counts: [SeatCounts; N],
    turn: Option<TurnState>,
}

impl Tracker {
    /// A fresh tracker before the game's first decision.
    pub fn new() -> Tracker {
        Tracker::default()
    }

    /// Observes a posed decision `dec` and its legal `codes` before `apply`.
    pub fn observe(
        &mut self,
        g: &St,
        prog: &dyn Program,
        facts: &CardFacts,
        dec: &Decision,
        codes: &[u32],
    ) {
        let turn_no = g.turn_plan.turn_no;
        if turn_no == 0 {
            return;
        }
        let active = usize::from(g.header.seat_fields[ACTIVE]).min(N - 1);
        self.ensure_turn(turn_no, active);
        let Some(tn) = self.turn.as_mut() else {
            return;
        };
        let step = g.turn_plan.cursor;
        if step != id::CLEANUP {
            snapshot_active(g, prog, facts, tn);
        }
        scan_combat(g, prog, dec, codes, tn, &mut self.counts);
        let own_pri = dec.kind == DecisionKind::Priority && usize::from(dec.answerer) == active;
        if !own_pri || !g.zone_slots(zone::stack(N)).is_empty() {
            return;
        }
        if step == id::MAIN1 || step == id::MAIN2 {
            scan_main(g, prog, codes, tn);
        }
    }

    /// Closes the open turn when `apply` advanced `turn_plan.turn_no`.
    pub fn after(&mut self, g: &St) {
        if self
            .turn
            .as_ref()
            .is_some_and(|tn| g.turn_plan.turn_no != tn.turn_no)
            && let Some(prev) = self.turn.take()
        {
            self.close_turn(prev);
        }
    }

    /// Finalises game-level counters (`games`, `capped`, `rounds`: the most
    /// own turns any seat completed).
    pub fn finish(&mut self, capped: bool) {
        let rounds = self.counts.iter().map(|c| c.own_turns).max().unwrap_or(0);
        for c in &mut self.counts {
            c.games += 1;
            c.capped += u64::from(capped);
            c.rounds += rounds;
        }
    }

    fn ensure_turn(&mut self, turn_no: u32, active: usize) {
        if self.turn.as_ref().is_some_and(|tn| tn.turn_no == turn_no) {
            return;
        }
        if let Some(prev) = self.turn.take() {
            self.close_turn(prev);
        }
        self.turn = Some(TurnState {
            active,
            turn_no,
            ..TurnState::default()
        });
    }

    fn close_turn(&mut self, tn: TurnState) {
        let c = &mut self.counts[tn.active];
        c.own_turns += 1;
        let held = |slot: u16| tn.last_hand.contains(&slot);
        let main_unspent = tn.last_sources >= tn.main_sources;
        let main_ok =
            |sp: &HandSpell| held(sp.slot) && (main_unspent || tn.last_sources >= u64::from(sp.mv));
        let held_creature = tn.main_spells.iter().any(|sp| sp.creature && main_ok(sp));
        let castable = tn.main_spells.iter().any(main_ok);
        let unspent = tn.last_sources > 0 || (tn.main_pool > 0 && main_unspent);
        c.held_creature += u64::from(held_creature);
        c.unspent_mana += u64::from(castable && unspent);
        c.missed_land += u64::from(tn.main_lands.iter().any(|&s| held(s)));
    }
}

fn is_ready_mana_source(sl: &Slot, prog: &dyn Program, facts: &CardFacts) -> bool {
    if sl.status & (status::TAPPED | status::PHASED_OUT) != 0 {
        return false;
    }
    let Some(f) = facts
        .get(sl.card, sl.face)
        .or_else(|| facts.get(sl.card, 0))
    else {
        return false;
    };
    if f.produces == 0 && !f.produces_any {
        return false;
    }
    !(sl.status & status::SICK != 0
        && f.has(kind::CREATURE)
        && prog.face(sl.card, sl.face).keywords & kw::HASTE == 0)
}

fn snapshot_active(g: &St, prog: &dyn Program, facts: &CardFacts, tn: &mut TurnState) {
    let hand_zone = zone::hand(tn.active);
    let bf = zone::battlefield(N);
    tn.last_hand.clear();
    tn.last_sources = 0;
    for (idx, sl) in g.slots.iter().enumerate() {
        if sl.card == 0 {
            continue;
        }
        if sl.zone == hand_zone {
            tn.last_hand.push(idx as u16);
        } else if sl.zone == bf
            && usize::from(sl.controller()) == tn.active
            && is_ready_mana_source(sl, prog, facts)
        {
            tn.last_sources += 1;
        }
    }
}

fn scan_main(g: &St, prog: &dyn Program, codes: &[u32], tn: &mut TurnState) {
    let hand_zone = zone::hand(tn.active);
    tn.main_lands.clear();
    tn.main_spells.clear();
    for &code in codes {
        if let Action::PlayLand { slot, .. } = decode(code)
            && g.slots
                .get(usize::from(slot))
                .is_some_and(|sl| sl.zone == hand_zone)
        {
            tn.main_lands.push(slot);
        }
    }
    for &code in codes {
        let Action::Cast { slot, face, .. } = decode(code) else {
            continue;
        };
        let Some(sl) = g
            .slots
            .get(usize::from(slot))
            .filter(|sl| sl.zone == hand_zone && sl.card != 0)
        else {
            continue;
        };
        let f = prog.face(sl.card, face);
        tn.main_spells.push(HandSpell {
            slot,
            mv: f.mana_value,
            creature: f.types & ty::CREATURE != 0,
        });
    }
    tn.main_sources = tn.last_sources;
    tn.main_pool = (0..mana::CELLS)
        .map(|i| u64::from(mana::count(mana::cell(&g.seats[tn.active].mana_pool, i))))
        .sum();
}

fn base_power(g: &St, prog: &dyn Program, slot: usize) -> i32 {
    let sl = &g.slots[slot];
    i32::from(prog.face(sl.card, sl.face).power).max(0)
}

fn on_field(sl: &Slot, ctl: usize) -> bool {
    sl.card != 0 && sl.zone == zone::battlefield(N) && usize::from(sl.controller()) == ctl
}

fn has_untapped_creature(g: &St, prog: &dyn Program, seat: usize) -> bool {
    g.slots.iter().any(|sl| {
        on_field(sl, seat)
            && sl.status & (status::TAPPED | status::PHASED_OUT) == 0
            && prog.face(sl.card, sl.face).types & ty::CREATURE != 0
    })
}

/// Total base power of `ctl`'s attacking creatures declared at `target`.
fn declared_power(g: &St, prog: &dyn Program, ctl: usize, target: usize) -> i32 {
    (0..g.slots.len())
        .filter(|&i| {
            on_field(&g.slots[i], ctl)
                && g.slots[i].status & status::ATTACKING != 0
                && facts::get(g.facts[i], facts::ATTACKED_SEAT) == target as u64 + 1
        })
        .map(|i| base_power(g, prog, i))
        .sum()
}

/// Combat counters, counted when their combat's declarations are settled.
fn scan_combat(
    g: &St,
    prog: &dyn Program,
    dec: &Decision,
    codes: &[u32],
    tn: &mut TurnState,
    counts: &mut [SeatCounts; N],
) {
    let seat = usize::from(dec.answerer).min(N - 1);
    match dec.kind {
        DecisionKind::DeclareAttackers if seat == tn.active => note_attacks(codes, tn),
        DecisionKind::DeclareBlockers => note_blocks(g, prog, seat, codes, tn),
        _ => settle_combat(g, prog, tn, counts),
    }
}

fn note_attacks(codes: &[u32], tn: &mut TurnState) {
    if std::mem::replace(&mut tn.atk_seen, true) {
        return;
    }
    for &code in codes {
        if let Action::Attack {
            slot,
            target: Ref::Seat(s),
        } = decode(code)
        {
            tn.atk_opts.push((slot, s));
        }
    }
}

fn note_blocks(g: &St, prog: &dyn Program, seat: usize, codes: &[u32], tn: &mut TurnState) {
    let bit = 1u8 << seat;
    if tn.blk_seen & bit != 0 {
        return;
    }
    tn.blk_seen |= bit;
    let can_block = codes
        .iter()
        .any(|&c| matches!(decode(c), Action::Block { .. }));
    let hit = declared_power(g, prog, tn.active, seat);
    let life = g.seats[seat].life;
    if can_block && life > 0 && hit >= life {
        tn.blk_pending |= bit;
    }
}

fn settle_combat(g: &St, prog: &dyn Program, tn: &mut TurnState, counts: &mut [SeatCounts; N]) {
    for (d, c) in counts.iter_mut().enumerate() {
        if tn.blk_pending & (1 << d) != 0 {
            tn.blk_pending &= !(1 << d);
            let blocked = g
                .slots
                .iter()
                .any(|sl| on_field(sl, d) && sl.status & status::BLOCKING != 0);
            c.missed_block += u64::from(!blocked);
        }
    }
    if !tn.atk_seen || std::mem::replace(&mut tn.atk_done, true) {
        return;
    }
    let declared = g
        .slots
        .iter()
        .filter(|sl| on_field(sl, tn.active) && sl.status & status::ATTACKING != 0)
        .count();
    let (mut open, mut lethal_open, mut lethal_made) = (false, false, false);
    for o in (0..N).filter(|&o| o != tn.active) {
        let life = g.seats[o].life;
        lethal_made |= life > 0 && declared_power(g, prog, tn.active, o) >= life;
        if life <= 0 || has_untapped_creature(g, prog, o) {
            continue;
        }
        let avail = option_power(g, prog, tn, o);
        open |= avail.is_some();
        lethal_open |= avail.is_some_and(|p| p >= life);
    }
    let c = &mut counts[tn.active];
    c.open_attack += u64::from(open && declared == 0);
    c.lethal_missed += u64::from(lethal_open && !lethal_made);
}

/// Total base power of the distinct attackers the first attack list offered
/// against `target`, or `None` when it offered none.
fn option_power(g: &St, prog: &dyn Program, tn: &TurnState, target: usize) -> Option<i32> {
    let mut mine: Vec<u16> = tn
        .atk_opts
        .iter()
        .filter(|&&(_, s)| usize::from(s) == target)
        .map(|&(slot, _)| slot)
        .collect();
    mine.sort_unstable();
    mine.dedup();
    (!mine.is_empty()).then(|| {
        mine.iter()
            .map(|&s| base_power(g, prog, usize::from(s)))
            .sum()
    })
}

/// Replays recorded game `g` of run `h` (the caller has verified it with
/// [`record::replay`]) and returns each seat's [`SeatCounts`].
pub fn count(t: &Tables, h: &Header, g: &Game) -> Result<[SeatCounts; N], String> {
    let mut live = Live::begin_rotated(t, g.seed, record::replay_shift(t, h, g))?;
    let mut tr = Tracker::new();
    for &i in &g.choices {
        let codes = live.codes(t);
        tr.observe(&live.g, &t.book, &t.facts, &live.dec, &codes);
        let more = live.apply(t, i)?;
        tr.after(&live.g);
        if !more {
            break;
        }
    }
    if g.end != End::Stalled {
        tr.finish(g.end == End::Capped);
    }
    Ok(tr.counts)
}

/// Per-arm counters grouped by seed block (`arm -> seed -> counts`).
pub type Arms = BTreeMap<String, BTreeMap<u64, SeatCounts>>;

/// Accumulates one non-stalled game's per-seat counts into `arms`.
pub fn record_game(arms: &mut Arms, header: &Header, game: &Game, counts: &[SeatCounts; N]) {
    if game.end == End::Stalled {
        return;
    }
    for (s, c) in counts.iter().enumerate() {
        let idx = (s + N - usize::from(game.rotation) % N) % N;
        arms.entry(header.arms[idx].clone())
            .or_default()
            .entry(game.seed)
            .or_default()
            .add(c);
    }
}

type Metric = (&'static str, fn(&SeatCounts) -> Option<f64>);

fn per(n: u64, d: u64, k: f64) -> Option<f64> {
    (d > 0).then(|| k * n as f64 / d as f64)
}

const METRICS: [Metric; 8] = [
    ("held_creature (/100 turns)", |c| {
        per(c.held_creature, c.own_turns, 100.0)
    }),
    ("unspent_mana (/100 turns)", |c| {
        per(c.unspent_mana, c.own_turns, 100.0)
    }),
    ("missed_land (/100 turns)", |c| {
        per(c.missed_land, c.own_turns, 100.0)
    }),
    ("lethal_missed (/100 turns)", |c| {
        per(c.lethal_missed, c.own_turns, 100.0)
    }),
    ("missed_block (/100 turns)", |c| {
        per(c.missed_block, c.own_turns, 100.0)
    }),
    ("open_attack (/100 turns)", |c| {
        per(c.open_attack, c.own_turns, 100.0)
    }),
    ("rounds_per_game", |c| per(c.rounds, c.games, 1.0)),
    ("capped_share (%)", |c| per(c.capped, c.games, 100.0)),
];

fn cell(e: &Estimate) -> String {
    match (e.mean, e.t_lo, e.t_hi) {
        (None, ..) => "n/a".to_owned(),
        (Some(m), Some(lo), Some(hi)) => format!("{m:.2} [{lo:.2}, {hi:.2}]"),
        (Some(m), ..) => format!("{m:.2} ({})", e.n),
    }
}

/// Renders the per-arm report table with 95% Student's t seed-block intervals.
pub fn table(arms: &Arms) -> String {
    let names: Vec<&String> = arms.keys().collect();
    let mut out = format!(
        "| counter | {} |\n|---|",
        names
            .iter()
            .map(|n| n.as_str())
            .collect::<Vec<_>>()
            .join(" | ")
    );
    out.push_str(&"---|".repeat(names.len()));
    for (name, value) in &METRICS {
        let cells: Vec<String> = names
            .iter()
            .map(|n| {
                let v: Vec<f64> = arms[*n].values().filter_map(value).collect();
                cell(&stats::estimate(&v, 0.0))
            })
            .collect();
        let _ = write!(out, "\n| {} | {} |", name, cells.join(" | "));
    }
    out.push('\n');
    out
}
