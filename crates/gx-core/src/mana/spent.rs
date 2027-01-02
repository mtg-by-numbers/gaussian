//! `gx-core::mana::spent`: mana spent to cast a spell (CR 601.2h, 207.2c,
//! 105.4, 400.7, 608.2h).
//!
//! Design: [01-store-identity-zones.md](../../../../docs/hld/01-store-identity-zones.md#facts-word)
//! and [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! At `stage::PAY` (`control::cast`), when `Program::has_mana_spent()` is
//! true, [`record`] tallies the spent units from `(cells, take)`, writes
//! `facts::SPENT` (W U B R G bits + adamant bit) via `Designate` and writes
//! non-zero `(W,U)`, `(B,R)`, `(G,C)` and snow counts as object-lifetime
//! `links` marks ([`link::SPENT_WU`], [`link::SPENT_BR`], [`link::SPENT_GC`],
//! [`link::SPENT_SNOW`]). When a permanent spell resolves onto the battlefield
//! (`control::resolve::finish`), [`carry`] stages `LinkSet` rows copying those
//! marks onto the entering permanent; `facts::SPENT` carries automatically
//! through `CARRY_MASK`.
//!
//! What a card asks about where mana came from (`Program::mana_sources`, "mana from a Treasure") is answered as
//! the mana is made ([`answers`], [`of_source`]) and kept in the unit's class; [`record`] counts the units of
//! each question in [`link::MANA_FROM`] rows, which go with the others.
//!
//! Cost: one `Program::has_mana_spent()` test per spell cast (and none in
//! `carry`) when no card in the program reads mana spent.

use gx_prog::filter::mana_spent as q;
use gx_prog::mana_rider::{self as table, SOURCES};
use gx_state::event::emit::LINK_BY_VALUE;
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::facts::{self, id};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone;
use gx_view::derive::{Buffer, Program};

use crate::control::{Ctx, GameStore, StepError};
use crate::mana::typed;
use crate::marks::{link, used_rows};

/// Records mana spent on spell `o` from `cells`/`take` at `stage::PAY`
/// (CR 601.2h, 207.2c). Caller gates on `prog.has_mana_spent()`.
#[cold]
#[inline(never)]
pub(crate) fn record<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    cells: &[u32; mana::CELLS],
    take: &[u16; mana::CELLS],
) -> Result<(), StepError> {
    let mut counts = [0u16; mana::TYPES];
    let mut snow = 0u16;
    for (&c, &n) in cells.iter().zip(take) {
        if n == 0 {
            continue;
        }
        let key = mana::key_of(c);
        let ty = usize::from(mana::ty(key));
        if let Some(slot) = counts.get_mut(ty) {
            *slot = slot.saturating_add(n);
        }
        if mana::attr(key) & mana::SNOW != 0 {
            snow = snow.saturating_add(n);
        }
    }
    if counts.iter().all(|&n| n == 0) {
        return Ok(());
    }
    let mut mask = 0u32;
    let mut adamant = false;
    for (i, &n) in counts.iter().take(5).enumerate() {
        if n > 0 {
            mask |= 1u32 << i;
        }
        if n >= 3 {
            adamant = true;
        }
    }
    if adamant {
        mask |= 1u32 << 5;
    }
    let b = cx.batch()?;
    let obj = o.to_u32();
    if mask != 0 {
        let ev = Event::new(K::Designate, b)
            .with_a(obj)
            .with_seat(gx_state::event::SEAT_NONE)
            .with_c(u32::from(id::SPENT) | (mask << 8));
        cx.emit_with(&ev, &[])?;
    }
    let pairs = [
        (link::SPENT_WU, pack_pair(counts[0], counts[1])),
        (link::SPENT_BR, pack_pair(counts[2], counts[3])),
        (link::SPENT_GC, pack_pair(counts[4], counts[5])),
        (link::SPENT_SNOW, snow),
    ];
    for (lid, val) in pairs {
        if val != 0 {
            let ev = Event::new(K::LinkSet, b)
                .with_a(obj)
                .with_b(u32::from(lid) | (u32::from(val) << 16));
            cx.emit_with(&ev, &[])?;
        }
    }
    record_from(cx, obj, cells, take)
}

/// The questions of `Program::mana_sources` that object `e` passes, bit `k` for question `k`: what its mana
/// ability says of the mana it makes (CR 106.3).
pub(crate) fn answers(prog: &dyn Program, e: &ChEntry) -> u8 {
    // Engine point (CR 106.3): wrong, mana comes from every kind of source.
    if gx_state::mutant::on("mana-source-not-asked") {
        return u8::MAX >> 8usize.saturating_sub(prog.mana_sources().len());
    }
    let bits = prog.mana_sources().iter().take(SOURCES).enumerate();
    bits.fold(0, |m, (k, f)| {
        let c = gx_view::chars::candidate(prog, e, 0, f, None);
        m | u8::from(gx_prog::filter::test(f, &c, &Default::default())) << k
    })
}

/// [`answers`] of the permanent in `slot`, as `d`'s `chars` view has it; 0 in a program that asks nothing.
pub(crate) fn answers_of<D: Buffer + ?Sized>(prog: &dyn Program, d: &D, slot: u16) -> u8 {
    if prog.mana_sources().is_empty() {
        return 0;
    }
    gx_view::chars::get(&d.view(), usize::from(slot)).map_or(0, |e| answers(prog, &e))
}

/// Mana word `w` whose source gave `from` ([`answers`]): of the class that is its own but for that
/// (`gx_prog::mana_rider::marked`, the one place that decides it; [`typed::with_source`] for mana of the creature
/// type its source chose). `None` when the program has no such class.
pub(crate) fn of_source(prog: &dyn Program, w: u32, from: u8) -> Option<u32> {
    let key = mana::key_of(w);
    if from == 0 {
        return Some(w);
    }
    if mana::of_type(mana::attr(key)) {
        // Engine point (CR 106.3): wrong, mana of a chosen type says nothing of its source.
        if gx_state::mutant::on("typed-mana-of-no-source") {
            return Some(w);
        }
        return typed::with_source(w, from, prog.typed_mana_asks());
    }
    let class = mana::class(key);
    // Engine point (CR 106.3, 106.6): wrong, mana with a restriction says nothing of its source.
    if class != 0 && gx_state::mutant::on("restricted-mana-of-no-source") {
        return Some(w);
    }
    let class = table::marked(prog.mana_riders(), prog.mana_only(), class, from)?;
    Some(w & !0xFF | u32::from(class))
}

/// The questions that the source of a unit of `key` passed (CR 106.3).
fn source(prog: &dyn Program, key: u16) -> u8 {
    if mana::of_type(mana::attr(key)) {
        return typed::source(key, prog.typed_mana_asks());
    }
    table::from_of(prog.mana_riders(), prog.mana_only(), mana::class(key))
}

/// The value of the [`link::PRODUCED`] row that says a permanent's mana of question `k` is in the pool of `seat`.
fn produced(k: u8, seat: u8) -> u16 {
    (u16::from(k) << 4) | ((u16::from(seat) & 7) + 1)
}

/// What the mana of question `k` that the permanent `src` makes for `seat` changes in the links
/// ([`link::PRODUCED`]): the rows that say so of another, freed, and the one that says it of `src`. `None`
/// when `src` is said already, `Err` when the pool holds such mana of another: which of the two a unit is from is not
/// kept, a capacity stall.
pub(crate) fn produce<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (src, seat, k): (u32, u8, u8),
) -> Result<Option<(Event, impl Iterator<Item = Event>)>, ()> {
    let cells = crate::mana::pool(g, seat);
    let r = g.regions();
    let value = produced(k, seat);
    let row =
        |i: &usize| (r.links.get(*i)).filter(|x| x.link == link::PRODUCED && x.value == value);
    let mut mine = false;
    let mut free = [None; SOURCES];
    for i in used_rows(r.links_free, r.links.len()) {
        match row(&i) {
            Some(x) if x.owner == src => mine = true,
            Some(_) => *(free.iter_mut().find(|f| f.is_none()).ok_or(())?) = Some(i),
            None => {}
        }
    }
    if mine {
        return Ok(None);
    }
    let of = |c: &u32| source(prog, mana::key_of(*c));
    if cells
        .iter()
        .any(|c| mana::count(*c) != 0 && of(c) >> k & 1 != 0)
    {
        return Err(());
    }
    let set = Event::new(K::LinkSet, 0)
        .with_a(src)
        .with_b(u32::from(link::PRODUCED) | u32::from(value) << 16)
        .with_cause(LINK_BY_VALUE);
    let clear = free.into_iter().flatten();
    Ok(Some((
        set,
        clear.map(|i| Event::new(K::LinkClear, 0).with_c(i as u32)),
    )))
}

/// Whether the permanent `src` is the one whose mana of the question with query code `arg` its controller has or
/// has just spent (CR 106.3; [`link::PRODUCED`]).
pub(crate) fn produced_by<G: EmitStore + ?Sized>(g: &mut G, src: u32, arg: u8) -> bool {
    let r = g.regions();
    let slot = gx_state::store::resolve(r.slots, ObjRef::from_u32(src));
    let Some(s) = slot.and_then(|i| r.slots.get(usize::from(i))) else {
        return false;
    };
    let value = produced(arg.wrapping_sub(q::FROM), s.controller());
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .any(|x| x.owner == src && x.link == link::PRODUCED && x.value == value)
}

/// What a mana ability of the permanent in `slot` adds, mana words and `n` units of a key, with what the program's
/// cards ask of its source ([`of_source`]): a packed step makes the mana that the ability does. `None` as there.
pub(crate) fn of_added<D: Buffer + ?Sized>(
    prog: &dyn Program,
    d: &D,
    slot: u16,
    (mut words, key, n): ([u32; 2], u16, u8),
) -> Option<([u32; 2], u16)> {
    let from = answers_of(prog, d, slot);
    if from == 0 {
        return Some((words, key));
    }
    for w in words.iter_mut().filter(|w| **w != 0) {
        *w = of_source(prog, *w, from)?;
    }
    if n == 0 {
        return Some((words, key));
    }
    Some((words, mana::key_of(of_source(prog, key.into(), from)?)))
}

/// Writes [`link::MANA_FROM`] for each question that units of `take` answer.
fn record_from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
    cells: &[u32; mana::CELLS],
    take: &[u16; mana::CELLS],
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if prog.mana_sources().is_empty() {
        return Ok(());
    }
    // Engine point (CR 601.2h): wrong, the mana left in the pool counts as spent.
    let left = gx_state::mutant::on("mana-left-counts-as-spent");
    let mut units = [0u16; SOURCES];
    for (&c, &n) in cells.iter().zip(take) {
        let n = if left { mana::count(c) } else { n };
        let from = source(prog, mana::key_of(c));
        for (_, u) in (units.iter_mut().enumerate()).filter(|(k, _)| from >> k & 1 != 0) {
            *u = u.saturating_add(n).min(FROM_UNITS);
        }
    }
    let b = cx.batch()?;
    for (k, &n) in units.iter().enumerate().filter(|(_, n)| **n != 0) {
        let value = (k as u32) << 13 | u32::from(n);
        let ev = Event::new(K::LinkSet, b)
            .with_a(obj)
            .with_b(u32::from(link::MANA_FROM) | value << 16)
            .with_cause(LINK_BY_VALUE);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

/// The units a [`link::MANA_FROM`] row can hold (the low 13 bits).
const FROM_UNITS: u16 = 0x1FFF;

#[inline]
fn pack_pair(lo: u16, hi: u16) -> u16 {
    lo.min(255) | (hi.min(255) << 8)
}

/// Whether `ev` is a [`carry`] row: a `LinkSet` of a `SPENT_*` mark on the
/// permanent a move of its batch makes, an object that does not exist until
/// the move folds (CR 400.7).
pub(crate) fn is_carry(ev: &Event) -> bool {
    ev.event_kind() == Some(K::LinkSet) && is_mark(ev.b as u16)
}

/// Whether link id `id` is one of the marks [`record`] writes.
pub(crate) const fn is_mark(id: u16) -> bool {
    matches!(id, link::SPENT_WU..=link::SPENT_SNOW | link::MANA_FROM)
}

/// The `LinkSet` cause of a mark: [`link::MANA_FROM`] has a row for each value.
const fn cause_of(id: u16) -> u8 {
    if id == link::MANA_FROM {
        LINK_BY_VALUE
    } else {
        0
    }
}

/// Stages `LinkSet` rows carrying any `SPENT_*` marks from resolving spell `o`
/// onto the permanent it becomes on the battlefield (CR 400.7, 601.2h).
/// Caller gates on `prog.has_mana_spent()`.
#[cold]
#[inline(never)]
pub(crate) fn carry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    dest: u8,
    staged: &mut usize,
) -> Result<(), StepError> {
    if dest != zone::battlefield(cx.layout_seats()) {
        return Ok(());
    }
    let mut rows = [(0u16, 0u16); 4 + SOURCES];
    let mut n = 0usize;
    {
        let r = cx.g.regions();
        if crate::control::step::none_used(r.links_free, r.links.len()) {
            return Ok(());
        }
        let obj = o.to_u32();
        for i in used_rows(r.links_free, r.links.len()) {
            let Some(rec) = r.links.get(i) else {
                continue;
            };
            if rec.owner == obj
                && is_mark(rec.link)
                && let Some(dst) = rows.get_mut(n)
            {
                *dst = (rec.link, rec.value);
                n += 1;
            }
        }
    }
    if n == 0 {
        return Ok(());
    }
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    }
    .to_u32();
    for &(lid, val) in rows.iter().take(n) {
        let ev = Event::new(K::LinkSet, 0)
            .with_a(me)
            .with_b(u32::from(lid) | (u32::from(val) << 16))
            .with_cause(cause_of(lid));
        crate::control::step::stage(cx, *staged, ev)?;
        *staged += 1;
    }
    Ok(())
}

/// Reads mana spent on object `obj` for query code `arg` (`gx_prog::filter::mana_spent`;
/// CR 601.2h, 207.2c, 105.4, 608.2h). Returns 0 for an object with no spend
/// record (e.g. a copy, a token, or a spell cast without paying mana).
pub(crate) fn read<G: EmitStore + ?Sized>(g: &mut G, group: Option<u16>, obj: u32, arg: u8) -> u32 {
    if obj == 0 || gx_state::mutant::on("mana-spent-reads-zero") {
        return 0;
    }
    if arg == q::COLOURS {
        let w = crate::facts::of(g, group, obj);
        let spent = facts::get(w, facts::SPENT) as u32;
        return (spent & 0x1F).count_ones();
    }
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    let question = arg.checked_sub(q::FROM).map(u16::from);
    let mut counts = [0u32; mana::TYPES];
    let mut snow = 0u32;
    let mut from = 0u32;
    for i in used_rows(r.links_free, r.links.len()) {
        let Some(rec) = r.links.get(i) else {
            continue;
        };
        if rec.owner != obj {
            continue;
        }
        match rec.link {
            link::SPENT_WU => {
                counts[0] = u32::from(rec.value & 0xFF);
                counts[1] = u32::from(rec.value >> 8);
            }
            link::SPENT_BR => {
                counts[2] = u32::from(rec.value & 0xFF);
                counts[3] = u32::from(rec.value >> 8);
            }
            link::SPENT_GC => {
                counts[4] = u32::from(rec.value & 0xFF);
                counts[5] = u32::from(rec.value >> 8);
            }
            link::SPENT_SNOW => snow = u32::from(rec.value),
            // Engine point (CR 106.3): wrong, what one card asks of the source answers what another asks.
            link::MANA_FROM
                if question == Some(rec.value >> 13)
                    || gx_state::mutant::on("mana-source-marks-shared") =>
            {
                from = u32::from(rec.value & FROM_UNITS);
            }
            _ => {}
        }
    }
    if question.is_some() {
        return from;
    }
    if arg == q::MAX_COLOUR {
        return counts.iter().take(5).copied().max().unwrap_or(0);
    }
    if arg & q::SNOW != 0 {
        return snow;
    }
    let mut sum = 0u32;
    for (i, &c) in counts.iter().enumerate() {
        if (arg >> i) & 1 != 0 {
            sum += c;
        }
    }
    sum
}

/// Spends `take` from the pool `cells` as one batch; nothing, no batch (#486).
pub(crate) fn spend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (cells, take): super::Paid,
) -> Result<super::Paid, StepError> {
    if take.iter().all(|&t| t == 0) {
        return Ok((cells, take));
    }
    let b = cx.batch()?;
    for (c, &t) in cells.iter().zip(&take) {
        let mut t = t;
        while t > 0 {
            let n = t.min(255);
            let ev = Event::new(K::SpendMana, b)
                .with_seat(seat)
                .with_c(mana::word(mana::key_of(*c), n as u8));
            cx.emit_with(&ev, &[])?;
            t -= n;
        }
    }
    Ok((cells, take))
}

/// Engine point `pay-takes-whole-cell` (CR 118.3a): wrong, a payment takes the
/// whole cell it draws from, so the excess is not left in the pool.
#[cold]
pub(crate) fn whole_cells(
    mut take: [u16; mana::CELLS],
    cells: &[u32; mana::CELLS],
) -> [u16; mana::CELLS] {
    if gx_state::mutant::on("pay-takes-whole-cell") {
        for (t, c) in take.iter_mut().zip(cells) {
            if *t > 0 {
                *t = mana::count(*c);
            }
        }
    }
    take
}

/// Engine point `generic-cost-unpaid` (CR 118.3): wrong, the generic part of a
/// cost need not be covered.
#[cold]
pub(crate) fn generic_waived() -> bool {
    gx_state::mutant::on("generic-cost-unpaid")
}

/// Whether mana of type `t` counts toward a generic symbol in the pool check.
/// Engine point (CR 107.4b): wrong, mana of a colour pays no generic symbol.
#[inline(always)]
pub(crate) fn colour_pays_generic(t: usize) -> bool {
    t + 1 == gx_state::event::mana::TYPES || !gx_state::mutant::on("colour-not-generic")
}

/// The units that can pay pip `i` of type count `bt`. Engine point (CR
/// 107.4c): wrong, mana of any type pays `{C}`, the last type.
#[inline(always)]
pub(crate) fn colourless_from_any(i: usize, bt: u32, by_type: &[u32]) -> u32 {
    if i + 1 == by_type.len() && gx_state::mutant::on("colour-pays-colourless") {
        return by_type.iter().sum();
    }
    bt
}
