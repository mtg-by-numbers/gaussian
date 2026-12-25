//! `gx-core::control::activate::question::freed`: a payment that is only made once a permanent given up
//! for mana no longer stops the mana it needs (CR 601.2g, 605.3a, 611.3b).
//!
//! The judge reads each mana ability on the board as it is. A static ability can take one away, change
//! what it adds or make it dearer, and it does so only while its source is there. So where the judge
//! finds no payment, a permanent with such an ability is given up under an undo mark, the question is
//! asked on that board, and the permanent is put back: a yes is a way to pay, and anything else says
//! nothing. If one is not enough, a second is given up after it.
//!
//! What ends is not read from a list of effects: the mana abilities are read before and after, and the
//! permanent counts if one is there after that was not there before ([`Asked::adds_past`], [`ready`]).
//! What a permanent adds only while the effect lasts can be taken first ([`Asked::also_before`]). The
//! total was locked before anything is given up (CR 601.2f), so the caller asks for that one.
//!
//! Cost: nothing where no cost of a mana ability looks at a permanent with a static ability that does
//! more than give a bonus. Else two readings of the board for each, once a listing.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".

use gx_prog::spell::leg;
use gx_state::event::Event;
use gx_state::store::ObjRef;
use gx_state::zone::Cause;
use gx_view::derive::ViewId;
use gx_view::repl_index::class;

use super::super::{falls, try_activatable, zone_moves_replaced};
use super::fall::{Found, bury};
use super::*;
use crate::control::question::hand;
use crate::control::question::listing::Purse;
use crate::control::question::steady::off::gives;

/// The mana abilities looked at that give a permanent up, what is tried for one play, and the ways to
/// add mana held for each.
const GIVES: usize = 8;
const TRIES: usize = 4;
const WAYS: usize = 10;

const NOTHING: Yield = Yield {
    words: [0; 2],
    key: 0,
    mask: 0,
    n: 0,
    generic: 0,
};

/// The place of the mana to come from the first permanent given up and the second.
const SECOND: u16 = u16::MAX - 1;

/// One permanent to give up: what takes it, and the ways to add mana, each with its ability.
#[derive(Clone, Copy)]
pub(in crate::control) struct Try {
    by: u16,
    taps: bool,
    gone: u16,
    ways: [(u8, Yield); WAYS],
    n: usize,
}

impl Try {
    fn ways(&self) -> &[(u8, Yield)] {
        self.ways.get(..self.n).unwrap_or(&[])
    }

    /// Lets it add what `ab`, ability `i`, adds too.
    fn more(&mut self, i: u8, add: &Coming) {
        for &y in add.ways() {
            if let Some(to) = self.ways.get_mut(self.n) {
                *to = (i, y);
                self.n += 1;
            }
        }
    }
}

/// What there is to give up: the same for each question of one listing
/// ([`Listing`](crate::control::question::listing::Listing)).
pub(in crate::control) type Freed = [Option<Try>; TRIES];

/// Whether a permanent among `seen` could free some mana ability of its controller: only then is a play
/// out of reach of what is there now worth a question.
#[cold]
#[inline(never)]
pub(in crate::control) fn could<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seen: impl Iterator<Item = u16>,
) -> bool {
    let mut of = None;
    for slot in seen {
        if hinders(cx, slot) {
            of = cx.g.regions().slots.get(usize::from(slot));
            break;
        }
    }
    let seat = of.map(|s| s.controller());
    seat.is_some_and(|seat| tries(cx, seat).is_ok_and(|t| t.iter().any(Option::is_some)))
}

/// Whether the object in `slot` is a permanent with a static ability that does more than give power,
/// toughness and keywords, or with a "can't".
fn hinders<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let (at, v, prog) = (usize::from(slot), cx.d.view(), cx.env.derive.prog);
    let r = cx.g.regions();
    let field = zone::battlefield(r.n);
    let Some(s) = r.slots.get(at).filter(|s| s.zone == field && s.pile == 0) else {
        return false;
    };
    let id = chars::ability_face(prog, chars::copies(v.ce_orders), s, v.chars, at);
    id.is_some_and(|id| {
        let mut statics = 0..prog.statics(id.0, id.1).len() as u8;
        let mut defs = prog.repl_defs(id.0, id.1).iter();
        statics.any(|i| !gives(prog, id, i)) || defs.any(|d| d.class == class::CANT)
    })
}

/// The permanents of `seat` to give up for mana, each with one ability that takes it.
#[cold]
#[inline(never)]
fn tries<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Freed, StepError> {
    // Engine point (wrong): each mana ability is read with every permanent still there.
    if gx_state::mutant::on("judge-freed-mana-unread") {
        return Ok([None; TRIES]);
    }
    if let Some(found) = cx.env.judge.freed() {
        return Ok(found);
    }
    let found = find(cx, seat)?;
    cx.env.judge.keep_freed(found);
    Ok(found)
}

fn find<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Freed, StepError> {
    let mut out = [None; TRIES];
    cx.pull(ViewId::Chars)?;
    let mut held = [0; SLOT_WORDS];
    let r = cx.g.regions();
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    let mine = |s: &&u16| (r.slots.get(usize::from(**s))).is_some_and(|s| s.controller() == seat);
    field.iter().filter(mine).for_each(|&s| mark(&mut held, s));
    for (i, word) in held.iter_mut().enumerate() {
        let mut left = *word;
        while left != 0 {
            let bit = left.isolate_lowest_one();
            left ^= bit;
            if !hinders(cx, (i * 32) as u16 + bit.trailing_zeros() as u16) {
                *word ^= bit;
            }
        }
    }
    if held == [0; SLOT_WORDS] {
        return Ok(out);
    }
    let prog = cx.env.derive.prog;
    let mut gives: [Option<(Try, [u32; SLOT_WORDS])>; GIVES] = [None; GIVES];
    each(cx, seat, true, |cx, slot| {
        let mut want = mana_mask(cx, slot)?;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                continue;
            };
            let Some((add, from)) = takes(cx, (seat, slot, i), &ab, &held)? else {
                continue;
            };
            // Another ability of the same permanent at the same price adds another colour.
            let same = |g: &&mut Option<(Try, _)>| {
                let of = |(t, f): &(Try, _)| (t.by, t.taps, *f) == (slot, ab.tap, from);
                g.as_ref().is_none_or(of)
            };
            if let Some(g) = gives.iter_mut().find(same) {
                let new = Try {
                    by: slot,
                    taps: ab.tap,
                    gone: slot,
                    ways: [(0, Yield::default()); WAYS],
                    n: 0,
                };
                g.get_or_insert((new, from)).0.more(i, &add);
            }
        }
        Ok(true)
    })?;
    if gives[0].is_none() {
        return Ok(out);
    }
    let was = (read(cx, seat), ready(cx, seat)?);
    let mut n = 0;
    for (t, from) in gives.into_iter().flatten() {
        for gone in (0..(SLOT_WORDS * 32) as u16).filter(|&s| hand::has(&from, s)) {
            let Some(to) = out.get_mut(n) else {
                return Ok(out);
            };
            let t = Try { gone, ..t };
            let frees = with(cx, seat, &t, |cx| {
                let more = |now: Asked| was.0.is_ok_and(|was| now.adds_past(&was));
                let on = ready(cx, seat).ok()?;
                let frees = on.iter().zip(&was.1).any(|(n, w)| n & !w != 0);
                (frees || read(cx, seat).is_ok_and(more)).then_some(())
            })?;
            if frees.is_some() {
                *to = Some(t);
                n += 1;
            }
        }
    }
    Ok(out)
}

/// The mana abilities of `seat` on the board as it is.
fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Asked, Skip> {
    let mut a = Asked::new();
    crate::control::question::begin(cx, seat, &mut a)?;
    sources(cx, seat, &mut a)?;
    Ok(a)
}

/// The permanents of `seat` with a mana ability that can be activated now, its mana cost left out.
fn ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<[u32; SLOT_WORDS], StepError> {
    let mut on = [0; SLOT_WORDS];
    each(cx, seat, true, |cx, slot| {
        let mut want = mana_mask(cx, slot)?;
        while want != 0 && !hand::has(&on, slot) {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            if try_activatable(cx, seat, slot, i, true)? {
                mark(&mut on, slot);
            }
        }
        Ok(true)
    })?;
    Ok(on)
}

/// What ability `i` of `slot`, `ab`, adds for one other permanent given up, and which of `held` those
/// can be; `None` where it costs anything else, or cannot be activated now.
fn takes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, i): (u8, u16, u8),
    ab: &Ability<'_>,
    held: &[u32; SLOT_WORDS],
) -> Result<Option<(Coming, [u32; SLOT_WORDS])>, StepError> {
    let [l] = ab.costs else {
        return Ok(None);
    };
    let gives_up = matches!(l.kind, leg::SACRIFICE | leg::SACRIFICE_OTHER);
    if !gives_up || l.n != 1 || ab.cost != [0; 8] || !try_activatable(cx, seat, slot, i, true)? {
        return Ok(None);
    }
    let mut from = [0; SLOT_WORDS];
    costs::pick::each_unordered(cx, l, (seat, slot, false, None, None), |p| {
        if p != slot && hand::has(held, p) {
            mark(&mut from, p);
        }
        true
    });
    if from == [0; SLOT_WORDS] {
        return Ok(None);
    }
    Ok(coming(cx, slot, ab)?.map(|add| (add, from)))
}

/// What `read` says once `seat` has given up what `t` says, taken back after; `None` too where the move
/// could be replaced (CR 614.6).
fn with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, R>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    t: &Try,
    read: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Option<R>,
) -> Result<Option<R>, StepError> {
    let moves = zone_moves_replaced(cx)?;
    if !falls(cx, (seat, t.gone), moves) {
        return Ok(None);
    }
    let of = |cx: &mut Ctx<'_, '_, J, L, G, C>, slot: u16| {
        let s = cx.g.regions().slots.get(usize::from(slot));
        s.map(|s| (s.owner(), s.incarnation))
    };
    let (Some((owner, _)), Some((_, incarnation))) = (of(cx, t.gone), of(cx, t.by)) else {
        return Ok(None);
    };
    // What this listing read of the board holds for it as it is.
    let kept = cx.env.judge.aside();
    let said = fall::marked(cx, |cx| {
        let slot = t.by;
        let tap = Event::new(EventKind::Tap, 0).with_a(ObjRef { slot, incarnation }.to_u32());
        let done = (!t.taps || cx.emit_with(&tap, &[]).is_ok())
            && bury(cx, owner, t.gone, Cause::Sacrifice);
        done.then(|| read(cx)).flatten()
    });
    cx.env.judge.back(kept);
    said
}

/// The mana ability to begin with, where what `ask` reads can be paid once a permanent whose effect stops
/// mana is given up for some: that one, or one that adds, before the permanent goes, what it will not
/// after. `ask` reads the question on the board there is then, for the total as it is now.
#[cold]
#[inline(never)]
pub(in crate::control) fn first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    purse: &mut Purse,
    mut ask: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>) -> Result<Asked, Skip>,
) -> Result<Option<Found<()>>, StepError> {
    if cx.env.judge.nothing_freed() {
        return Ok(None);
    }
    let tries = tries(cx, seat)?;
    if tries[0].is_none() {
        return Ok(None);
    }
    let was = read(cx, seat).ok();
    for t in tries.iter().flatten() {
        let one = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
            pays(cx, seat, (&[t], was.as_ref()), purse, &mut ask)
        };
        if let Some(by) = with(cx, seat, t, one)? {
            return Ok(Some((by, ())));
        }
    }
    // CR 611.3b: what one has stopped another can stop too, and be given up as well.
    // Engine point (wrong): one permanent alone is given up.
    if gx_state::mutant::on("judge-freed-mana-by-one-alone") {
        return Ok(None);
    }
    for t in tries.iter().flatten() {
        let two = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
            let next = find(cx, seat).ok()?;
            next.iter().flatten().find_map(|u| {
                let both = |cx: &mut Ctx<'_, '_, J, L, G, C>| {
                    pays(cx, seat, (&[t, u], was.as_ref()), purse, &mut ask)
                };
                with(cx, seat, u, both).ok()?
            })
        };
        if let Some(by) = with(cx, seat, t, two)? {
            return Ok(Some((by, ())));
        }
    }
    Ok(None)
}

/// The mana ability to begin with where what `ask` reads can be paid now, with the mana to come from
/// `gone`, and what `was` holds that taps its source alone for mana: that can be activated before
/// anything is given up.
fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (gone, was): (&[&Try], Option<&Asked>),
    purse: &mut Purse,
    ask: &mut impl FnMut(&mut Ctx<'_, '_, J, L, G, C>) -> Result<Asked, Skip>,
) -> Option<(u16, u8)> {
    let first = gone.first()?;
    if purse.empty() {
        return None;
    }
    let plain = ask(cx).ok()?.all();
    let mut a = plain;
    for (t, obj) in gone.iter().zip([u16::MAX, SECOND]) {
        a.comes_of(obj, t.ways().iter().map(|w| w.1)).ok()?;
    }
    let taken = |s: u16| gone.iter().any(|t| t.taps && t.by == s);
    let with = was.and_then(|w| a.also_before(w, taken));
    // Engine point (wrong): only what there is once the permanent is gone pays.
    let with = with.filter(|_| !gx_state::mutant::on("judge-freed-mana-only-after"));
    let after = a;
    for a in [Some(a), with].into_iter().flatten() {
        if purse.says(a) != crate::judge::Answer::Yes {
            continue;
        }
        let way = cx.env.judge.way(&a).ok();
        let steps = || way.iter().flat_map(|w| w.plan().steps());
        let named = |s: &crate::judge::Step| a.named(s.by);
        // What is only there before the permanent goes comes first.
        let after = |s| named(s).is_some_and(|u| after.has_named(u));
        if let Some(i) = steps().position(|s| !after(s)) {
            return way.as_ref()?.act(i).map(|a| (a.slot, a.ability));
        }
        let mut comes = steps().filter_map(named).filter(|u| u.0 == u16::MAX);
        let add = comes.next().map(|u| u.2);
        let mine = first.ways().iter().find(|w| Some(w.1) == add);
        return Some((first.by, mine.or(first.ways().first())?.0));
    }
    walks(cx, seat, gone, &plain)
}

/// The same where the walk over the sources finds enough for `a`, which asks for mana alone: it counts
/// some that the judge does not hold.
fn walks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    gone: &[&Try],
    a: &Asked,
) -> Option<(u16, u8)> {
    let first = gone.first()?;
    let (total, admit) = a.mana_alone()?;
    // The card that is cast is in the hand yet, for the walk.
    let hand = |_, ab: &Ability<'_>| super::super::potential::takes_hand(ab);
    if super::super::any_mana_ability(cx, seat, hand).unwrap_or(true) {
        return None;
    }
    let s = super::super::potential::try_potential(cx, seat).ok()?;
    let add = |s: &mut mana::Supply, y: &Yield| {
        for w in y.words {
            mana::merge(&mut s.cells, w);
        }
    };
    let next = gone.get(1).map_or(&[(0, NOTHING)][..], |t| t.ways());
    first.ways().iter().find_map(|(i, y)| {
        let pays = next.iter().any(|(_, z)| {
            let mut s = s;
            add(&mut s, y);
            add(&mut s, z);
            mana::pays(&s, &total, admit)
        });
        pays.then_some((first.by, *i))
    })
}
