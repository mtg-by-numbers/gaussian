//! Canonical deal snapshot, slot-to-ref table, chance counter, and sync-point
//! projection for `xengine`'s parity adapter (`canon_adapter.rs`).

use std::collections::BTreeMap;

use gx_bench::transition::n4::St;
use gx_core::control::step::id as stepid;
use gx_oracle::canon::{
    BattlefieldEntry, CREATED_BASE, MAX_DECK_CARDS, MAX_DECK_NAME, MAX_SEATS, Projection, REF_NONE,
    SeatProjection, StartGame, StartSeat, created_ref, dealt_ref, fnv1a64, step as cstep,
};
use gx_state::event::emit::commander as cmdr;
use gx_state::event::{EmitStore, Purpose, SourceFlag};
use gx_state::rng::{ChanceError, ChanceSource, Rng, Xoshiro256};
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, status};
use gx_view::sba_cand::counter;

/// Chance source wrapping `Rng` that counts every random draw or shuffle.
pub struct CountingRng {
    inner: Rng,
    pub draws: u64,
}

impl CountingRng {
    pub fn new(seed: u64) -> Self {
        Self {
            inner: Rng::new(Xoshiro256::from_seed(seed)),
            draws: 0,
        }
    }
}

impl ChanceSource for CountingRng {
    const FLAG: SourceFlag = SourceFlag::Rng;

    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        self.draws += 1;
        self.inner.chance(purpose, bound)
    }

    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        self.draws += 1;
        self.inner.shuffle(order)
    }

    fn generator(&mut self) -> Option<&mut Xoshiro256> {
        self.inner.generator()
    }
}

/// Maps store slots to canonical `u16` object refs.
pub struct RefTable {
    dealt: Vec<u16>,
    created: BTreeMap<(u16, u16), u16>,
    next_created: u16,
}

impl RefTable {
    pub fn new(n_slots: usize) -> Self {
        Self {
            dealt: vec![REF_NONE; n_slots],
            created: BTreeMap::new(),
            next_created: 0,
        }
    }

    /// Scans live non-dealt objects on battlefield and stack and assigns
    /// `0x4000 + n` in ascending `(timestamp, slot)` creation order.
    pub fn sync_created(&mut self, g: &mut St) {
        let r = EmitStore::regions(g);
        let mut fresh: Vec<(u32, u16, u16)> = Vec::new();
        for z in [zone::battlefield(r.n), zone::stack(r.n)] {
            for &slot in zone::segment(r.order, r.zones, r.index, z) {
                let Some(sl) = r.slots.get(usize::from(slot)) else {
                    continue;
                };
                if self.is_dealt_slot(slot, sl.status, sl.card) {
                    continue;
                }
                let key = (slot, sl.incarnation);
                if !self.created.contains_key(&key) {
                    fresh.push((sl.timestamp, slot, sl.incarnation));
                }
            }
        }
        fresh.sort_unstable();
        for (_, slot, inc) in fresh {
            let key = (slot, inc);
            if !self.created.contains_key(&key) && self.next_created < (REF_NONE - CREATED_BASE) {
                self.created.insert(key, created_ref(self.next_created));
                self.next_created += 1;
            }
        }
    }

    fn is_dealt_slot(&self, slot: u16, st: u16, card: u16) -> bool {
        self.dealt
            .get(usize::from(slot))
            .is_some_and(|&r| r != REF_NONE)
            && (st & (status::TOKEN | status::COPY) == 0)
            && card != 0
    }

    pub fn ref_of(&mut self, g: &mut St, slot: u16) -> Option<u16> {
        let (st, card, inc) = {
            let r = EmitStore::regions(g);
            let sl = r.slots.get(usize::from(slot))?;
            (sl.status, sl.card, sl.incarnation)
        };
        if self.is_dealt_slot(slot, st, card) {
            return Some(self.dealt[usize::from(slot)]);
        }
        let key = (slot, inc);
        if let Some(&r) = self.created.get(&key) {
            return Some(r);
        }
        self.sync_created(g);
        if let Some(&r) = self.created.get(&key) {
            return Some(r);
        }
        if self.next_created >= (REF_NONE - CREATED_BASE) {
            return None;
        }
        let r = created_ref(self.next_created);
        self.next_created += 1;
        self.created.insert(key, r);
        Some(r)
    }

    pub fn ref_of_objref(&mut self, g: &mut St, obj: ObjRef) -> Option<u16> {
        if obj == ObjRef::NONE {
            return None;
        }
        if let Some(slot) = resolve(EmitStore::regions(g).slots, obj) {
            return self.ref_of(g, slot);
        }
        if let Some(&r) = self.created.get(&(obj.slot, obj.incarnation)) {
            return Some(r);
        }
        self.dealt
            .get(usize::from(obj.slot))
            .copied()
            .filter(|&r| r != REF_NONE)
    }
}

/// Maps `gx_core::control::step::id` to `gx_oracle::canon::step`.
pub const fn canon_step(cursor: u8) -> u8 {
    match cursor {
        stepid::UNTAP => cstep::UNTAP,
        stepid::UPKEEP => cstep::UPKEEP,
        stepid::DRAW => cstep::DRAW,
        stepid::MAIN1 => cstep::PRECOMBAT_MAIN,
        stepid::BEGIN_COMBAT => cstep::BEGIN_COMBAT,
        stepid::ATTACKERS => cstep::DECLARE_ATTACKERS,
        stepid::BLOCKERS => cstep::DECLARE_BLOCKERS,
        stepid::DAMAGE => cstep::COMBAT_DAMAGE,
        stepid::END_COMBAT => cstep::END_COMBAT,
        stepid::MAIN2 => cstep::POSTCOMBAT_MAIN,
        stepid::END => cstep::END,
        _ => cstep::CLEANUP,
    }
}

/// One seat's expanded deck list (card ids in file order) and file basename.
pub struct SeatDeck<'a> {
    pub file_name: &'a str,
    pub main: &'a [u16],
    pub commanders: &'a [u16],
    pub expanded: &'a [u16],
}

fn fill_seat_start(
    g: &mut St,
    refs: &mut RefTable,
    seat: usize,
    cfg: &SeatDeck<'_>,
) -> Result<StartSeat, String> {
    let r = EmitStore::regions(g);
    let mut ss = StartSeat::empty();
    let nb = cfg.file_name.as_bytes();
    let nlen = nb.len().min(MAX_DECK_NAME);
    ss.deck_buf[..nlen].copy_from_slice(&nb[..nlen]);
    ss.deck_len = nlen as u8;
    let mut used = vec![false; cfg.expanded.len()];
    let mut pos = 0usize;
    let mut push_slot = |slot: u16| -> Result<(), String> {
        let card = r.slots.get(usize::from(slot)).map_or(0, |x| x.card);
        let idx = cfg
            .expanded
            .iter()
            .enumerate()
            .position(|(i, &c)| !used[i] && c == card)
            .ok_or_else(|| format!("seat {seat}: dealt card {card} not found in deck list"))?;
        used[idx] = true;
        if pos >= MAX_DECK_CARDS {
            return Err(format!(
                "seat {seat}: more than {MAX_DECK_CARDS} dealt cards"
            ));
        }
        ss.cards[pos] = idx as u16;
        refs.dealt[usize::from(slot)] = dealt_ref(seat as u8, pos as u8);
        pos += 1;
        Ok(())
    };
    let mut cmd_slots: Vec<(u8, u16)> =
        zone::segment(r.order, r.zones, r.index, zone::command(r.n))
            .iter()
            .copied()
            .filter_map(|slot| {
                let sl = r.slots.get(usize::from(slot))?;
                (sl.owner() == seat as u8 && cmdr::index_of(sl.cmdr).is_some())
                    .then_some((sl.cmdr & 3, slot))
            })
            .collect();
    cmd_slots.sort_unstable();
    for (_, slot) in cmd_slots {
        push_slot(slot)?;
        ss.commanders_len += 1;
    }
    for &slot in zone::segment(r.order, r.zones, r.index, zone::hand(seat)) {
        push_slot(slot)?;
        ss.hand_len += 1;
    }
    for &slot in zone::segment(r.order, r.zones, r.index, zone::library(seat)) {
        push_slot(slot)?;
        ss.library_len += 1;
    }
    Ok(ss)
}

/// Snapshots the opening deal into a `StartGame` and populates `RefTable`.
pub fn snapshot_deal(
    g: &mut St,
    game_idx: u32,
    seed: u64,
    seats_cfg: &[SeatDeck<'_>],
    life: i32,
) -> Result<(StartGame, RefTable), String> {
    let (n_slots, first) = {
        let r = EmitStore::regions(g);
        (r.slots.len(), r.seat_fields[1])
    };
    let mut refs = RefTable::new(n_slots);
    let mut sg = StartGame {
        schema: 1,
        game: game_idx,
        seed,
        first,
        life,
        seat_count: seats_cfg.len() as u8,
        seats: [StartSeat::empty(); MAX_SEATS],
    };
    for (s, cfg) in seats_cfg.iter().enumerate() {
        sg.seats[s] = fill_seat_start(g, &mut refs, s, cfg)?;
    }
    Ok((sg, refs))
}

struct RawSeatProj {
    life: i32,
    lost: u8,
    poison: u8,
    hand_count: u16,
    library_count: u16,
    commander_tax: u8,
    commander_damage: Vec<u16>,
}

struct RawBfEntry {
    slot: u16,
    controller: u8,
    tapped: u8,
    damage: u16,
    plus_one: u16,
    minus_one: u16,
    loyalty: u16,
    attached: ObjRef,
}

struct RawProj {
    turn: u16,
    step: u8,
    active: u8,
    priority: u8,
    seats: Vec<RawSeatProj>,
    gy: Vec<u16>,
    ex: Vec<u16>,
    cm: Vec<u16>,
    bf: Vec<RawBfEntry>,
    st: Vec<u16>,
}

fn read_raw_proj(g: &mut St, n_seats: usize) -> RawProj {
    let r = EmitStore::regions(g);
    let left = r.seat_fields[4];
    let mut seats = Vec::with_capacity(n_seats);
    let mut gy = Vec::new();
    for s in 0..n_seats {
        let seat = &r.seats[s];
        let mut dmg = vec![0u16; n_seats];
        for (q, cell) in dmg.iter_mut().enumerate() {
            let base = s * 2 * r.n + 2 * q;
            let d0 = r.cmd_damage.get(base).copied().unwrap_or(0);
            let d1 = r.cmd_damage.get(base + 1).copied().unwrap_or(0);
            *cell = u16::from(d0) + u16::from(d1);
        }
        seats.push(RawSeatProj {
            life: seat.life,
            lost: u8::from(left & (1 << s) != 0),
            poison: seat.poison.min(u16::from(u8::MAX)) as u8,
            hand_count: zone::segment(r.order, r.zones, r.index, zone::hand(s)).len() as u16,
            library_count: zone::segment(r.order, r.zones, r.index, zone::library(s)).len() as u16,
            commander_tax: cmdr::casts(seat, 0).saturating_add(cmdr::casts(seat, 1)),
            commander_damage: dmg,
        });
        for &slot in zone::segment(r.order, r.zones, r.index, zone::graveyard(s)) {
            if r.slots[usize::from(slot)].status & (status::TOKEN | status::COPY) == 0 {
                gy.push(slot);
            }
        }
    }
    let collect_cards = |z: u8| -> Vec<u16> {
        zone::segment(r.order, r.zones, r.index, z)
            .iter()
            .copied()
            .filter(|&sl| r.slots[usize::from(sl)].status & (status::TOKEN | status::COPY) == 0)
            .collect()
    };
    let ex = collect_cards(zone::exile(r.n));
    let cm = collect_cards(zone::command(r.n));
    let mut bf = Vec::new();
    for &slot in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
        let sl = r.slots[usize::from(slot)];
        bf.push(RawBfEntry {
            slot,
            controller: sl.controller(),
            tapped: u8::from(sl.status & status::TAPPED != 0),
            damage: sl.damage,
            plus_one: counter::counters_in(r.counter_spill, &sl, counter::PLUS_ONE)
                .min(u32::from(u16::MAX)) as u16,
            minus_one: counter::counters_in(r.counter_spill, &sl, counter::MINUS_ONE)
                .min(u32::from(u16::MAX)) as u16,
            loyalty: counter::counters_in(r.counter_spill, &sl, counter::LOYALTY)
                .min(u32::from(u16::MAX)) as u16,
            attached: ObjRef::from_u32(sl.attached),
        });
    }
    let st = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).to_vec();
    RawProj {
        turn: r.turn_plan.turn_no.min(u32::from(u16::MAX)) as u16,
        step: canon_step(r.turn_plan.cursor),
        active: r.seat_fields[2],
        priority: r.seat_fields[3],
        seats,
        gy,
        ex,
        cm,
        bf,
        st,
    }
}

/// Computes the sync-point projection hash, optionally filling `pbuf` with the
/// raw projection bytes when `want_bytes` is true.
pub fn project_hash(
    g: &mut St,
    refs: &mut RefTable,
    n_seats: usize,
    want_bytes: bool,
    pbuf: &mut Vec<u8>,
) -> u64 {
    refs.sync_created(g);
    let raw = read_raw_proj(g, n_seats);
    let map_sorted = |slots: &[u16], g: &mut St, refs: &mut RefTable| -> Vec<u16> {
        let mut v: Vec<u16> = slots.iter().filter_map(|&sl| refs.ref_of(g, sl)).collect();
        v.sort_unstable();
        v
    };
    let graveyard = map_sorted(&raw.gy, g, refs);
    let exile = map_sorted(&raw.ex, g, refs);
    let command = map_sorted(&raw.cm, g, refs);
    let mut battlefield = Vec::with_capacity(raw.bf.len());
    for e in raw.bf {
        let Some(obj_ref) = refs.ref_of(g, e.slot) else {
            continue;
        };
        let attached_to = refs.ref_of_objref(g, e.attached).unwrap_or(REF_NONE);
        battlefield.push(BattlefieldEntry {
            obj_ref,
            controller: e.controller,
            tapped: e.tapped,
            damage: e.damage,
            plus_one: e.plus_one,
            minus_one: e.minus_one,
            loyalty: e.loyalty,
            attached_to,
        });
    }
    battlefield.sort_unstable_by_key(|e| e.obj_ref);
    let stack: Vec<u16> = raw.st.iter().filter_map(|&sl| refs.ref_of(g, sl)).collect();
    let seats: Vec<SeatProjection<'_>> = raw
        .seats
        .iter()
        .map(|s| SeatProjection {
            life: s.life,
            lost: s.lost,
            poison: s.poison,
            hand_count: s.hand_count,
            library_count: s.library_count,
            commander_tax: s.commander_tax,
            commander_damage: &s.commander_damage,
        })
        .collect();
    let proj = Projection {
        turn: raw.turn,
        step: raw.step,
        active: raw.active,
        priority: raw.priority,
        seats: &seats,
        graveyard: &graveyard,
        exile: &exile,
        command: &command,
        battlefield: &battlefield,
        stack: &stack,
    };
    if want_bytes {
        pbuf.resize(proj.byte_len(), 0);
        let n = proj.bytes(pbuf);
        pbuf.truncate(n);
        fnv1a64(pbuf)
    } else {
        proj.hash()
    }
}
