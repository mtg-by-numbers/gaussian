//! Canonical deal snapshot, slot-to-ref table, chance counter, and trace
//! writer for `xengine`'s parity adapter (`canon_adapter.rs`); the sync-point
//! projection is [`proj`].

use std::collections::BTreeMap;

use gx_bench::transition::n4::{Dv, St};
use gx_core::control::step::id as stepid;
use gx_oracle::canon::{
    CREATED_BASE, MAX_DECK_CARDS, MAX_SEATS, REF_NONE, ROLLING_INIT, StartGame, StartSeat,
    created_ref, dealt_ref, dealt_seat, options_hash, rolling, step as cstep,
};
use gx_oracle::trace::{
    BotViewRec, CharsBytesRec, CharsRec, DecisionRec, EndRec, ExceptionClass, ExceptionRec,
    OptionsRec, PermChars, PoolRec, ProjectionBytesRec, SyncRec, ViewBytesRec, ZonesRec,
    chars_byte_len, chars_bytes, chars_hash, is_digest_line,
};
use gx_state::event::emit::commander as cmdr;
use gx_state::event::{EmitStore, Purpose, SourceFlag};
use gx_state::rng::{ChanceError, ChanceSource, Rng, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, status};

use crate::canon_created::Made;

/// A copy of the store, `derived` and `Scratch`, on the heap.
///
/// Each buffer is copied by a function of its own, so a debug build keeps one buffer-sized
/// temporary on the stack at a time and none in the caller's frame: copying the three as one
/// tuple put about 1.2 MB in the caller's frame and overflowed a 2 MiB test thread.
pub struct Saved {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

#[inline(never)]
fn boxed<T: Copy>(t: &T) -> Box<T> {
    Box::new(*t)
}

#[inline(never)]
fn put_back<T: Copy>(to: &mut T, from: &T) {
    *to = *from;
}

impl Saved {
    pub fn take(g: &St, d: &Dv, x: &Scratch) -> Self {
        Self {
            g: boxed(g),
            d: boxed(d),
            x: boxed(x),
        }
    }

    pub fn restore(&self, g: &mut St, d: &mut Dv, x: &mut Scratch) {
        put_back(g, &self.g);
        put_back(d, &self.d);
        put_back(x, &self.x);
    }
}

/// Chance source wrapping `Rng` that counts every random draw or shuffle.
#[derive(Clone)]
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
    /// The batch that made the object in each slot, for objects that have no ref yet.
    made: BTreeMap<u16, u16>,
    /// The objects that left before they had a ref (slot, incarnation) and their owners, in the order they were made.
    gone: Vec<((u16, u16), u8)>,
}

/// Puts the objects one event made (the same batch, side by side) together by kind, the kinds in
/// the order it first made them; everything else keeps its place. The tokens of one event enter
/// at the same time, and only their timestamps have an order, which neither engine asks for (CR
/// 613.7m), so the contract names one.
fn group_kinds<T: Copy>(
    objs: &mut [T],
    batch: impl Fn(&T) -> Option<u16>,
    kind: impl Fn(&T) -> u32,
) {
    let mut at = 0;
    while at < objs.len() {
        let b = batch(&objs[at]);
        let run = objs[at..].iter().take_while(|o| batch(o) == b).count();
        if b.is_some() {
            let of = &mut objs[at..at + run];
            let mut first: Vec<u32> = Vec::new();
            for o in of.iter() {
                if !first.contains(&kind(o)) {
                    first.push(kind(o));
                }
            }
            of.sort_by_key(|o| first.iter().position(|&k| k == kind(o)));
        }
        at += run;
    }
}

/// A triggered or activated ability on the stack (CR 113): a slot with no card
/// that is neither a token (CR 111.1) nor a copy (CR 707.10). Spell copies keep
/// their card and a token or copy of a card keeps its status bit, so both still
/// take a created ref.
fn is_ability_slot(st: u16, card: u16) -> bool {
    card == 0 && st & (status::TOKEN | status::COPY) == 0
}

/// Returns the 0-based position of ability slot `target` counted from the
/// bottom over all live abilities on the stack without a ref (CR 113, 608.2m,
/// #7878). The stack segment is stored top first (`Pos::Top == 0`), so this
/// walks it in reverse. Copies (which have a reference of their own,
/// `status::COPY`, CR 707.10) and ceased abilities of departed players
/// (CR 800.4a) are skipped so they do not shift `x`.
pub fn stack_ability_pos(g: &mut St, target: u16) -> Option<u16> {
    let r = EmitStore::regions(g);
    let left = zone::left_seats(&r.header.seat_fields);
    let mut pos = 0usize;
    for &sl in zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
        .iter()
        .rev()
    {
        let Some(s) = r.slots.get(usize::from(sl)) else {
            continue;
        };
        if zone::ceased(s, r.n, left) || !is_ability_slot(s.status, s.card) {
            continue;
        }
        if sl == target {
            return u16::try_from(pos).ok();
        }
        pos += 1;
    }
    None
}

impl RefTable {
    pub fn new(n_slots: usize) -> Self {
        Self {
            dealt: vec![REF_NONE; n_slots],
            created: BTreeMap::new(),
            next_created: 0,
            made: BTreeMap::new(),
            gone: Vec::new(),
        }
    }

    /// Notes the objects an answer made: the batch of each, and those that have left already.
    pub fn note_made(&mut self, made: impl Iterator<Item = Made>) {
        for m in made {
            self.made.insert(m.slot, m.batch);
            if let Some(incarnation) = m.gone() {
                self.gone.push(((m.slot, incarnation), m.owner));
            }
        }
    }

    /// Gives a ref to each of `named` that left before it had one (a token that died before any
    /// decision, CR 111.7), in the order they were made. One that no decision names gets none: the
    /// other engine never sees it.
    pub fn name_gone(&mut self, g: &mut St, named: &[ObjRef]) {
        self.sync_created(g);
        for &(key, owner) in &self.gone {
            if named.iter().any(|o| (o.slot, o.incarnation) == key)
                && !self.created.contains_key(&key)
                && self.next_created < (REF_NONE - CREATED_BASE)
            {
                self.created
                    .insert(key, (created_ref(self.next_created), owner));
                self.next_created += 1;
            }
        }
    }

    /// Scans live non-dealt objects on battlefield and stack and assigns
    /// `0x4000 + n` in ascending `(timestamp, slot)` creation order, the objects one event made
    /// together by kind ([`group_kinds`]).
    pub fn sync_created(&mut self, g: &mut St) {
        let r = EmitStore::regions(g);
        let mut fresh: Vec<(u32, u16, u16, u8, u32)> = Vec::new();
        for z in [zone::battlefield(r.n), zone::stack(r.n)] {
            for &slot in zone::segment(r.order, r.zones, r.index, z) {
                let Some(sl) = r.slots.get(usize::from(slot)) else {
                    continue;
                };
                if is_ability_slot(sl.status, sl.card)
                    || self.is_dealt_slot(slot, sl.status, sl.card)
                {
                    continue;
                }
                let key = (slot, sl.incarnation);
                if !self.created.contains_key(&key) {
                    let kind = u32::from(sl.card) | u32::from(sl.face) << 16;
                    fresh.push((sl.timestamp, slot, sl.incarnation, sl.owner(), kind));
                }
            }
        }
        fresh.sort_unstable();
        group_kinds(&mut fresh, |o| self.made.get(&o.1).copied(), |o| o.4);
        self.made.clear();
        for (_, slot, inc, owner, _) in fresh {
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
        // An ability on the stack has no ref in the contract (it encodes as
        // REF_NONE) and must not use up a created ref (CR 113, #3720).
        if is_ability_slot(st, card) {
            return None;
        }
        // A command-zone object that is not a dealt commander (a dungeon,
        // an emblem, the monarch marker; CR 114.1, 309.4, 724) takes no
        // created ref: it encodes as REF_NONE and must not shift the later
        // `0x4000 + n` refs.
        {
            let r = EmitStore::regions(g);
            if r.slots[usize::from(slot)].zone == zone::command(r.n) {
                return None;
            }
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

    /// The owner of `obj` when it is an object of the command zone that has no ref: an emblem, whose
    /// owner is the player who got it, or a dungeon (CR 114.1, 114.2, 309.4).
    pub fn owner_of_nameless(&mut self, g: &mut St, obj: ObjRef) -> Option<u8> {
        let r = EmitStore::regions(g);
        let command = zone::command(r.n);
        let slot = resolve(r.slots, obj)?;
        let s = r.slots.get(usize::from(slot))?;
        let owner = (s.zone == command).then(|| s.owner())?;
        self.ref_of(g, slot).is_none().then_some(owner)
    }

    /// The dealt ref of `slot`, whatever is in it now; `None` for a slot no card
    /// was dealt to.
    pub fn dealt_ref(&self, slot: u16) -> Option<u16> {
        let r = self.dealt.get(usize::from(slot)).copied();
        r.filter(|&r| r != REF_NONE)
    }

    /// Gives each of `slots`, a shuffled library, the ref beside it (a followed
    /// partner's names; `canon_chance`'s rule). `false`, and nothing changed,
    /// unless `refs` are the refs those slots carry, in any order. The place of
    /// a token has [`REF_NONE`] (CR 111.7): the shuffle moves it like any other.
    pub fn relabel(&mut self, slots: &[u16], refs: &[u16]) -> bool {
        let held = |t: &Self, s: u16| t.dealt.get(usize::from(s)).copied();
        let mut old: Vec<Option<u16>> = slots.iter().map(|&s| held(self, s)).collect();
        let mut new: Vec<Option<u16>> = refs.iter().map(|&r| Some(r)).collect();
        old.sort_unstable();
        new.sort_unstable();
        if old != new {
            return false;
        }
        for (&s, &r) in slots.iter().zip(refs) {
            self.dealt[usize::from(s)] = r;
        }
        true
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
            if is_ability_slot(sl.status, sl.card) {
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

#[path = "canon_state_proj.rs"]
mod proj;
pub use proj::ProjBuffers;

/// Trace record sink and rolling digest accumulator for one canonical game.
pub struct TraceOut {
    pub game_idx: u32,
    pub rolling: u64,
    pub record_trace: bool,
    pub verbose: bool,
    /// `XENGINE_TRACE_CHARS=1`: a `C` record (and an `F` one when verbose)
    /// follows each `S` (`gx_oracle::trace` `chars`). Off by default, so a
    /// trace stays byte-identical.
    pub chars: bool,
    pub trace: String,
    line: String,
    pbuf: Vec<u8>,
    /// Random rows seen after the deal (the engine's log; `canon_chance.rs`).
    pub chance: crate::canon_chance::ChanceLog,
}

impl TraceOut {
    pub fn new(game_idx: u32, record_trace: bool, verbose: bool) -> Self {
        Self {
            game_idx,
            rolling: ROLLING_INIT,
            record_trace,
            verbose: record_trace && verbose,
            chars: record_trace
                && std::env::var_os("XENGINE_TRACE_CHARS").is_some_and(|v| v == "1"),
            // A recorded trace is output that grows with the game; one block up
            // front keeps a short window from allocating mid-game.
            trace: if record_trace {
                String::with_capacity(16 << 10)
            } else {
                String::new()
            },
            line: String::with_capacity(256),
            pbuf: Vec::with_capacity(512),
            chance: crate::canon_chance::ChanceLog::pooled(),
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
        // A permanent a leaver controls but does not own at game over is
        // written as the store holds it: a game-over projection's object
        // lists are not compared (gx-oracle `canon`, "Projection"; parity.py
        // `GAME_OVER_ZONES`), so it excludes no game.
        self.emit_sync_hash(k, hash);
        if self.chars {
            self.emit_chars(k, &pb.bf_chars);
        }
        hash
    }

    /// Emits the `Y` record of one sync point: `pools` is the seats' pool
    /// fields joined by tabs. Verbose side data, never in the rolling digest.
    pub fn pools(&mut self, k: u32, pools: &str) {
        self.line.clear();
        let rec = PoolRec {
            game: self.game_idx,
            k,
            pools,
        };
        let _ = rec.write(&mut self.line);
        self.emit_line();
    }

    /// Emits the `L` record of one sync point: `zones` is the seats' `hand;library`
    /// fields joined by tabs. Verbose side data, never in the rolling digest.
    pub fn zones(&mut self, k: u32, zones: &str) {
        self.line.clear();
        let rec = ZonesRec {
            game: self.game_idx,
            k,
            zones,
        };
        let _ = rec.write(&mut self.line);
        self.emit_line();
    }

    /// Emits the `C` record (and, verbose, its `F` bytes) of one sync point:
    /// side data, never in the rolling digest (`is_digest_line`).
    fn emit_chars(&mut self, k: u32, chars: &[PermChars]) {
        self.line.clear();
        let rec = CharsRec {
            game: self.game_idx,
            k,
            chars_hash: chars_hash(chars),
        };
        let _ = rec.write(&mut self.line);
        self.emit_line();
        if self.verbose {
            self.pbuf.resize(chars_byte_len(chars.len()), 0);
            let n = chars_bytes(chars, &mut self.pbuf);
            self.line.clear();
            let _ = CharsBytesRec {
                game: self.game_idx,
                k,
                bytes: &self.pbuf[..n],
            }
            .write(&mut self.line);
            self.emit_line();
        }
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

#[cfg(test)]
#[path = "canon_state_tests.rs"]
mod tests;
