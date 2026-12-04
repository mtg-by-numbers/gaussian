//! Canonical deal snapshot, slot-to-ref table, chance counter, and sync-point
//! projection for `xengine`'s parity adapter (`canon_adapter.rs`).

use std::collections::BTreeMap;

use gx_bench::transition::n4::St;
use gx_core::control::step::id as stepid;
use gx_oracle::canon::{
    BattlefieldEntry, CREATED_BASE, MAX_DECK_CARDS, MAX_SEATS, Projection, REF_NONE, ROLLING_INIT,
    SeatProjection, StartGame, StartSeat, created_ref, dealt_ref, dealt_seat, fnv1a64,
    options_hash, rolling, step as cstep,
};
use gx_oracle::trace::{
    BotViewRec, DecisionRec, EndRec, ExceptionClass, ExceptionRec, OptionsRec, ProjectionBytesRec,
    SyncRec, ViewBytesRec, is_digest_line,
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

/// Maps store slots to canonical `u16` object refs, and remembers the owner
/// seat of every created ref.
///
/// A created object that leaves the battlefield is gone (CR 704.5d for a token,
/// 400.7 for a copy), and its slot is free or reused, so the live slot no
/// longer answers who owned it; the cached owner does, and a pending trigger
/// whose source has died still names the right seat (canon grain rule 10).
pub struct RefTable {
    dealt: Vec<u16>,
    created: BTreeMap<(u16, u16), (u16, u8)>,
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
        let mut fresh: Vec<(u32, u16, u16, u8)> = Vec::new();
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
                    fresh.push((sl.timestamp, slot, sl.incarnation, sl.owner()));
                }
            }
        }
        fresh.sort_unstable();
        for (_, slot, inc, owner) in fresh {
            let key = (slot, inc);
            if !self.created.contains_key(&key) && self.next_created < (REF_NONE - CREATED_BASE) {
                self.created
                    .insert(key, (created_ref(self.next_created), owner));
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
        let (st, card, inc, owner) = {
            let r = EmitStore::regions(g);
            let sl = r.slots.get(usize::from(slot))?;
            (sl.status, sl.card, sl.incarnation, sl.owner())
        };
        if self.is_dealt_slot(slot, st, card) {
            return Some(self.dealt[usize::from(slot)]);
        }
        let key = (slot, inc);
        if let Some(&(r, _)) = self.created.get(&key) {
            return Some(r);
        }
        self.sync_created(g);
        if let Some(&(r, _)) = self.created.get(&key) {
            return Some(r);
        }
        if self.next_created >= (REF_NONE - CREATED_BASE) {
            return None;
        }
        let r = created_ref(self.next_created);
        self.next_created += 1;
        self.created.insert(key, (r, owner));
        Some(r)
    }

    pub fn ref_of_objref(&mut self, g: &mut St, obj: ObjRef) -> Option<u16> {
        self.ref_and_owner_of_objref(g, obj).map(|(r, _)| r)
    }

    /// The canonical ref of `obj`, with its owner seat when the table knows it:
    /// the live slot's owner for an object still in the game, the owner cached
    /// when the ref was assigned for a created object that has since left, and
    /// the dealt seat (`gx_oracle::canon::dealt_seat`) for a dealt card outside
    /// the battlefield (canon grain rule 10).
    pub fn ref_and_owner_of_objref(
        &mut self,
        g: &mut St,
        obj: ObjRef,
    ) -> Option<(u16, Option<u8>)> {
        if obj == ObjRef::NONE {
            return None;
        }
        if let Some(slot) = resolve(EmitStore::regions(g).slots, obj) {
            let r = self.ref_of(g, slot)?;
            let owner = EmitStore::regions(g)
                .slots
                .get(usize::from(slot))
                .map(|s| s.owner());
            return Some((r, owner));
        }
        if let Some(&(r, owner)) = self.created.get(&(obj.slot, obj.incarnation)) {
            return Some((r, Some(owner)));
        }
        let r = self
            .dealt
            .get(usize::from(obj.slot))
            .copied()
            .filter(|&r| r != REF_NONE)?;
        Some((r, dealt_seat(r)))
    }

    /// The slot that canonical ref `r` names, if any object still carries it.
    /// A follower checks a payment part (`~tap`, `~exile`, `~sac`) by the
    /// object the leader named, so it needs the ref-to-slot direction.
    pub fn slot_of(&mut self, g: &mut St, r: u16) -> Option<u16> {
        let n = EmitStore::regions(g).n;
        for i in 0..n {
            let Some(&sl) = EmitStore::regions(g).slots.get(i) else {
                continue;
            };
            let slot = i as u16;
            if sl.card == 0 && sl.status & status::TOKEN == 0 {
                continue;
            }
            if self.ref_of(g, slot) == Some(r) {
                return Some(slot);
            }
        }
        None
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
    let nb = crate::canon_view::deck_key(cfg.file_name).as_bytes();
    ss.deck_buf[..nb.len()].copy_from_slice(nb);
    ss.deck_len = nb.len() as u8;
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
        (r.slots.len(), r.header.seat_fields[1])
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

#[derive(Clone, Copy)]
struct SeatMeta {
    life: i32,
    lost: u8,
    poison: u8,
    hand_count: u16,
    library_count: u16,
    commander_tax: u8,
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

/// Reusable buffers holding a captured canonical projection and the sorted
/// battlefield slot ids parallel to `battlefield`.
#[derive(Default)]
pub struct ProjBuffers {
    pub turn: u16,
    pub step: u8,
    pub active: u8,
    pub priority: u8,
    seat_meta: Vec<SeatMeta>,
    cmd_dmg: Vec<u16>,
    pub graveyard: Vec<u16>,
    pub exile: Vec<u16>,
    pub command: Vec<u16>,
    pub battlefield: Vec<BattlefieldEntry>,
    pub bf_slots: Vec<u16>,
    pub stack: Vec<u16>,
    gy_slots: Vec<u16>,
    ex_slots: Vec<u16>,
    cm_slots: Vec<u16>,
    raw_bf: Vec<RawBfEntry>,
    bf_pairs: Vec<(BattlefieldEntry, u16)>,
    st_slots: Vec<u16>,
}

impl ProjBuffers {
    /// Captures the store's canonical projection into `self`, optionally
    /// overriding `priority` with the answering seat (as `BotView` requires).
    pub fn capture(
        &mut self,
        g: &mut St,
        refs: &mut RefTable,
        n_seats: usize,
        priority_override: Option<u8>,
    ) {
        refs.sync_created(g);
        self.read_raw(g, n_seats, priority_override);
        self.graveyard.clear();
        for &sl in &self.gy_slots {
            if let Some(r) = refs.ref_of(g, sl) {
                self.graveyard.push(r);
            }
        }
        self.graveyard.sort_unstable();
        self.exile.clear();
        for &sl in &self.ex_slots {
            if let Some(r) = refs.ref_of(g, sl) {
                self.exile.push(r);
            }
        }
        self.exile.sort_unstable();
        self.command.clear();
        for &sl in &self.cm_slots {
            if let Some(r) = refs.ref_of(g, sl) {
                self.command.push(r);
            }
        }
        self.command.sort_unstable();
        self.bf_pairs.clear();
        for i in 0..self.raw_bf.len() {
            let slot = self.raw_bf[i].slot;
            let attached = self.raw_bf[i].attached;
            let Some(obj_ref) = refs.ref_of(g, slot) else {
                continue;
            };
            let attached_to = refs.ref_of_objref(g, attached).unwrap_or(REF_NONE);
            let e = &self.raw_bf[i];
            self.bf_pairs.push((
                BattlefieldEntry {
                    obj_ref,
                    controller: e.controller,
                    tapped: e.tapped,
                    damage: e.damage,
                    plus_one: e.plus_one,
                    minus_one: e.minus_one,
                    loyalty: e.loyalty,
                    attached_to,
                },
                slot,
            ));
        }
        self.bf_pairs.sort_unstable_by_key(|(e, _)| e.obj_ref);
        self.battlefield.clear();
        self.bf_slots.clear();
        for &(entry, slot) in &self.bf_pairs {
            self.battlefield.push(entry);
            self.bf_slots.push(slot);
        }
        self.stack.clear();
        for &sl in &self.st_slots {
            if let Some(r) = refs.ref_of(g, sl) {
                self.stack.push(r);
            }
        }
    }

    fn read_raw(&mut self, g: &mut St, n_seats: usize, priority_override: Option<u8>) {
        let r = EmitStore::regions(g);
        let left = r.header.seat_fields[4];
        self.seat_meta.clear();
        self.cmd_dmg.clear();
        self.gy_slots.clear();
        for s in 0..n_seats {
            let seat = &r.seats[s];
            for q in 0..n_seats {
                let base = s * 2 * r.n + 2 * q;
                let d0 = r.cmd_damage.get(base).copied().unwrap_or(0);
                let d1 = r.cmd_damage.get(base + 1).copied().unwrap_or(0);
                self.cmd_dmg.push(u16::from(d0) + u16::from(d1));
            }
            self.seat_meta.push(SeatMeta {
                life: seat.life,
                lost: u8::from(left & (1 << s) != 0),
                poison: seat.poison.min(u16::from(u8::MAX)) as u8,
                hand_count: zone::segment(r.order, r.zones, r.index, zone::hand(s)).len() as u16,
                library_count: zone::segment(r.order, r.zones, r.index, zone::library(s)).len()
                    as u16,
                commander_tax: cmdr::casts(seat, 0).saturating_add(cmdr::casts(seat, 1)),
            });
            for &slot in zone::segment(r.order, r.zones, r.index, zone::graveyard(s)) {
                if r.slots[usize::from(slot)].status & (status::TOKEN | status::COPY) == 0 {
                    self.gy_slots.push(slot);
                }
            }
        }
        self.ex_slots.clear();
        for &sl in zone::segment(r.order, r.zones, r.index, zone::exile(r.n)) {
            if r.slots[usize::from(sl)].status & (status::TOKEN | status::COPY) == 0 {
                self.ex_slots.push(sl);
            }
        }
        self.cm_slots.clear();
        for &sl in zone::segment(r.order, r.zones, r.index, zone::command(r.n)) {
            if r.slots[usize::from(sl)].status & (status::TOKEN | status::COPY) == 0 {
                self.cm_slots.push(sl);
            }
        }
        self.raw_bf.clear();
        for &slot in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
            let sl = r.slots[usize::from(slot)];
            self.raw_bf.push(RawBfEntry {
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
        self.st_slots.clear();
        self.st_slots
            .extend_from_slice(zone::segment(r.order, r.zones, r.index, zone::stack(r.n)));
        self.turn = r.turn_plan.turn_no.min(u32::from(u16::MAX)) as u16;
        self.step = canon_step(r.turn_plan.cursor);
        self.active = r.header.seat_fields[2];
        self.priority = priority_override.unwrap_or(r.header.seat_fields[3]);
    }

    /// Populates `seats` with `SeatProjection` slices borrowing from `self` and
    /// returns the count written.
    pub fn seat_projs<'a>(&'a self, out: &mut [SeatProjection<'a>; MAX_SEATS]) -> usize {
        let n = self.seat_meta.len().min(MAX_SEATS);
        for (s, dst) in out.iter_mut().enumerate().take(n) {
            let m = self.seat_meta[s];
            let dmg_start = s * n;
            *dst = SeatProjection {
                life: m.life,
                lost: m.lost,
                poison: m.poison,
                hand_count: m.hand_count,
                library_count: m.library_count,
                commander_tax: m.commander_tax,
                commander_damage: &self.cmd_dmg[dmg_start..dmg_start + n],
            };
        }
        n
    }

    /// Builds a [`Projection`] borrowing from `self` and `seats`.
    pub fn as_projection<'a>(&'a self, seats: &'a [SeatProjection<'a>]) -> Projection<'a> {
        Projection {
            turn: self.turn,
            step: self.step,
            active: self.active,
            priority: self.priority,
            seats,
            graveyard: &self.graveyard,
            exile: &self.exile,
            command: &self.command,
            battlefield: &self.battlefield,
            stack: &self.stack,
        }
    }

    /// Sets synthetic seat rows directly (used by unit tests).
    #[cfg(test)]
    pub fn set_seats_for_test(&mut self, seats: &[SeatProjection<'_>]) {
        self.seat_meta.clear();
        self.cmd_dmg.clear();
        for s in seats {
            self.seat_meta.push(SeatMeta {
                life: s.life,
                lost: s.lost,
                poison: s.poison,
                hand_count: s.hand_count,
                library_count: s.library_count,
                commander_tax: s.commander_tax,
            });
            self.cmd_dmg.extend_from_slice(s.commander_damage);
        }
    }
    /// Hashes this captured projection, optionally filling `pbuf` with its raw
    /// bytes when `want_bytes` is true.
    pub fn hash_with(&self, want_bytes: bool, pbuf: &mut Vec<u8>) -> u64 {
        let mut seats = [SeatProjection {
            life: 0,
            lost: 0,
            poison: 0,
            hand_count: 0,
            library_count: 0,
            commander_tax: 0,
            commander_damage: &[],
        }; MAX_SEATS];
        let n = self.seat_projs(&mut seats);
        let proj = self.as_projection(&seats[..n]);
        if want_bytes {
            pbuf.resize(proj.byte_len(), 0);
            let written = proj.bytes(pbuf);
            pbuf.truncate(written);
            fnv1a64(pbuf)
        } else {
            proj.hash()
        }
    }
}

/// Trace record sink and rolling digest accumulator for one canonical game.
pub struct TraceOut {
    pub game_idx: u32,
    pub rolling: u64,
    pub record_trace: bool,
    pub verbose: bool,
    pub trace: String,
    line: String,
    pbuf: Vec<u8>,
}

impl TraceOut {
    pub fn new(game_idx: u32, record_trace: bool, verbose: bool) -> Self {
        Self {
            game_idx,
            rolling: ROLLING_INIT,
            record_trace,
            verbose: record_trace && verbose,
            trace: String::new(),
            line: String::with_capacity(256),
            pbuf: Vec::with_capacity(512),
        }
    }

    fn emit_line(&mut self) {
        if is_digest_line(&self.line) {
            self.rolling = rolling(self.rolling, self.line.as_bytes());
        }
        if self.record_trace {
            self.trace.push_str(&self.line);
            self.trace.push('\n');
        }
    }

    pub fn exception(&mut self, k: u32, class: ExceptionClass, detail: &str) {
        self.line.clear();
        let _ = ExceptionRec {
            game: self.game_idx,
            k,
            class,
            detail,
        }
        .write(&mut self.line);
        self.emit_line();
    }

    fn emit_sync_hash(&mut self, k: u32, hash: u64) {
        self.line.clear();
        let _ = SyncRec {
            game: self.game_idx,
            k,
            projection_hash: hash,
        }
        .write(&mut self.line);
        self.emit_line();
        if self.verbose {
            self.line.clear();
            let _ = ProjectionBytesRec {
                game: self.game_idx,
                k,
                bytes: &self.pbuf,
            }
            .write(&mut self.line);
            self.emit_line();
        }
    }

    pub fn sync_from(&mut self, k: u32, pb: &ProjBuffers) -> u64 {
        let hash = pb.hash_with(self.verbose, &mut self.pbuf);
        self.emit_sync_hash(k, hash);
        hash
    }

    /// Emits one `M` payment record (`--pay-trace`): a formatted line, so the
    /// writer stays in `canon_follow.rs`. Side data: it never enters the
    /// rolling digest.
    pub fn pay_line(&mut self, line: &str) {
        self.line.clear();
        self.line.push_str(line);
        self.emit_line();
    }

    pub fn bot_view(&mut self, k: u32, view_hash: u64, bytes: &[u8]) {
        self.line.clear();
        let _ = BotViewRec {
            game: self.game_idx,
            k,
            view_hash,
        }
        .write(&mut self.line);
        self.emit_line();
        if self.verbose {
            self.line.clear();
            let _ = ViewBytesRec {
                game: self.game_idx,
                k,
                bytes,
            }
            .write(&mut self.line);
            self.emit_line();
        }
    }

    pub fn decision(
        &mut self,
        k: u32,
        seat: u8,
        dec_kind: u8,
        purpose: u64,
        opts: &[u64],
        chosen: u16,
    ) {
        self.line.clear();
        let _ = DecisionRec {
            game: self.game_idx,
            k,
            seat,
            kind: dec_kind,
            purpose,
            n: opts.len() as u16,
            options_hash: options_hash(opts),
            chosen,
            action: opts[usize::from(chosen)],
        }
        .write(&mut self.line);
        self.emit_line();
        if self.verbose {
            self.line.clear();
            let _ = OptionsRec {
                game: self.game_idx,
                k,
                options: opts,
            }
            .write(&mut self.line);
            self.emit_line();
        }
    }

    pub fn end(
        &mut self,
        winner: i8,
        turns: u32,
        canonical_decisions: u32,
        native_decisions: u32,
        elided: u32,
    ) {
        self.line.clear();
        let _ = EndRec {
            game: self.game_idx,
            winner,
            turns,
            canonical_decisions,
            native_decisions,
            elided,
        }
        .write(&mut self.line);
        self.emit_line();
    }
}
