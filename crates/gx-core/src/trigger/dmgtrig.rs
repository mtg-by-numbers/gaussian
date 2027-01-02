//! The subject test of a program trigger row for damage dealt (CR 603.2, 120.1, 510.2).
//!
//! A `DamageDealt` row (03 catalogue: source in `a`, recipient in `b`, amount in `c`,
//! `flags` bit 0 for combat damage) is one occurrence of damage from one source to one
//! recipient, so a batch of combat damage already gives one occurrence per source and
//! recipient (CR 510.2) and a row triggers once for each. [`matches`] tests the row's
//! [`bits`] (`gx-compile::dmgtrig` writes them into the row's `seat` byte): the amount,
//! the combat bit, the recipient's class and, for a player, its relation to the
//! controller; then the row's `this` and `filter` on the source or on the recipient
//! object. An occurrence of 0 damage (prevented, CR 120.8, 603.2g) triggers nothing.
//!
//! A row with [`PER_RECIPIENT`] (`this` byte; damage grouped by recipient) triggers
//! once per recipient of the batch (CR 603.2, 510.2: combat damage is one batch),
//! and a row with [`PER_SOURCE`] (damage grouped by source, CR 603.2c) triggers once
//! per source of the batch: a later matching occurrence in the same group folds its
//! damage into the leader's pending `amount` ([`join`], CR 120.3) instead of pending
//! a second trigger.
//!
//! Cost: none unless an entry is in the damage bucket; then one read of the row, and
//! one `chars` read only for a row with a filter; a grouped row also walks the
//! phase's matches.

use super::group::BATCH_CONT;
use super::{Match, Matches, Seen, slot_of};
use crate::exec::SEAT_LIMIT;
use crate::target::ability_source::only_target;
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{cond, seat, this};
use gx_state::event::emit::act_kind;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source};
use gx_view::trig_index::{filter, flags};

/// The extra bits of a damage row's `seat` byte; `gx_compile::dmgtrig::bits` has the same values.
pub mod bits {
    /// Bits 2 and 3: the recipient class.
    pub const CLASS: u8 = 3 << 2;
    /// The recipient class: a player.
    pub const PLAYER: u8 = 0;
    /// The recipient class: an object.
    pub const OBJECT: u8 = 1 << 2;
    /// Combat damage only (CR 510.2).
    pub const COMBAT: u8 = 1 << 4;
    /// The row's `this` and `filter` test the recipient, not the source.
    pub const ON_RECIPIENT: u8 = 1 << 5;
    /// The source must be the row's own source.
    pub const SRC_SELF: u8 = 1 << 6;
    /// The source must be the object the row's source is attached to now.
    pub const SRC_ATTACHED: u8 = 1 << 7;
    /// Only damage that is not combat damage: both source bits, which no source meets.
    pub const NONCOMBAT: u8 = SRC_SELF | SRC_ATTACHED;
}

/// The row's `this` bit for damage grouped by recipient (`gx_compile::dmgtrig::this_bits`).
pub const PER_RECIPIENT: u8 = this::PER_RECIPIENT;
/// The row's `this` bit for damage grouped by source (`gx_compile::dmgtrig::this_bits`).
pub const PER_SOURCE: u8 = this::PER_SOURCE;

/// If matching row `ev` of entry `e` (index `i`), a damage occurrence,
/// continues a leader of the same entry already in `m` — the same recipient for
/// a [`PER_RECIPIENT`] row, or the same source for a [`PER_SOURCE`] row
/// (CR 603.2, 603.2c, 510.2) — folds `ev`'s damage into that leader's `amount`
/// (CR 120.3, saturating; left alone on an excess-damage row, whose leader
/// already holds the batch's excess) and returns `true`.
#[cold]
#[inline(never)]
pub(super) fn join(
    prog: &dyn Program,
    (e, i): (&TrigEntry, u16),
    rows: &[Event],
    ev: &Event,
    m: &mut Matches,
) -> bool {
    if e.subject_filter & filter::PROGRAM == 0 {
        return false;
    }
    let Some(t) = prog.trigger_by_routine(e.ability & !gx_view::trig_index::ABILITY_RECORD) else {
        return false;
    };
    if t.on != gx_prog::spell::On::Damage {
        return false;
    }
    let by_source = if t.this & PER_SOURCE != 0 {
        true
    } else if t.this & PER_RECIPIENT != 0 {
        false
    } else {
        return false;
    };
    // Every copy of the leader (CR 603.2d) takes the sum.
    let mut found = false;
    let first_only = gx_state::mutant::on("extra-copy-damage-sum-first-only");
    for leader in m.as_mut_slice().iter_mut().filter(|x| {
        x.entry == i
            && x.ctl & BATCH_CONT == 0
            && rows
                .get(usize::from(x.row))
                .is_some_and(|r| if by_source { r.a == ev.a } else { r.b == ev.b })
    }) {
        // Engine point (CR 603.2d): only the first copy of the leader takes the sum.
        if found && first_only {
            continue;
        }
        found = true;
        if t.this & this::EXCESS == 0 {
            let base = if leader.amount != 0 {
                u32::from(leader.amount)
            } else {
                rows.get(usize::from(leader.row)).map_or(0, Event::c)
            };
            leader.amount = u16::try_from(base.saturating_add(ev.c())).unwrap_or(u16::MAX);
        }
    }
    if !found {
        return false;
    }
    true
}

/// CR 603.2, 510.2, 608.2c: a later occurrence of damage that [`join`] folded into its
/// recipient's leader also names its source, as a continuation member of that leader
/// (`group::BATCH_CONT`), when the entry reads its group ([`flags::GROUP`]) and its row
/// is about the source and grouped by recipient: "those creatures" of the batch.
/// A source already a member of the same recipient's group is one member (CR 603.2c);
/// `group::collect_members` checks the group's size. The caller has checked `GROUP`.
#[cold]
#[inline(never)]
pub(super) fn member(
    prog: &dyn Program,
    (e, i): (&TrigEntry, u16),
    (rows, ev): (&[Event], &Event),
    (ri, from, ctl): (u16, u8, u8),
    m: &mut Matches,
) -> Result<(), super::TrigError> {
    let Some(t) = prog.trigger_by_routine(e.ability & !gx_view::trig_index::ABILITY_RECORD) else {
        return Ok(());
    };
    if t.this & PER_RECIPIENT == 0
        || t.seat & bits::ON_RECIPIENT != 0
        // Engine point (CR 603.2, 608.2c): the group holds only its leader.
        || gx_state::mutant::on("damage-members-leader-only")
    {
        return Ok(());
    }
    let mut seen = false;
    for x in m.as_slice() {
        let there = x.entry == i && rows.get(usize::from(x.row)).is_some_and(|r| r.b == ev.b);
        seen |= there && x.subject != 0 && x.subject == ev.a;
    }
    if seen {
        return Ok(());
    }
    m.push(Match {
        entry: i,
        row: ri,
        from,
        ctl: ctl | BATCH_CONT,
        subject: ev.a,
        amount: 0,
    })
}

/// The amount a damage trigger hears for `ev`: `amount`, the carried value.
/// Engine point `damage-trigger-sums-all-sources` (CR 120.9): wrong, it is all
/// the damage the batch deals to the recipient of `ev`, whatever its source.
#[inline(always)]
pub(super) fn all_sources(rows: &[Event], ev: &Event, amount: u16) -> u16 {
    if !gx_state::mutant::on("damage-trigger-sums-all-sources") || ev.kind != K::DamageDealt as u8 {
        return amount;
    }
    let n = rows
        .iter()
        .filter(|r| r.kind == K::DamageDealt as u8 && r.b == ev.b)
        .fold(0u32, |a, r| a.saturating_add(r.c()));
    u16::try_from(n).unwrap_or(u16::MAX)
}

/// The amount of an entry `e` that is about the whole batch of the damage at `at`, not about one
/// occurrence: the excess damage of an excess-damage row ([`this::EXCESS`], CR 120.10), which hears
/// nothing when it is 0, or for a "one or more" row ([`this::BATCH`]) the number of players the
/// damage it hears is dealt to (CR 603.2c). `None` for any other row.
#[cold]
#[inline(never)]
pub(super) fn of_batch<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (e, ctl): (&TrigEntry, u8),
    at: &Seen<'_>,
) -> Option<u16> {
    if e.subject_filter & filter::PROGRAM == 0 {
        return None;
    }
    let row = e.ability & !gx_view::trig_index::ABILITY_RECORD;
    let t = (prog.trigger_by_routine(row)).filter(|t| t.on == gx_prog::spell::On::Damage)?;
    if t.this & this::EXCESS != 0 {
        let n = crate::replace::excess::of_batch(at.rows, at.ri);
        return Some(u16::try_from(n).unwrap_or(u16::MAX));
    }
    if t.this & this::BATCH == 0 {
        return None;
    }
    let mut dealt = 0u32;
    for ri in at.ri..at.rows.len() {
        let Some(ev) = at.rows.get(ri).filter(|r| r.kind == K::DamageDealt as u8) else {
            continue;
        };
        if ev.b < SEAT_LIMIT && matches(g, d, prog, &t, e, &Seen { ev, ri, ..*at }, ctl) {
            dealt |= 1u32 << (ev.b & 31);
        }
    }
    // Engine point (CR 603.2c): every batch is heard as damage to one player.
    let one = gx_state::mutant::on("damage-batch-counts-one-player");
    Some(if one {
        1
    } else {
        dealt.count_ones().max(1) as u16
    })
}

/// The object a damage entry's pending record names for "that creature" (CR 603.2,
/// 120.3): the recipient when its row tests the recipient ([`bits::ON_RECIPIENT`]) and
/// that is an object, else the source `ev.a`. `0` for an entry that reads no group. Only
/// a [`flags::GROUP`] entry pays for the row read, so the common damage row is unchanged.
#[cold]
#[inline(never)]
pub(super) fn subject(prog: &dyn Program, e: &TrigEntry, ev: &Event) -> u32 {
    if e.flags & flags::GROUP == 0 {
        return 0;
    }
    let recipient = prog
        .trigger_by_routine(e.ability & !gx_view::trig_index::ABILITY_RECORD)
        .is_some_and(|t| t.seat & bits::ON_RECIPIENT != 0);
    // Engine point (CR 603.2, 120.3): the group names the other side of the damage.
    let recipient = recipient != gx_state::mutant::on("damage-group-other-side");
    match recipient {
        true if ev.b >= SEAT_LIMIT => ev.b,
        true => 0,
        false => ev.a,
    }
}

/// The object a delayed record that follows one object compares with a damage event
/// (CR 603.7c, 510.2): the source, whose damage "whenever that creature deals combat damage
/// to" waits for, also when the record's row tests the recipient; or what the damage is dealt to, for a record that
/// says so (`link::DEALT_TO`; CR 120.3).
#[cold]
#[inline(never)]
pub(super) fn followed(ev: &Event, dealt_to: bool) -> u32 {
    // Engine point (CR 603.7c): wrong, the trigger follows the other side of the damage.
    let other = gx_state::mutant::on("delayed-damage-follows-the-damaged");
    if dealt_to != other && ev.b >= SEAT_LIMIT {
        return ev.b;
    }
    ev.a
}

/// Notes the toughness of what damage row `ri`, `ev`, of a batch of `len` rows is dealt to, before the batch is
/// written, when the row of entry `e` asks for it ([`vs_toughness`]): counters that the damage is dealt as, or a life
/// total it changes, may change that toughness (CR 120.3, 120.4).
#[cold]
#[inline(never)]
pub(super) fn note_toughness<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    e: &TrigEntry,
    (len, ri, ev): (usize, usize, &Event),
    m: &mut Matches,
) {
    use gx_prog::spell::cond::{ALL_OF, DAMAGE_VS_TOUGHNESS};
    if e.subject_filter & filter::PROGRAM == 0 {
        return;
    }
    let row = e.ability & !gx_view::trig_index::ABILITY_RECORD;
    let asks = match prog.trigger_cond(row).kind {
        ALL_OF => (prog.trigger_cond_members(row).iter()).any(|c| c.kind == DAMAGE_VS_TOUGHNESS),
        k => k == DAMAGE_VS_TOUGHNESS,
    };
    // Engine point (CR 120.4b): wrong, the toughness is read once the damage has done what it does.
    if !asks || gx_state::mutant::on("damaged-toughness-read-after") {
        return;
    }
    if let Some(n) = toughness(g, d, ev.b)
        && let Some(b) = m.before_for(len).get_mut(ri)
    {
        *b = b.with_toughness(n);
    }
}

/// The toughness of object `to` now; `None` for a player or what is gone.
fn toughness<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    to: u32,
) -> Option<i64> {
    let si = (to >= SEAT_LIMIT).then(|| slot_of(g, to)).flatten()?;
    gx_view::chars::get(&d.view(), si).map(|e| i64::from(e.toughness))
}

/// Whether the damage of `at` compares by `c` with the toughness that what it was dealt to had as it was dealt, with
/// no regard to damage marked on it (CR 120.3, 603.2).
#[cold]
#[inline(never)]
pub(super) fn vs_toughness<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d): (&mut G, &D),
    c: &gx_prog::spell::Cond,
    at: &Seen<'_>,
) -> bool {
    if at.ev.event_kind() != Some(K::DamageDealt) {
        return false;
    }
    let had = match at.card {
        0 => toughness(g, d, at.ev.b),
        n => Some(i64::from(n) - 1),
    };
    let dealt = at.ev.c().min(i32::MAX as u32) as i32;
    // Engine point (CR 603.2): wrong, any damage is as much as the toughness.
    gx_state::mutant::on("damage-against-toughness-unread")
        || had.is_some_and(|n| super::cond::compare_counts(dealt, c.cmp, n as i32))
}

/// Whether `ev` says that damage was prevented (CR 615.13).
fn is_prevented(ev: &Event) -> bool {
    ev.kind == K::Act as u8 && ev.cause == act_kind::DAMAGE_PREVENTED
}

/// `DamageDealt` `flags` bit 0: combat damage (CR 510.2).
const COMBAT: u8 = 1;

/// Whether the player `s` that is dealt the damage is one the seat byte `fl` of a row of `source`, controlled by `ctl`, names.
fn damaged<G: EmitStore + ?Sized>(g: &mut G, fl: u8, source: u32, (s, ctl): (u8, u8)) -> bool {
    match fl & 3 {
        seat::YOU => s == ctl,
        seat::OPPONENT => s != ctl,
        seat::ENCHANTED_RECIPIENT => super::host::enchanted(g, source, (s, ctl)),
        _ => true,
    }
}

/// Whether program row `t` of entry `e` matches the damage event at `at`,
/// for a trigger controlled by `ctl`.
pub(super) fn matches<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    t: &gx_prog::spell::Trigger<'_>,
    e: &TrigEntry,
    at: &Seen<'_>,
    ctl: u8,
) -> bool {
    let (ev, fl) = (at.ev, t.seat);
    // CR 120.8, 603.2g: no damage dealt, no occurrence. Engine point
    // `prevented-damage-triggers` (wrong): a prevented, zero-damage row still
    // counts as an occurrence.
    if (ev.c() == 0 && !crate::replace::zero_damage_stays())
        || (fl & bits::COMBAT != 0 && ev.flags() & COMBAT == 0)
    {
        return false;
    }
    let to = ev.b;
    let player = to < SEAT_LIMIT;
    let class = fl & bits::CLASS;
    if player {
        if class == bits::OBJECT || !damaged(g, fl, e.source, (to as u8, ctl)) {
            return false;
        }
    } else if class == bits::PLAYER {
        return false;
    }
    if fl & bits::NONCOMBAT == bits::NONCOMBAT {
        // CR 120.2, 510.2. Engine point: combat damage counts too.
        if ev.flags() & COMBAT != 0 && !gx_state::mutant::on("noncombat-damage-row-hears-combat") {
            return false;
        }
    } else if fl & bits::SRC_SELF != 0 && ev.a != e.source {
        return false;
    } else if fl & bits::SRC_ATTACHED != 0 {
        let host = super::attached_of(g.regions().slots, e.source);
        if host == 0 || ev.a != host {
            return false;
        }
    }
    let obj = if fl & bits::ON_RECIPIENT != 0 {
        if player {
            return false;
        }
        to
    } else {
        ev.a
    };
    let (same, rel) = (obj == e.source, t.this & this::RELATION_MASK);
    if (rel == this::SOURCE && !same) || (rel == this::OTHER && same) {
        return false;
    }
    if t.filter.is_any() {
        return true;
    }
    let v = d.view();
    // CR 113.7a, 608.2h: a source that left its zone is tested by its last known information.
    let si = crate::act::lki::here(g, None, obj);
    let Some(ch) = si.and_then(|si| chars::get(&v, si)).or_else(|| {
        (obj != 0)
            .then(|| crate::act::held_lki(g, None, obj))
            .flatten()
    }) else {
        return false;
    };
    let Some(mut c) = source_candidate(g, prog, (&t.filter, &ch), (&v, si, obj), ctl) else {
        return false;
    };
    // CR 115.9c, 608.2: a spell deals damage as it resolves, and has its targets still.
    c.worn |= super::program::cast_aims(g, (&v, prog), t, (e.source, ctl), si);
    let mut cx = FilterCx {
        controller: ctl,
        source: e.source,
        attached: if t.filter.reads_attached() {
            super::attached_of(g.regions().slots, e.source)
        } else {
            0
        },
        source_card: 0,
        protector: crate::chosen::protector_cx(g, &t.filter, e.source),
        source_name: crate::filter_cx::source_name(g, &v, prog, &t.filter, e.source, 0),
        ..FilterCx::default()
    };
    // CR 607.2: the ability's source's own choice, read only for an atom that
    // asks for it.
    if t.filter.reads_chosen() {
        crate::chosen::fill_cx(g, &mut cx);
        kept_name(g, e, &mut cx);
    }
    super::operand::fill(g, &v, &t.filter, &mut cx);
    pf::test(&t.filter, &c, &cx)
}

/// The name a delayed trigger was made with is the number its record keeps (CR 603.7c, 201.4); its source
/// has chosen none. Engine point: the name is forgotten.
fn kept_name<G: EmitStore + ?Sized>(g: &mut G, e: &TrigEntry, cx: &mut FilterCx) {
    if e.flags & flags::DELAYED != 0
        && let Some(r) = g.regions().delayed.get(usize::from(e.row))
        && r.number != 0
        && !gx_state::mutant::on("delayed-name-forgotten")
    {
        cx.chosen_name = u32::from(r.number);
    }
}

/// Whether the other object of the damage `ev` passes `f` (CR 603.2, 120.3), by the condition's
/// `value`: the source, for a row about the object the damage was dealt to, or that object, for a
/// row about the source, which its only target can be asked to be (CR 115.9c); any other value names none. It is read as the damage is dealt, or as it last
/// existed once it left its zone (CR 113.7a, 608.2h).
#[cold]
#[inline(never)]
pub(super) fn other_ok<G: EmitStore + ?Sized>(
    (g, v, prog): (&mut G, &gx_view::derive::View<'_>, &dyn Program),
    (f, cx): (&pf::Filter, &FilterCx),
    ev: &Event,
    value: i16,
) -> bool {
    if ev.kind != K::DamageDealt as u8 {
        return false;
    }
    // Engine points (CR 603.2): the source is not tested, or the damaged object is; the
    // recipient is not tested.
    let obj = match value {
        cond::PAIR_DAMAGE_SOURCE if gx_state::mutant::on("damage-pair-source-ignored") => {
            return true;
        }
        cond::PAIR_DAMAGE_SOURCE if gx_state::mutant::on("damage-pair-reads-recipient") => ev.b,
        cond::PAIR_DAMAGE_SOURCE => ev.a,
        cond::PAIR_DAMAGE_RECIPIENT if ev.b < SEAT_LIMIT => return false,
        cond::PAIR_DAMAGE_RECIPIENT if gx_state::mutant::on("damage-pair-recipient-ignored") => {
            return true;
        }
        cond::PAIR_DAMAGE_RECIPIENT => ev.b,
        cond::PAIR_DAMAGE_SOLE_TARGET => {
            // Engine point (CR 603.2): wrong, damage to what the spell does not target is heard.
            return ev.b >= SEAT_LIMIT
                && (gx_state::mutant::on("damage-sole-target-ignored")
                    || crate::act::lki::here(g, None, ev.a)
                        .is_some_and(|si| only_target(g, si, ev.b)));
        }
        _ => return false,
    };
    let si = crate::act::lki::here(g, None, obj);
    let Some(ch) = si
        .and_then(|si| chars::get(v, si))
        .or_else(|| crate::act::held_lki(g, None, obj))
    else {
        return false;
    };
    source_candidate(g, prog, (f, &ch), (v, si, obj), cx.controller)
        .is_some_and(|c| pf::test(f, &c, cx))
}

/// Engine points (CR 700.9, 303.4): the source's attachment state is read from
/// every object's attachments, or an Aura of any controller makes it modified.
#[cold]
#[inline(never)]
fn wrong_worn<B: ?Sized>(
    c: &mut pf::Candidate,
    f: &pf::Filter,
    view: (&gx_view::derive::View<'_>, &dyn Program),
    r: gx_state::event::emit::Regions<'_, B>,
    (any_creature, any_aura): (bool, bool),
) {
    if any_creature {
        for x in 0..r.slots.len() {
            let mut other = pf::Candidate::default();
            chars::fill_worn(&mut other, f, view, (r.slots, r.counter_spill), (x, 0));
            c.worn |= other.worn;
        }
    }
    if any_aura && c.worn & pf::atom::worn::ENCHANTED != 0 {
        c.worn |= pf::atom::worn::MODIFIED;
    }
}

/// The candidate for the damage source `obj` (live in slot `si`, or held), with its
/// turn history, counters and attachment state filled for a filter that reads them;
/// `None` when the row cannot be answered.
///
/// CR 506.4, 510.1, 510.2, 704.3: the row is matched as the batch is dealt, before
/// state-based actions, so a live source still has its counters and attachments
/// (CR 122.1, 700.9). A departed source keeps neither (its last-known row holds no
/// attachments yet): a row that asks for them is not answered, never guessed.
fn source_candidate<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (f, ch): (&pf::Filter, &gx_state::store::d06_layers::ChEntry),
    (v, si, obj): (&gx_view::derive::View<'_>, Option<usize>, u32),
    you: u8,
) -> Option<pf::Candidate> {
    // CR 903.3: a departed commander still answers its card's marker.
    let slots = g.regions().slots;
    let slot = si
        .and_then(|si| slots.get(si))
        .or_else(|| crate::act::lki_card_slot(slots, ch, obj));
    let mut c = chars::candidate(prog, ch, obj, f, slot);
    crate::facts::fill_turn_history_obj(&mut c, f, g, None, obj);
    let Some(si) = si else {
        let live = f.reads_targets_of_stack()
            || f.reads_worn()
            || f.reads_host()
            || f.reads_goaded()
            || f.reads_base_size();
        return (!live).then_some(c);
    };
    if f.reads_combat_defender() {
        super::program::fill_defender(g, (v, prog), (&mut c, f), (si, you));
    }
    let r = g.regions();
    let patches = &*r.patches;
    // A wrong read: the source's counters are never counted.
    if !gx_state::mutant::on("damage-source-counters-unread") {
        chars::fill_counters(&mut c, f, r.counter_spill, r.slots.get(si));
    }
    chars::fill_worn(&mut c, f, (v, prog), (r.slots, r.counter_spill), (si, you));
    // CR 208.4b: a base size, of a live source only (`gx-compile` refuses the other rows).
    if f.reads_printed() {
        chars::fill_face(
            &mut c,
            f,
            ((v.chars_spill, patches), prog),
            r.slots.get(si),
            ch,
        );
    }
    let wrong = (
        gx_state::mutant::on("worn-damage-any-creature"),
        gx_state::mutant::on("modified-by-any-aura"),
    );
    if wrong.0 || wrong.1 {
        wrong_worn(&mut c, f, (v, prog), g.regions(), wrong);
    }
    Some(c)
}

/// Whether `ev`, a `LoseLife` row, is the loss damage to its seat caused: a
/// `DamageDealt` row of the batch names the same source and seat (CR 120.3a).
fn damage_loss(rows: &[Event], ev: &Event) -> bool {
    ev.kind == K::LoseLife as u8
        && ev.a != 0
        && rows
            .iter()
            .any(|r| r.kind == K::DamageDealt as u8 && r.a == ev.a && r.b == u32::from(ev.seat()))
}

/// CR 603.2c, 510.2, 120.3a: damage dealt to one player at once is one loss of
/// life, whatever the number of its sources (life gain is per source, CR 119.9).
/// If `rows[ri]`, a damage-caused `LoseLife` row, continues a match of the
/// same ability on a damage-caused loss of the same seat, its life is added to
/// that match's `amount` (saturating) and this returns `true`: the ability
/// triggers once, "that much" the seat's total.
#[cold]
#[inline(never)]
pub(super) fn fold_loss(
    idx: &gx_view::trig_index::TrigIndex<'_>,
    m: &mut Matches,
    rows: &[Event],
    (e, ri): (&TrigEntry, usize),
) -> bool {
    if rows.get(ri).is_some_and(is_prevented) {
        return fold_prevented(idx, m, rows, (e, ri));
    }
    let Some(ev) = rows.get(ri).filter(|ev| damage_loss(rows, ev)) else {
        return false;
    };
    // Engine point (CR 603.2c): each damage source's loss triggers on its own.
    if gx_state::mutant::on("life-loss-triggers-per-source") {
        return false;
    }
    let mut found = false;
    for x in m.as_mut_slice() {
        let Some(first) = rows.get(usize::from(x.row)) else {
            continue;
        };
        if first.seat() != ev.seat()
            || !damage_loss(rows, first)
            || !super::group::same_ability(&idx.entry(usize::from(x.entry)), e)
        {
            continue;
        }
        let base = if x.amount != 0 {
            u32::from(x.amount)
        } else {
            first.b
        };
        x.amount = u16::try_from(base.saturating_add(ev.b)).unwrap_or(u16::MAX);
        found = true;
    }
    found
}

/// CR 615.13: a "damage is prevented" ability triggers once each time one
/// prevention effect is applied to damage events of one batch, whatever the
/// number of its sources. A row of a prevention (`c`) already matched
/// by the same ability adds its amount (`b`) to that match and returns `true`.
#[cold]
#[inline(never)]
fn fold_prevented(
    idx: &gx_view::trig_index::TrigIndex<'_>,
    m: &mut Matches,
    rows: &[Event],
    (e, ri): (&TrigEntry, usize),
) -> bool {
    // Engine point (CR 615.13): each source's damage triggers on its own.
    if gx_state::mutant::on("prevented-triggers-per-source") {
        return false;
    }
    let Some(ev) = rows.get(ri) else { return false };
    let mut found = false;
    for x in m.as_mut_slice() {
        let Some(first) = rows.get(usize::from(x.row)) else {
            continue;
        };
        if !is_prevented(first)
            || first.c() != ev.c()
            || !super::group::same_ability(&idx.entry(usize::from(x.entry)), e)
        {
            continue;
        }
        let base = if x.amount != 0 {
            u32::from(x.amount)
        } else {
            first.b
        };
        x.amount = u16::try_from(base.saturating_add(ev.b)).unwrap_or(u16::MAX);
        found = true;
    }
    found
}
