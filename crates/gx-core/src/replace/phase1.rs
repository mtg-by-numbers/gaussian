//! Phase 1's loop (07 "Flow"): each member replaced to completion, stopping
//! at the first choice.
//!
//! The loop writes no store row (phase 1 writes nothing), so one pull of
//! `repl_index` keeps the index and `chars` current for every row and every
//! rewrite (#379). Only a final `DamageDealt` row's results pull again (a
//! `chars` pull, in `advance`); the index is pulled once more after one, a
//! fresh-mask test when nothing moved.

use super::{
    Chosen, Contest, DECLINE, Phase1, PullCx, Reads, ReplEntry, ReplError, Rows, advance,
    advance_plain, alike, apnap, apply_entry, creation, drawn, each_token, floor, narrow, noted,
    owner_of, probe, protection, result, rider, shield_answer_ok,
};
use crate::act::entering::late::{self, Late};
use crate::act::entering::{changed, chosen};
use crate::act::shuffle::ShuffleSource;
use gx_state::event::emit::patch::patch_from_row;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::ce::part::{Program, copy_val};
use gx_view::derive::{Buffer, Source, View};
use gx_view::repl_index::{self, Bits, ReplIndex, flags};

/// Phase 1 on a batch read back from its frame, from row `cursor` (07 "Flow"): each member replaced to
/// completion; `chosen` is an entry the decider picked for row `cursor`, or
/// [`super::DECLINE`] with an optional entry it declined. A lone candidate
/// applies with no choice only when it is mandatory, and so does the first of
/// several that are one ability over again ([`super::alike`]; 07 "Replace
/// frame step"). The usual batch waits for no choice: it pays one test for the stops of [`phase1_open`].
#[inline(always)]
pub fn phase1<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    cursor: usize,
    chosen: Option<Chosen>,
) -> Result<Phase1, ReplError>
where
    G::Derived: Buffer,
{
    late::older(g, pcx.prog, rows, cursor)?;
    if rows.rows().iter().any(chosen::pending) {
        return phase1_open((g, d, pcx), rows, (cursor, chosen, None));
    }
    phase1_via(g, d, pcx, rows, cursor, chosen, None)
}

/// [`phase1`] of a batch in which a choice is still open: it stops where the early choices of a player come
/// first ([`apnap::early_turn`], CR 101.4).
#[cold]
#[inline(never)]
fn phase1_open<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    from: (usize, Option<Chosen>, Option<&dyn ShuffleSource>),
) -> Result<Phase1, ReplError>
where
    G::Derived: Buffer,
{
    match apnap::early_turn(g, d, pcx, rows)?.and_then(|at| Stop::of(rows, at)) {
        None => phase1_loop::<false, G>((g, d, pcx), rows, from, Stop::NEVER),
        Some(stop) => phase1_to((g, d, pcx), rows, from, stop),
    }
}

/// The bit of a place in the batch that says that the rows of a player begin there and that the question
/// before phase 1 goes on is about any of them; without it, it is about the token that the row creates.
pub(crate) const TURN: usize = 0x8000;

/// The row phase 1 stops at for the early choices of the player whose rows begin there ([`apnap::early_turn`]),
/// named by what it does: the rows before it may become more or fewer.
#[derive(Clone, Copy)]
pub(crate) struct Stop {
    kind: u8,
    a: u32,
}

impl Stop {
    const NEVER: Self = Self { kind: 0, a: 0 };

    /// The stop at row `at`.
    pub(crate) fn of(rows: &Rows<'_>, at: usize) -> Option<Self> {
        let r = rows.rows().get(at)?;
        Some(Self {
            kind: r.kind,
            a: r.a,
        })
    }

    #[inline(always)]
    fn at(self, rows: &Rows<'_>, cursor: usize) -> bool {
        (rows.rows().get(cursor)).is_some_and(|r| r.kind == self.kind && r.a == self.a)
    }

    /// Phase 1 stopped before row `cursor`.
    const fn ask(cursor: usize) -> Phase1 {
        Phase1::Ahead {
            cursor: TURN | cursor,
        }
    }
}

/// Outcome of one shared-index pass over `rows`.
enum Pass {
    Done,
    Choose(Phase1),
    Damage(usize),
    /// The row creates a token: the effects on the creation, then how it enters, come first (CR
    /// 616.1g).
    Creation(usize, Option<Chosen>),
}

/// [`phase1`] with an optional chance source for die rerolls (CR 706.2b), on a batch with no early choice open.
#[inline(always)]
pub fn phase1_via<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    cursor: usize,
    chosen: Option<Chosen>,
    shuf: Option<&dyn ShuffleSource>,
) -> Result<Phase1, ReplError>
where
    G::Derived: Buffer,
{
    phase1_loop::<false, G>((g, d, pcx), rows, (cursor, chosen, shuf), Stop::NEVER)
}

/// [`phase1_via`] that stops at `stop` (CR 101.4).
#[cold]
#[inline(never)]
pub(crate) fn phase1_to<G: EmitStore + Source>(
    parts: (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    from: (usize, Option<Chosen>, Option<&dyn ShuffleSource>),
    stop: Stop,
) -> Result<Phase1, ReplError>
where
    G::Derived: Buffer,
{
    phase1_loop::<true, G>(parts, rows, from, stop)
}

/// The loop of [`phase1_via`], and with `STOPS` that of [`phase1_to`]; without it there is no test for `stop`.
#[inline(always)]
fn phase1_loop<const STOPS: bool, G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    (mut cursor, mut chosen, shuf): (usize, Option<Chosen>, Option<&dyn ShuffleSource>),
    stop: Stop,
) -> Result<Phase1, ReplError>
where
    G::Derived: Buffer,
{
    let mut settled = rows.entered;
    let mut entries = Late::new();
    // Whether the batch may hold damage: the pass meets its row, or did before a question.
    let mut hurt = cursor != 0 || floor::any_loss();
    while cursor < rows.n && rows.result & result::OWN_DEFERRED == 0 {
        // The pull refreshes `chars` first; both are then read shared.
        repl_index::refresh_only(g, d, &pcx.prog, &mut pcx.work)?;
        let dv: &G::Derived = d;
        let ic = (repl_index::read(dv)?, dv.view());
        let from = (cursor, chosen.take(), shuf);
        match phase1_pass::<STOPS, G>(g, pcx, ic, rows, from, (settled, stop))? {
            Pass::Done => break,
            Pass::Choose(choose) => return Ok(choose),
            Pass::Damage(at) => {
                hurt = true;
                cursor = advance(g, d, pcx, rows, at)?;
            }
            Pass::Creation(at, answer) => {
                if answer.is_none() && apnap::waits_for_earlier(g, rows, at) {
                    return Ok(Stop::ask(at));
                }
                (cursor, chosen) = (at, answer);
                if let Some(ask) =
                    creation::settle((g, d, pcx), rows, (at, &mut chosen), shuf, &mut entries)?
                {
                    return Ok(ask);
                }
                settled = creation::made(rows, at);
            }
        }
    }
    // What an object does itself is an option of the order (CR 616.1e): a card's from the start, a
    // token's once its creation is settled.
    if rows.result & result::OWN_DEFERRED != 0 {
        let from = (cursor, chosen, shuf);
        let stop = STOPS.then_some(stop);
        if let Some(c) = phase1_own((g, d, pcx), rows, from, (settled, entries, stop))? {
            return Ok(c);
        }
        hurt = true;
    }
    if hurt {
        floor::settle(g, d, pcx, rows)?;
    }
    if rows.result & result::HAS_PATCH != 0 {
        prune_orphan_patches(rows);
        super::copy_host::first_of_all(rows);
    }
    noted::settled(g, d, pcx, rows)?;
    rows.result &= !result::LATE;
    Ok(Phase1::Done)
}

#[inline(always)]
fn phase1_pass<const STOPS: bool, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    pcx: &PullCx<'_>,
    (idx, ch): (ReplIndex<'_>, View<'_>),
    rows: &mut Rows<'_>,
    (mut cursor, mut chosen, shuf): (usize, Option<Chosen>, Option<&dyn ShuffleSource>),
    (settled, stop): (u32, Stop),
) -> Result<Pass, ReplError> {
    while cursor < rows.n {
        if let Some(ask) = halts::<STOPS>(rows, cursor, chosen.is_none(), stop) {
            return Ok(Pass::Choose(ask));
        }
        let ev = *rows.ev.get(cursor).ok_or(ReplError::Staging)?;
        // Only a damage row can meet protection: every other row skips it.
        if ev.kind == K::DamageDealt as u8 {
            match protected(g, pcx, (&idx, &ch), rows, (cursor, &ev, &mut chosen, shuf))? {
                Prot::No => {}
                Prot::Done => continue,
                Prot::Ask(p) => return Ok(Pass::Choose(p)),
            }
        }
        if each_token::creates(&ev) && settled != creation::slot(&ev) {
            return Ok(Pass::Creation(cursor, chosen));
        }
        let ev = name_draw(g, &idx, rows, cursor, ev);
        let (ap, rs) = (rows.applied_of(cursor), drawn::staged(rows, cursor, &ev));
        let cand = probe(g, pcx.prog, &idx, &ch, &ev, &ap, rs);
        if let Some(c) = chosen.take() {
            let r = &mut Reads {
                g: &mut *g,
                prog: pcx.prog,
            };
            answer_row(r, &idx, &ch, rows, (cursor, &cand, c), shuf)?;
            if drawn::in_place(rows.rows(), cursor) {
                return Ok(Pass::Choose(drawn::stop(cursor)));
            }
            continue;
        }
        let cand = alike::still(&idx, &ev, cand);
        if repl_index::is_empty(&cand) {
            if ev.kind == K::DamageDealt as u8 {
                return Ok(Pass::Damage(cursor));
            }
            cursor = advance_plain(g, (pcx.prog, &ch), rows, cursor, &ev)?;
            continue;
        }
        if let Some(p) = settle(g, pcx.prog, (&idx, &ch), rows, (cursor, &ev, &cand), shuf)? {
            return Ok(Pass::Choose(p));
        }
    }
    Ok(Pass::Done)
}

/// Applies the one of the candidates `cand` of the row `ev` at `cursor` that is applied unasked, or gives
/// what phase 1 stops at: the question which one is, or a routine that is run in the row's place.
#[inline(always)]
fn settle<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ic: (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    (cursor, ev, cand): (usize, &Event, &Bits),
    shuf: Option<&dyn ShuffleSource>,
) -> Result<Option<Phase1>, ReplError> {
    let (idx, ch) = ic;
    if drawn::inherits(g, idx, rows, (cursor, ev, cand)) {
        return Ok(None);
    }
    let (sub, cant) = narrow(idx, cand);
    let sub = once_for_all(g, prog, ic, rows, (ev, sub));
    let first = repl_index::first(&sub).unwrap_or(0);
    let e = idx.entry(first);
    let n = repl_index::count(&sub);
    let reads = &mut Reads { g: &mut *g, prog };
    if let Some((i, amount)) = lone(reads, ic, rows, cursor, (first, &e, &sub, n), cant) {
        apply_one(g, prog, ic, rows, (cursor, i, amount), shuf)?;
        if drawn::in_place(rows.rows(), cursor) {
            return Ok(Some(drawn::stop(cursor)));
        }
        return Ok(None);
    }
    Ok(Some(ask(g, ch, rows, cursor, (ev, &e, sub, n))))
}

/// The question which of the `n` candidates `sub` of the row `ev` at `cursor` is applied; `e` is the first.
#[inline(always)]
fn ask<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &Rows<'_>,
    cursor: usize,
    (ev, e, sub, n): (&Event, &ReplEntry, Bits, u32),
) -> Phase1 {
    // A lone entry its affected object's owner decides (903.9b) asks
    // that owner; otherwise the 616.1 decider chooses.
    let owner = (n == 1 && repl_index::commander::owner_decides(e))
        .then(|| owner_of(g, ev.a))
        .flatten();
    let decider = owner.unwrap_or_else(|| super::decider_in(g, ch, ev, rows.rows()));
    Phase1::Choose {
        cursor,
        cand: sub,
        own_cand: false,
        decider,
    }
}

/// What stops the pass before row `cursor` is looked at: the player whose rows begin there has early
/// choices (`stop`), or a later draw, with nothing to choose (CR 121.2): the caller writes the rows
/// before it, and looks at it anew. `fresh`: no answer waits for the row.
#[inline(always)]
fn halts<const STOPS: bool>(
    rows: &Rows<'_>,
    cursor: usize,
    fresh: bool,
    stop: Stop,
) -> Option<Phase1> {
    if STOPS && stop.at(rows, cursor) {
        return Some(Stop::ask(cursor));
    }
    (fresh && drawn::waits(rows, cursor)).then_some(Phase1::Choose {
        cursor,
        cand: repl_index::EMPTY,
        own_cand: false,
        decider: 0,
    })
}

/// The candidates `sub` of `ev`, where several of them may be one effect for all the damage of one
/// time ([`super::body::one_for_all`]).
#[inline(always)]
fn once_for_all<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ic: (&ReplIndex<'_>, &View<'_>),
    rows: &Rows<'_>,
    (ev, sub): (&Event, Bits),
) -> Bits {
    if ev.kind != K::DamageDealt as u8 || repl_index::count(&sub) < 2 {
        return sub;
    }
    super::body::one_for_all(g, prog, ic, rows.rows(), (ev, sub))
}

/// [`unasked`], where a "can't" effect is applied first of all (CR 614.17).
#[inline(always)]
fn lone<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    ic: (&ReplIndex<'_>, &View<'_>),
    rows: &Rows<'_>,
    cursor: usize,
    of: (usize, &ReplEntry, &Bits, u32),
    cant: bool,
) -> Option<(usize, u8)> {
    if cant {
        return Some((of.0, 0));
    }
    unasked(reads, ic, rows, cursor, of)
}

/// The entry that applies unasked, and the amount of a shield (0 for as much as it can), when
/// the candidates `sub` of row `cursor`, `n` of them and `first` with entry `e` the lowest,
/// leave nothing to choose (CR 616.1): one mandatory effect, or one over again
/// ([`super::alike`]). A shield that sources contend for, or several shields, are its player's
/// choice as far as they leave one (CR 615.7; [`Contest`]).
#[inline(always)]
pub(super) fn unasked<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &Rows<'_>,
    cursor: usize,
    (first, e, sub, n): (usize, &ReplEntry, &Bits, u32),
) -> Option<(usize, u8)> {
    if n > 1 && alike::all(reads.g, reads.prog, (idx, ch), sub, (first, e)) {
        return Some((first, 0));
    }
    if n == 1 && (e.flags() & flags::OPTIONAL != 0 || each_token::asked(e)) {
        return None;
    }
    let one = (n == 1).then_some((first, 0));
    // Only damage is weighed; the contest is large, so every other event passes it by.
    if rows.ev.get(cursor).and_then(Event::event_kind) != Some(K::DamageDealt) {
        return one;
    }
    weighed(reads, (idx, ch), rows, cursor, sub, one)
}

/// [`unasked`] for a damage row: what the shields leave, or `one` where there is nothing to weigh.
#[cold]
#[inline(never)]
fn weighed<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &Rows<'_>,
    cursor: usize,
    sub: &Bits,
    one: Option<(usize, u8)>,
) -> Option<(usize, u8)> {
    Contest::weigh(reads, idx, ch, rows, cursor, sub).map_or(one, |c| c.forced(reads.g, idx, sub))
}

/// The row `ev` at `cursor`, a `Draw` naming the card it would take, so the
/// entry of that card hears it (CR 121.1, 903.9b). Only a commander's card is
/// written, or a name already there put right; every other row is unchanged,
/// at the cost of one test when no commander is in a library.
#[inline(always)]
fn name_draw<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    rows: &mut Rows<'_>,
    cursor: usize,
    ev: Event,
) -> Event {
    let heard = idx.zq() & repl_index::commander::HEARS_DRAWN_SELF != 0;
    if ev.kind != K::Draw as u8 || (ev.a == 0 && !heard) {
        return ev;
    }
    named_draw(g, rows, cursor, ev)
}

/// The body of [`name_draw`], for a row some entry may hear by its card.
#[inline(never)]
fn named_draw<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    cursor: usize,
    ev: Event,
) -> Event {
    let card = crate::act::resolved(g, rows.rows(), cursor, ev.batch).a;
    let commander = card != 0
        && crate::replace::slot_of(g, card)
            .and_then(|si| g.regions().slots.get(si))
            .is_some_and(|s| gx_state::event::emit::commander::index_of(s.cmdr).is_some());
    if card == ev.a || !(commander || ev.a != 0) {
        return ev;
    }
    let named = Event { a: card, ..ev };
    if let Some(r) = rows.ev.get_mut(cursor) {
        *r = named;
    }
    named
}

/// What protection did to the row at the cursor.
enum Prot {
    /// The row is not prevented by protection.
    No,
    /// The row is handled (prevented, or a shield answered): go on.
    Done,
    /// Another prevention competes with protection: the 616.1 choice.
    Ask(Phase1),
}

#[inline(never)]
/// CR 702.16e: protection prevents the damage. A prevention that still serves
/// the row and whose order matters ([`protection::matters`]) orders against it
/// (CR 615.1, 615.5, 615.7, 616.1): those entries are the candidates, the
/// damaged object's controller decides, applying one does its work (protection
/// prevents what is left) and declining one is protection first.
fn protected<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    pcx: &PullCx<'_>,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    (cursor, ev, chosen, shuf): (
        usize,
        &gx_state::event::Event,
        &mut Option<Chosen>,
        Option<&dyn ShuffleSource>,
    ),
) -> Result<Prot, ReplError> {
    noted::listen(rows, idx, pcx.prog);
    // CR 615.12: what says that the damage can't be prevented comes before all that would.
    if idx.has_cant(K::DamageDealt) {
        let row = (ev, &rows.applied_of(cursor), rows.rows());
        if let Some(i) = super::shield::settles(g, pcx.prog, (idx, ch), row) {
            apply_one(g, pcx.prog, (idx, ch), rows, (cursor, i, 0), shuf)?;
            return Ok(Prot::Done);
        }
    }
    if !protection::prevents(g, pcx.prog, ch, ev) {
        return Ok(Prot::No);
    }
    let (ap, rs) = (rows.applied_of(cursor), rows.rows());
    let all = probe(g, pcx.prog, idx, ch, ev, &ap, rs);
    let mut cand = protection::rivals(g, idx, &all);
    if let Some(c) = chosen {
        protection::asked_before(g, idx, &all, c.entry, &mut cand);
    }
    if repl_index::is_empty(&cand) {
        if let Some(i) = protection::unasked(g, idx, &all) {
            *chosen = None;
            apply_one(g, pcx.prog, (idx, ch), rows, (cursor, i, 0), shuf)?;
            return Ok(Prot::Done);
        }
        noted::protection(rows, cursor, pcx.prog)?;
        rows.result |= result::PREVENTED;
        *chosen = None;
        return Ok(Prot::Done);
    }
    let Some(c) = chosen.take() else {
        let decider = super::decider_in(g, ch, ev, rows.rows());
        return Ok(Prot::Ask(Phase1::Choose {
            cursor,
            cand,
            own_cand: false,
            decider,
        }));
    };
    // Engine point (CR 615.7, 616.1): wrong, the shield takes all it can whatever the answer.
    let c = if gx_state::mutant::on("protected-shield-part-ignored") {
        Chosen { amount: 0, ..c }
    } else {
        c
    };
    let r = &mut Reads {
        g: &mut *g,
        prog: pcx.prog,
    };
    answer_row(r, idx, ch, rows, (cursor, &cand, c), shuf)?;
    Ok(Prot::Done)
}

/// [`phase1_via`] from `cursor` on when an entering permanent deferred its own modifiers or choices
/// (`result::OWN_DEFERRED`; CR 614.1c, 616.1e): `settled`,
/// `entries` and `stop` as there.
#[cold]
#[inline(never)]
fn phase1_own<'a, G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'a>),
    rows: &mut Rows<'_>,
    (mut cursor, mut chosen, shuf): (usize, Option<Chosen>, Option<&dyn ShuffleSource>),
    (mut settled, mut entries, stop): (u32, Late<'a>, Option<Stop>),
) -> Result<Option<Phase1>, ReplError>
where
    G::Derived: Buffer,
{
    let mut stale = true;
    while cursor < rows.n {
        if stale {
            repl_index::refresh_only(g, d, &pcx.prog, &mut pcx.work)?;
            stale = false;
        }
        let ev = *rows.ev.get(cursor).ok_or(ReplError::Staging)?;
        if let Some(ask) = own_ask(rows, cursor, &ev, stop) {
            return Ok(Some(ask));
        }
        if protection::prevents(g, pcx.prog, &d.view(), &ev) {
            noted::protection(rows, cursor, pcx.prog)?;
            rows.result = (rows.result & !result::OWN_APPLIED) | result::PREVENTED;
            chosen = None;
            continue;
        }
        if each_token::creates(&ev) && settled != creation::slot(&ev) {
            let at = (cursor, &mut chosen);
            if let Some(ask) = creation::settle((g, d, pcx), rows, at, shuf, &mut entries)? {
                return Ok(Some(ask));
            }
            settled = creation::made(rows, cursor);
            continue;
        }
        let own_cand = own_option((g, d, pcx), rows, cursor)?;
        let dv: &G::Derived = d;
        let (idx, ch) = (repl_index::read(dv)?, dv.view());
        noted::listen(rows, &idx, pcx.prog);
        let (ap, rs) = (rows.applied_of(cursor), drawn::staged(rows, cursor, &ev));
        let cand = probe(g, pcx.prog, &idx, &ch, &ev, &ap, rs);
        let r = &mut Reads {
            g: &mut *g,
            prog: pcx.prog,
        };
        if let Some(c) = chosen.take() {
            if answer_own(r, (&idx, &ch), rows, (cursor, &cand, c, own_cand), shuf)? {
                crate::act::entering::deferred_own((g, d, pcx), rows, cursor, true)?;
            }
            continue;
        }
        let cand = alike::still(&idx, &ev, cand);
        if repl_index::is_empty(&cand) {
            if own_cand {
                crate::act::entering::deferred_own((g, d, pcx), rows, cursor, true)?;
            } else {
                stale = ev.event_kind() == Some(K::DamageDealt);
                rows.result &= !result::OWN_APPLIED;
                cursor = advance(g, d, pcx, rows, cursor)?;
            }
        } else if let Some(c) =
            decide_own(r, (&idx, &ch), rows, (cursor, &ev, &cand, own_cand), shuf)?
        {
            return Ok(Some(c));
        }
    }
    crate::act::entering::copying::settled(rows);
    crate::act::entering::chosen::settled(rows);
    rows.result &= !(result::OWN_DEFERRED | result::OWN_APPLIED);
    Ok(None)
}

/// Whether the own option of the object that row `cursor` puts onto the battlefield is still open.
fn own_option<G: EmitStore + Source>(
    parts: (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    cursor: usize,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let moves = (rows.ev.get(cursor)).is_some_and(|r| r.kind == K::ZoneMove as u8);
    Ok(rows.result & result::OWN_APPLIED == 0
        && moves
        && crate::act::entering::deferred_own(parts, rows, cursor, false)?)
}

/// Phase 1 stopped at `cursor` while the choice of the object the move `mv` makes, staged when its
/// own option was applied, is still unanswered (CR 616.1e, 616.1f): no candidate is open, which says
/// so in the frame. First of all, phase 1 stops at `stop`.
fn own_ask(rows: &Rows<'_>, cursor: usize, mv: &Event, stop: Option<Stop>) -> Option<Phase1> {
    if stop.is_some_and(|s| s.at(rows, cursor)) {
        return Some(Stop::ask(cursor));
    }
    let asked = |r| crate::act::entering::chosen::own_asked(mv, r);
    let open = rows.result & result::OWN_APPLIED != 0 && rows.rows().iter().any(asked);
    open.then_some(Phase1::Choose {
        cursor,
        cand: repl_index::EMPTY,
        own_cand: false,
        decider: 0,
    })
}

fn answer_own<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    (cursor, cand, c, own_cand): (usize, &Bits, Chosen, bool),
    shuf: Option<&dyn ShuffleSource>,
) -> Result<bool, ReplError> {
    if c.entry == super::OWN_ENTRY {
        let other = repl_index::is_empty(cand)
            || idx
                .entry(repl_index::first(&narrow(idx, cand).0).unwrap_or(0))
                .class()
                == repl_index::class::OTHER;
        return (own_cand && c.amount == 0 && other)
            .then_some(true)
            .ok_or(ReplError::NotCandidate(c.entry));
    }
    let n0 = rows.n;
    answer_row(reads, idx, ch, rows, (cursor, cand, c), shuf)?;
    if rows.n < n0 {
        rows.result &= !result::OWN_APPLIED;
    }
    Ok(false)
}

fn decide_own<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    (cursor, ev, cand, own_cand): (usize, &gx_state::event::Event, &Bits, bool),
    shuf: Option<&dyn ShuffleSource>,
) -> Result<Option<Phase1>, ReplError> {
    let (sub, cant) = narrow(idx, cand);
    let sub = once_for_all(reads.g, reads.prog, (idx, ch), rows, (ev, sub));
    let first = repl_index::first(&sub).unwrap_or(0);
    let n = repl_index::count(&sub);
    let e = idx.entry(first);
    let own_in_sub = own_cand && e.class() == repl_index::class::OTHER;
    let lone = if cant || (own_in_sub && alike::never_ordered()) {
        Some((first, 0))
    } else if own_in_sub {
        None
    } else {
        unasked(reads, (idx, ch), rows, cursor, (first, &e, &sub, n))
    };
    if let Some((i, amount)) = lone {
        let n0 = rows.n;
        apply_one(
            reads.g,
            reads.prog,
            (idx, ch),
            rows,
            (cursor, i, amount),
            shuf,
        )?;
        if rows.n < n0 {
            rows.result &= !result::OWN_APPLIED;
        }
        return Ok(None);
    }
    let owner = (n == 1 && !own_in_sub && repl_index::commander::owner_decides(&e))
        .then(|| owner_of(reads.g, ev.a))
        .flatten();
    Ok(Some(Phase1::Choose {
        cursor,
        cand: sub,
        own_cand: own_in_sub,
        decider: owner.unwrap_or_else(|| super::decider_in(reads.g, ch, ev, rows.rows())),
    }))
}

/// Drops any staged `PatchAdd` whose token creation, or entry as a copy, was replaced away in phase 1 (CR 707.9b). A patch made on top
/// of another in the batch holds that one: its row stands behind it, so it is settled first.
#[cold]
#[inline(never)]
fn prune_orphan_patches(rows: &mut Rows<'_>) {
    rows.result &= !result::HAS_PATCH;
    // The record of a card that enters as a copy names its patch on the row; one that does not may hold any.
    let holds = |r: &Event| r.kind == K::CeAdd as u8 && !changed::is(r);
    if rows.rows().iter().any(|r| holds(r) && r.b == 0) {
        return;
    }
    for i in (0..rows.n).rev() {
        let Some(ev) = rows.ev.get(i).filter(|e| e.kind == K::PatchAdd as u8) else {
            continue;
        };
        let id = ev.c() as u8;
        let on_top = rows.rows().iter().any(|r| {
            r.kind == K::PatchAdd as u8 && patch_from_row(r).is_some_and(|p| p.parent == id)
        });
        let held = rows.rows().iter().any(|r| {
            r.kind == K::ZoneMove as u8
                && r.cause == gx_state::zone::Cause::Create as u8
                && r.flags() & gx_state::event::emit::CREATE_PATCH != 0
                && (r.b >> 24) as u8 == id
                || holds(r) && copy_val::patch(r.b) == id
        });
        if !held && !on_top {
            rows.remove(i);
        }
    }
}

/// The decider's answer `c` for row `at` among candidates `cand`: apply
/// the entry (with split amount for a contested finite shield), or decline an
/// optional entry or declinable contested shield (it joins the applied set).
#[inline(always)]
pub(super) fn answer_row<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    (at, cand, c): (usize, &Bits, Chosen),
    shuf: Option<&dyn ShuffleSource>,
) -> Result<(), ReplError> {
    let (sub, _) = narrow(idx, cand);
    let i = usize::from(c.entry & !DECLINE);
    if !repl_index::has(&sub, i) || !shield_answer_ok(reads, idx, ch, rows, (at, &sub), i, c) {
        return Err(ReplError::NotCandidate(c.entry));
    }
    if c.entry & DECLINE != 0 {
        if let Some(a) = rows.applied.get_mut(at) {
            repl_index::insert(a, i);
        }
        if repl_index::routine::is_token_rider(idx.entry(i).routine) {
            each_token::used(idx, rows, at, i);
        }
        // Engine point (CR 614.1a, 616.1, wrong): a declined optional token
        // replacement still makes its token.
        if gx_state::mutant::on("token-may-declined-applies")
            && repl_index::routine::is_token_rider(idx.entry(i).routine)
        {
            return rider::after(reads.g, reads.prog, ch, (idx, rows), at, &idx.entry(i));
        }
        return Ok(());
    }
    apply_one(
        reads.g,
        reads.prog,
        (idx, ch),
        rows,
        (at, i, c.amount),
        shuf,
    )
}

/// [`apply_entry`], or its chance twin for a coin or die roll when `shuf` is given (CR 705.3,
/// 706.2), and its follow-up ([`rider::after`]).
#[inline(always)]
pub(super) fn apply_one<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    (at, i, amount): (usize, usize, u8),
    shuf: Option<&dyn ShuffleSource>,
) -> Result<(), ReplError> {
    let was = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let had = rows.n;
    // Asked of a move alone, so that no other replaced event pays for it (CR 731.3e).
    let cards = (was.kind == K::ZoneMove as u8
        && super::program_filter::cards_alone(g, prog, (idx, ch), i, &was))
    .then_some(was);
    if shuf.is_some() && was.kind == K::Chance as u8 {
        super::chance::apply_entry(g, idx, rows, (at, i), shuf)?;
    } else {
        apply_entry(g, idx, ch, rows, at, i, amount)?;
    }
    rider::after(g, prog, ch, (idx, rows), at, &idx.entry(i))?;
    if let Some(was) = cards {
        super::program_filter::cards_apart(&was, rows);
    }
    drawn::again(g, prog, (idx, ch), rows, (at, &was, had));
    Ok(())
}
