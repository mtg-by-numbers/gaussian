//! `gx-core::act::entering::asks`: what an entering object's own text asks its controller, as the
//! marks that hold the answers, and whether it waits for the order of the effects on the entering
//! (CR 614.1c, 614.12a, 616.1e, 616.1f).
//!
//! Beside another effect the choices are part of the object's own option of the order
//! (`replace::OWN_ENTRY`): [`Choices::stage`] runs when that option is applied, and phase 1 waits
//! for the answers ([`chosen::own_asked`]). With no other effect they are staged with the batch and
//! asked where they always were: a counter's choice before phase 1, any other after it.
//!
//! "May enter as a copy" is applied before every other effect (CR 616.1c); what the copied card does
//! itself is then in the order like a printed card's (`copying`). Devour, amplify and tribute are asked
//! before the order (`own::pick_marks`), which is one of the orders the rule allows.

use gx_prog::chosen as table;
use gx_prog::enter::Entry;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::{self, Cause, ZoneClass};
use gx_view::derive::{Buffer, PullCx, Source};
use gx_view::repl_index;

use super::{chapter, chosen, grant, insert};
use crate::chosen as link;
use crate::replace::{ReplError, Rows, probe, result};

/// The marks of [`Choices`] after its kinds of chosen value, in the order they
/// are asked.
const LINKS: [u16; 6] = [
    link::CHOSEN_SIZE_LINK,
    chapter::READ_AHEAD_LINK,
    link::RIOT_LINK,
    link::UNLEASH_LINK,
    link::ENTER_PRICE_LINK,
    link::COUNTER_CHOICE_LINK,
];

/// What the own text of one entering object asks.
#[derive(Clone, Copy)]
pub(super) struct Choices {
    /// The kinds of value it chooses ([`Entry::choose`]).
    kinds: [u8; 2],
    /// Bit `i`: mark [`LINKS`]`[i]`.
    marks: u8,
    /// The card a reveal asks for (CR 701.20a).
    reveal: Option<u32>,
    /// The life it may take to enter untapped (CR 119.4), 0 for none.
    price: u16,
    /// The kinds of counter it may enter with (CR 614.12a).
    either: gx_prog::enter::Either,
    /// Whether the creature type is asked before phase 1 (`super::retype::asked_early`).
    early: bool,
}

impl Choices {
    /// The choices of entry `e`; `ahead` for a Saga with read ahead (CR 702.155b), and the card its
    /// reveal asks for.
    pub(super) fn of(e: &Entry, ahead: bool, reveal: Option<u32>) -> Self {
        let asks = [
            // CR 208.2b: one of the two listed sizes.
            e.chooses_size(),
            ahead,
            e.riot,
            e.unleash,
            e.price() != 0,
            e.either.kinds[0] != 0,
        ];
        let marks = (asks.iter().rev()).fold(0, |m, &a| m << 1 | u8::from(a));
        Self {
            kinds: e.choose,
            marks,
            reveal,
            price: e.price(),
            either: e.either,
            early: false,
        }
    }

    /// Whether the choice of counters stands under the entry's test, `Entry::pair1_if` (CR 702.138c).
    pub(super) const fn counters_if(self) -> bool {
        self.marks & 1 << 5 != 0 && self.either.gated
    }

    /// Without the choice of counters.
    pub(super) const fn no_counters(mut self) -> Self {
        self.marks &= !(1 << 5);
        self
    }

    /// The same, its creature type asked before phase 1 if `early`.
    pub(super) const fn early(mut self, early: bool) -> Self {
        self.early = early;
        self
    }

    /// Whether nothing is asked.
    pub(super) const fn none(self) -> bool {
        self.kinds[0] == 0 && self.kinds[1] == 0 && self.marks == 0 && self.reveal.is_none()
    }

    /// Those that `rows` hold no mark of for `me`, answered or not: a mark there was asked outside
    /// the order.
    pub(super) fn unasked(mut self, rows: &[Event], me: u32) -> Self {
        for k in &mut self.kinds {
            if table::row(*k).is_some_and(|r| marked(rows, me, r.link)) {
                *k = table::kind::NONE;
            }
        }
        for (i, &l) in LINKS.iter().enumerate() {
            if self.marks & 1 << i != 0 && marked(rows, me, l) {
                self.marks &= !(1 << i);
            }
        }
        self.reveal = (self.reveal).filter(|_| !marked(rows, me, link::REVEAL_LINK));
        self
    }

    /// Stages the marks for `me` at row `at`, the counters they set in `acc`; returns the next row.
    pub(super) fn stage<G: EmitStore + ?Sized>(
        self,
        g: &mut G,
        rows: &mut Rows<'_>,
        (mut at, batch, me): (usize, u16, u32),
        acc: &mut grant::Counters,
    ) -> Result<usize, ReplError> {
        if let Some(card) = self.reveal {
            // Every player sees the card (CR 701.20a); declining drops both rows and taps the land.
            insert(rows, at, chosen::mark_row(batch, me, link::REVEAL_LINK))?;
            let all = (1u32 << g.regions().n) - 1;
            let shown = Event::new(K::Reveal, batch).with_a(card).with_b(all);
            insert(rows, at + 1, shown)?;
            at += 2;
        }
        for r in self.kinds.into_iter().filter_map(table::row) {
            let row = at;
            at = stage_mark(rows, (at, batch, me), r.link, acc)?;
            if self.early
                && r.link == link::CHOSEN_TYPE_LINK
                && let Some(m) = rows.ev.get_mut(row)
            {
                *m = m.with_c(chosen::EARLY);
            }
        }
        for (i, &l) in LINKS.iter().enumerate() {
            if self.marks & 1 << i != 0 {
                let row = at;
                at = stage_mark(rows, (at, batch, me), l, acc)?;
                let Some(r) = rows.ev.get_mut(row) else {
                    continue;
                };
                if l == link::ENTER_PRICE_LINK {
                    *r = r.with_c(u32::from(self.price));
                } else if l == link::COUNTER_CHOICE_LINK {
                    *r = either_row(r, self.either);
                    // One of each: the answer takes away those not chosen (`control::replace::entry::counters`).
                    for k in self.either.kinds.into_iter().filter(|&k| k != 0) {
                        grant::add_counter(acc, k, 1)?;
                    }
                }
            }
        }
        Ok(at)
    }
}

/// The mark `r` with what the choice `either` offers.
fn either_row(r: &Event, either: gx_prog::enter::Either) -> Event {
    let [a, b, c] = either.kinds.map(u32::from);
    let flags = if either.all_but { link::ALL_BUT } else { 0 };
    r.with_c(a | b << 8 | c << 16).with_flags(flags)
}

/// Stages mark `l` of `me` at `at`, with the counter in `acc` that its answer raises or lowers
/// (CR 702.155b, 702.136a, 702.98a). Returns the next row.
pub(super) fn stage_mark(
    rows: &mut Rows<'_>,
    (at, batch, me): (usize, u16, u32),
    l: u16,
    acc: &mut grant::Counters,
) -> Result<usize, ReplError> {
    use gx_view::sba_cand::counter::{LORE, PLUS_ONE};
    insert(rows, at, chosen::mark_row(batch, me, l))?;
    if l == chapter::READ_AHEAD_LINK {
        grant::add_counter(acc, LORE, 1)?;
    } else if l == link::RIOT_LINK || l == link::UNLEASH_LINK {
        grant::add_counter(acc, PLUS_ONE, 1)?;
    }
    Ok(at + 1)
}

/// Whether `rows` holds a mark of `me` with link `l`, answered or not.
pub(super) fn marked(rows: &[Event], me: u32, l: u16) -> bool {
    rows.iter()
        .any(|r| r.a == me && chosen::link_of(r) == Some(l))
}

/// The own riot and unleash of `me` with entry `e` that no row of `rows` asks yet.
pub(super) fn waiting(rows: &[Event], me: u32, e: Option<Entry>) -> [Option<u16>; 2] {
    let has = |has, l| (has && !marked(rows, me, l)).then_some(l);
    [
        has(e.is_some_and(|e| e.riot), link::RIOT_LINK),
        has(e.is_some_and(|e| e.unleash), link::UNLEASH_LINK),
    ]
}

/// Stages at `at` those of `own` ([`waiting`]) that another permanent has given `me` too: a granted
/// one is asked before the order, and one mark kind holds the answers of every instance (CR
/// 702.136b), so the object's own is asked with it. Returns the next row.
pub(super) fn along(
    rows: &mut Rows<'_>,
    (mut at, batch, me): (usize, u16, u32),
    own: [Option<u16>; 2],
    acc: &mut grant::Counters,
) -> Result<usize, ReplError> {
    for l in own.into_iter().flatten() {
        if marked(rows.rows(), me, l) {
            at = stage_mark(rows, (at, batch, me), l, acc)?;
        }
    }
    Ok(at)
}

/// Whether another replacement effect applies to the move at row `i`, so that the object's own
/// choice waits for the order (CR 616.1, 616.1e). `defer` is the batch's answer, read once, or for a
/// copy the answer of `copying`.
#[cold]
#[inline(never)]
pub(super) fn beside<G: EmitStore + Source>(
    parts: (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &Rows<'_>,
    defer: &mut Option<bool>,
    i: usize,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 616.1e, wrong): the object's own choice is always applied last.
    if gx_state::mutant::on("own-entry-choice-always-last") {
        return Ok(false);
    }
    let (g, d, pcx) = parts;
    Ok(own_waits((g, d, pcx), rows, defer, i)? && meets_other((g, d, pcx), rows, i..i + 1)?)
}

/// Whether the "enters tapped" and the counters of the object that row `i` moves wait for phase 1
/// (CR 616.1e): those of a card with its whole batch, those of a token, whose entry is staged when
/// phase 1 reaches it ([`super::late`]), when something is beside it or phase 1 already takes own
/// options.
pub(super) fn own_waits<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &Rows<'_>,
    defer: &mut Option<bool>,
    i: usize,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    if rows.rows().get(i).is_some_and(super::late::is_create) {
        // Engine point (CR 616.1e, wrong): what a token does itself is no option of the order.
        return Ok(!gx_state::mutant::on("token-entry-goes-first")
            && (rows.result & result::OWN_DEFERRED != 0
                || meets_other((g, d, pcx), rows, i..i + 1)?));
    }
    Ok(match *defer {
        Some(v) => v,
        None => *defer.insert(meets_other((g, d, pcx), rows, i..rows.n)?),
    })
}

/// Whether an object that a row of `span` moves onto the battlefield meets an entering replacement
/// (CR 614.1c, 614.12, 616.1e); when false, own modifiers stay inline so phase 1 pays nothing. A
/// token counts only when it is the one asked about.
#[cold]
#[inline(never)]
pub(super) fn meets_other<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &Rows<'_>,
    span: core::ops::Range<usize>,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let mask = K::ZoneMove.mask();
    if gx_state::mutant::on("own-entry-not-616-candidate")
        || repl_index::may_hear(&*g, &mut *d, pcx.prog).is_some_and(|k| k & mask == 0)
    {
        return Ok(false);
    }
    repl_index::refresh_only(&*g, &mut *d, &pcx.prog, &mut pcx.work).map_err(ReplError::Derive)?;
    let dv: &G::Derived = &*d;
    let idx = repl_index::read(dv).map_err(ReplError::Derive)?;
    let (ch, bf) = (dv.view(), zone::battlefield(g.regions().n));
    let (rs, one) = (rows.rows(), span.len() == 1);
    Ok(idx.kinds() & mask != 0
        && idx.zq() & ZoneClass::Enter.bit() != 0
        && span.into_iter().any(|i| {
            rs.get(i).is_some_and(|ev| {
                ev.kind == K::ZoneMove as u8
                    && (one || ev.cause != Cause::Create as u8)
                    && ev.cause != Cause::Cease as u8
                    && zone::unpack_dest(ev.c()).0 == bf
                    && !repl_index::is_empty(&probe(
                        g,
                        pcx.prog,
                        &idx,
                        &ch,
                        ev,
                        &rows.applied_of(i),
                        rs,
                    ))
            })
        }))
}
