//! `gx-core::control::activate::tap_cost::given`: when a mana ability may tap the source of the
//! ability being paid for, which only gives that source up (CR 601.2g, 602.2b, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Potential mana".
//!
//! Such a source can be tapped before it is given up, for this cost or for its own mana, and only
//! one of the two. The payment judge ([`crate::judge`]) is asked about each answer of that
//! window: with what it taps tapped and what it adds in the pool, can the payment be finished?
//! The window lists what the judge does not refuse ([`leaves`]), the tap question
//! leaves the source out where another set is better ([`dead`]), and automatic payment takes a
//! step of the judge's plan once its own rules' step loses ([`step`]).

use super::super::{plain, stage};
use super::another::{made_of, taps_another};
use super::*;
use crate::control::FrameKind;
use crate::control::question::{self, Asked, Change, Way};
use crate::judge::{Answer, How, MANY, OBJS, Step, TAKES, Take, Use, Yield};
use gx_state::zone::status;

/// `dead`, the candidates the question of frame `f` must not list ([`super::pick::dead`]), as the
/// judge corrects it: one that surely pays is not in it, and one that surely loses is while another
/// may pay. The source that `parent` gives up is in it where the judge knows a better way: one
/// without it that surely pays, or that could pay while none with it can.
#[cold]
#[inline(never)]
pub(super) fn dead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, parent): (FrameRef, FrameRef),
    ab: &Ability<'_>,
    done: u16,
    dead: Option<[u32; SLOT_WORDS]>,
) -> Result<Option<[u32; SLOT_WORDS]>, StepError> {
    let Some(source) = crate::control::pay::bar(cx, parent)?.given() else {
        return Ok(dead);
    };
    // Engine point (wrong): the player finds out after the tap.
    if gx_state::mutant::on("tap-pick-given-source-unjudged") {
        return Ok(dead);
    }
    let who = costs::payer(cx, f);
    let said = paying(cx, (parent, source), who, ab, (done, 0), None)?;
    let mut dead = dead.unwrap_or([0; SLOT_WORDS]);
    let mut mark = |c: u16, out: bool| {
        if let Some(w) = dead.get_mut(usize::from(c) / 32) {
            *w = *w & !(1 << (c % 32)) | u32::from(out) << (c % 32);
        }
    };
    let open = said
        .as_ref()
        .is_some_and(|s| s.with.max(s.without) != Said::Lost);
    for (&c, best) in said
        .iter()
        .flat_map(|s| s.held.iter().zip(&s.each).take(s.k))
    {
        if *best != Said::Unknown && open {
            mark(c, *best == Said::Lost);
        }
    }
    mark(source, said.is_some_and(|s| s.without > s.with));
    Ok((dead != [0; SLOT_WORDS]).then_some(dead))
}

/// The best the judge says of a payment once a tap cost has taken a set of permanents.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Said {
    Lost,
    Unknown,
    Pays,
}

/// What one listing of a window has asked already ([`leaves`]).
pub(in crate::control::activate) struct Seen {
    /// What the judge says of the payment as it stands.
    now: Said,
    /// Its objects: the slot of each, those equal to it whose abilities have the same numbers, and
    /// the abilities the question holds.
    slots: [u16; OBJS],
    like: [u32; OBJS],
    rows: [u64; OBJS],
    /// The sure answer for each source asked about: what was listed, what was hidden, what is listed now.
    got: [Option<(u64, u64, u64)>; OBJS],
}

impl Seen {
    /// Asks the question of the window. One not to be asked is not known and names no object.
    fn read<E>(asked: Result<Asked, E>) -> Self {
        let mut seen = Self {
            now: Said::Unknown,
            slots: [u16::MAX; OBJS],
            like: [0; OBJS],
            rows: [0; OBJS],
            got: [None; OBJS],
        };
        if let Ok(a) = asked {
            seen.now = said(a.says(&Change::default()));
            seen.like = a.twins();
            for ((to, rows), (x, &slot)) in
                (seen.slots.iter_mut().zip(&mut seen.rows)).zip(a.slots().iter().enumerate())
            {
                (*to, *rows) = (slot, a.held(x));
            }
        }
        seen
    }

    /// The object in `slot`, if the question holds all of its abilities `of`.
    fn object(&self, slot: u16, of: u64) -> Option<usize> {
        let x = self.slots.iter().position(|&s| s == slot)?;
        (of & !self.rows.get(x)? == 0).then_some(x)
    }

    /// The answer for an object equal to `x` with the same rows `of`, listed and hidden, whose
    /// slot `same` accepts.
    fn equal(&self, x: usize, of: (u64, u64), mut same: impl FnMut(u16) -> bool) -> Option<u64> {
        let (like, rows) = (*self.like.get(x)?, *self.rows.get(x)?);
        let all = self.slots.iter().zip(&self.rows).zip(&self.got).enumerate();
        let mut met = all.filter(|(y, ((_, r), _))| like >> y & 1 != 0 && **r == rows);
        met.find_map(|(_, ((s, _), got))| {
            let (listed, hid, out) = (*got)?;
            ((listed, hid) == of && same(*s)).then_some(out)
        })
    }
}

/// What it says of the sets with the source given up, of those without it, and of those with each
/// of the first `k` permanents of `held`.
struct Sets {
    with: Said,
    without: Said,
    held: [u16; GUARD_MAX],
    each: [Said; GUARD_MAX],
    k: usize,
}

/// [`Sets`] of a tap cost of `ab` of the permanent `who` names, while frame `parent` is paid,
/// which gives up `source`. `None` when that cost cannot take the source, which is untapped, or is
/// not judged.
/// `done` are tapped for it already, `life` it still costs.
fn paying<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (parent, source): (FrameRef, u16),
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    (done, life): (u16, u32),
    enough: Option<Said>,
) -> Result<Option<Sets>, StepError> {
    let cost = TapCost::of(cx, (seat, slot), ab)?;
    let tapped = (cx.g.regions().slots.get(usize::from(source)))
        .is_some_and(|s| s.status & status::TAPPED != 0);
    let Some(cost) = cost.filter(|c| tapped || c.takes(source)) else {
        return Ok(None);
    };
    let n = (cost.n as usize).saturating_sub(usize::from(done));
    let (mut held, mut k) = ([0u16; GUARD_MAX], 0usize);
    for c in bits(&cost.cands) {
        let Some(h) = held.get_mut(k) else {
            return Ok(None);
        };
        (*h, k) = (c, k + 1);
    }
    if n == 0 || k < n || limit::over(Limit::Sets, n > TAP_SET_MAX || sets(k, n) > SETS_MAX) {
        return Ok(None);
    }
    let made = made_of(cx, (seat, slot), (0, ab), false)?;
    let who = (seat, slot, costs::removes_self(ab), None, None);
    let hand = super::super::question::in_hand(cx, who, ab, None);
    let Ok(asked) = question::window_with(cx, parent, &[made.parts().1], Some(&hand)) else {
        return Ok(None);
    };
    // CR 602.5b: a yes with a source whose condition the rest of this cost could end is none.
    if asked.conditions.0 && hand.leaves != [0; SLOT_WORDS] {
        return Ok(None);
    }
    let Some(life) = with_loss(cx, ((seat, slot), ab), life, asked.has().1)? else {
        return Ok(None);
    };
    let bit = |slot: u16| asked.bits(|s| s == slot);
    let before = if ab.tap { bit(slot) } else { 0 };
    let mut out = Sets {
        with: Said::Lost,
        without: Said::Lost,
        held,
        each: [Said::Lost; GUARD_MAX],
        k,
    };
    // Of sets that differ only in equal objects one is asked about; one set needs no look.
    let many = sets(k, n) > 1;
    let like = if many { asked.like() } else { [0; OBJS] };
    let (mut met, mut m) = ([(0u32, Said::Lost); SETS_MAX], 0usize);
    some_set(held.get(..k).unwrap_or(&[]), None, n, &mut |set| {
        let tapped = set.into_iter().flatten().fold(before, |m, c| m | bit(c));
        let tapped = lowest(&like, tapped);
        let known = met.iter().take(m).find(|x| x.0 == tapped).copied();
        // A pool with no room for the mana is not known.
        let said = known.map(|x| x.1).unwrap_or_else(|| {
            said(asked.says(&Change {
                add: made.parts().0,
                life,
                tapped,
                ..Change::default()
            }))
        });
        // One not known is asked about again: the judge may get further with the other.
        let sure = known.is_none() && said != Said::Unknown;
        if let Some(x) = met.get_mut(m).filter(|_| sure) {
            (*x, m) = ((tapped, said), m + 1);
        }
        let best = if set.into_iter().flatten().any(|c| c == source) {
            &mut out.with
        } else {
            &mut out.without
        };
        *best = said.max(*best);
        let done = enough.is_some_and(|e| said >= e);
        for (c, e) in held.iter().zip(&mut out.each).take(k) {
            if set.contains(&Some(*c)) {
                *e = said.max(*e);
            }
        }
        Ok::<_, StepError>(done)
    })?;
    Ok(Some(out))
}

/// The set `of` with each object changed for the lowest equal ones not in it yet: `like` holds the
/// equal objects of each ([`Asked::like`]).
fn lowest(like: &[u32; OBJS], of: u32) -> u32 {
    let (mut out, mut left) = (0u32, of);
    while left != 0 {
        let x = left.trailing_zeros();
        let same = like.get(x as usize).map_or(1 << x, |s| s | 1 << x);
        let mut open = same;
        for _ in 0..(left & same).count_ones() {
            out |= open.isolate_lowest_one();
            open &= open.wrapping_sub(1);
        }
        left &= !same;
    }
    out
}

/// Automatic payment's next step where the source of the ability paid for may be tapped for
/// another source's cost: `rule`, the rule's own, unless nothing pays after it. The rule's steps
/// give each creature to the first cost that takes one and could leave the payment unfinished.
/// Then, or when the rule has none, a step of the judge's plan ([`planned`]); `None` poses the
/// window. `rule` too where no source competes for that source and it is untapped.
#[cold]
#[inline(never)]
pub(crate) fn step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    bar: &Bar,
    rule: Option<(u16, u8)>,
) -> Option<(u16, u8)> {
    let Some((source, f)) = bar.given().zip(cx.top()) else {
        return rule;
    };
    // Engine point (wrong): the rule goes on alone.
    let alone = gx_state::mutant::on("autopay-given-source-unplanned");
    if alone || f.kind != FrameKind::Activate {
        return rule;
    }
    let Ok(asked) = question::window(cx, f, Yield::default()) else {
        return rule;
    };
    let it = asked.bits(|s| s == source);
    let taps = |t: &Take| t.n != 0 && t.how == How::Tap;
    let takes = |u: &Use| u.takes.iter().any(|t| taps(t) && t.from & it != 0);
    let tapped = cx.g.regions().slots.get(usize::from(source));
    let tapped = tapped.is_some_and(|s| s.status & status::TAPPED != 0);
    let open = tapped || asked.facts().uses.iter().any(takes);
    if !open || rule.is_some_and(|(s, i)| !asked.loses(s, i)) {
        return rule;
    }
    match asked.way(&Change::default()) {
        Ok(way) => planned(cx, &asked, &way),
        // Nothing pays before the rule's step either.
        Err(Answer::No) => rule,
        Err(_) => None,
    }
}

/// The step of `way` to take first: a source that taps itself before any other, as the player
/// could give it to another's cost. `None` when it has a step the rule never takes by itself
/// (a card from a hand or a graveyard, one of several permanents to sacrifice, a mana cost, or an
/// ability with nothing to give up, which could go on for good), or begins with a colour the player picks.
fn planned<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    asked: &Asked,
    way: &Way<'_>,
) -> Option<(u16, u8)> {
    let (plan, uses) = (way.plan(), asked.facts().uses);
    let r = cx.g.regions();
    let here = gx_state::zone::battlefield(r.n);
    let away = asked.bits(|s| r.slots.get(usize::from(s)).is_none_or(|s| s.zone != here));
    let by = |s: &Step| uses.get(usize::from(s.by));
    let alone = |u: &Use| {
        let mut took = u.takes.iter().filter(|t| t.n != 0).peekable();
        let bound = u.tap || u.leaves || took.peek().is_some();
        // Which of several permanents to give up is picked after the step, not by the plan.
        let told = |t: &Take| t.how == How::Tap || t.from.count_ones() <= u32::from(t.n);
        u.fee == 0 && bound && took.all(|t| t.from & away == 0 && told(t))
    };
    if !plan.steps().iter().all(|s| by(s).is_some_and(alone)) {
        return None;
    }
    // `s` taps its source, for no mana, and takes nothing a step before it uses, nor moves away what
    // gives such a step its ability (CR 611.3b).
    let used = |p: &Step| {
        let own = by(p).map_or(0, |u| 1 << (u.obj & 31) | u.giver());
        p.took.iter().fold(own, |m, t| m | t)
    };
    let steps = || plan.steps().iter().enumerate();
    let early = |i: usize, s: &Step| {
        let me = by(s).map_or(0, |u| u32::from(u.leaves) << (u.obj & 31));
        let took = s.took.iter().fold(me, |m, t| m | t);
        by(s).is_some_and(|u| u.tap && u.fee == 0)
            && steps().take(i).all(|(_, p)| used(p) & took == 0)
    };
    let free = steps().find(|&(i, s)| early(i, s) && s.took == [0; TAKES]);
    let next = free.or_else(|| steps().find(|&(i, s)| early(i, s)));
    let i = next.map_or(0, |(i, _)| i);
    let picks = |s: &Step| by(s).is_some_and(|u| u.add.n != 0 && u.tag != MANY);
    if plan.steps().get(i).is_some_and(picks) {
        return None;
    }
    way.act(i).map(|a| (a.slot, a.ability))
}

/// The abilities of the permanent in `slot` the window of the top frame lists where `source` is
/// what its payment gives up: of `listed`, all the judge does not refuse, and of `hid`, which the
/// window's own test took out beside one that has to tap `source`, those that surely pay. It refuses one that surely loses, and one
/// that has to tap `source` unless it surely pays, if the payment surely pays now; none where the
/// payment surely loses already.
#[cold]
#[inline(never)]
pub(in crate::control::activate) fn leaves<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    bar: &Bar,
    (seat, slot): (u8, u16),
    (listed, hid): (u64, u64),
    seen: &mut Option<Seen>,
) -> Result<u64, StepError> {
    let window = |f: &FrameRef| f.kind == FrameKind::Activate && f.pc == stage::MANA;
    // Engine point (wrong): the judge is not asked.
    let unread = gx_state::mutant::on("pay-window-given-source-unjudged");
    let Some((source, f)) = bar.given().zip(cx.top().filter(window)) else {
        return Ok(listed);
    };
    let (prog, mut out) = (cx.env.derive.prog, listed);
    let at = plain::face_of(cx.g, &*cx.d, prog, slot);
    // Without a row that has to tap `source`, the test is what it was without this rule.
    let fresh = hid != 0 && taps_given(cx, bar, (seat, slot, at), listed | hid);
    let hid = if fresh { hid } else { 0 };
    if unread || listed | hid == 0 {
        return Ok(listed);
    }
    let seen = seen.get_or_insert_with(|| Seen::read(question::window(cx, f, Yield::default())));
    let now = seen.now;
    if now == Said::Lost {
        return Ok(listed);
    }
    let whole = slot != source && only_taps(cx, (slot, at), listed | hid);
    // Whether every answer was sure: else the judge may get further with the equal source.
    let mut sure = true;
    let mut of = |s: u16| plain::face_of(cx.g, &*cx.d, prog, s);
    let me = seen.object(slot, listed | hid).filter(|_| whole);
    if let Some(out) = me.and_then(|x| seen.equal(x, (listed, hid), |s| of(s) == at)) {
        return Ok(out);
    }
    for i in (0..64u8).filter(|i| (listed | hid) >> i & 1 != 0) {
        let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, slot, i) else {
            break;
        };
        let bit = 1u64 << i;
        let (said, only) = after(cx, bar, (f, source), (seat, slot), &ab, listed & bit != 0)?;
        sure &= said != Some(Said::Unknown);
        match said {
            Some(Said::Pays) => out |= bit,
            Some(Said::Lost) => out &= !bit,
            Some(Said::Unknown) if only && now == Said::Pays => out &= !bit,
            _ => {}
        }
    }
    if let Some(got) = me.filter(|_| sure).and_then(|x| seen.got.get_mut(x)) {
        *got = Some((listed, hid, out));
    }
    Ok(out)
}

/// What the judge says of the payment of frame `f`, which gives up `source`, once `ab` of the
/// permanent `who` names is activated, and whether that has to tap `source`. `listed`: the window's
/// own test lists it.
fn after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    bar: &Bar,
    (f, source): (FrameRef, u16),
    who: (u8, u16),
    ab: &Ability<'_>,
    listed: bool,
) -> Result<(Option<Said>, bool), StepError> {
    if !taps_another(ab) {
        return Ok((own_pays(cx, f, who, ab)?, who.1 == source));
    }
    let life = ab.costs.iter().filter(|l| l.kind == leg::LIFE);
    let life = life.map(|l| u32::from(l.n)).sum();
    let only = costs::outer::only_taps_given(cx, who, ab, bar);
    // One listed already stays unless every set surely loses.
    let open = listed && !only;
    let enough = Some(if open { Said::Unknown } else { Said::Pays });
    let sets = paying(cx, (f, source), who, ab, (0, life), enough)?;
    Ok((sets.map(|s| s.with.max(s.without)), only))
}

/// Whether one of the abilities `rows` of `slot`, whose face is `at`, has to tap the source that
/// `bar` holds.
fn taps_given<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    bar: &Bar,
    (seat, slot, at): (u8, u16, Option<(u16, u8)>),
    rows: u64,
) -> bool {
    let prog = cx.env.derive.prog;
    (0..64u8).filter(|i| rows >> i & 1 != 0).any(|i| {
        let ab = plain::ability_in(&*cx.d, prog, at, slot, i);
        ab.is_some_and(|(ab, _)| {
            taps_another(&ab) && costs::outer::only_taps_given(cx, (seat, slot), &ab, bar)
        })
    })
}

/// Whether the abilities `rows` of `slot`, whose face is `at`, only tap or cost life: then an equal
/// source has the same answer. What leaves its zone could take an effect with it.
fn only_taps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    (slot, at): (u16, Option<(u16, u8)>),
    rows: u64,
) -> bool {
    let prog = cx.env.derive.prog;
    let stays = |k: u8| matches!(k, leg::TAP_UNTAPPED | leg::LIFE);
    (0..64u8).filter(|i| rows >> i & 1 != 0).all(|i| {
        let ab = plain::ability_in(&*cx.d, prog, at, slot, i);
        ab.is_some_and(|(ab, _)| {
            !costs::removes_self(&ab) && ab.costs.iter().all(|l| stays(l.kind))
        })
    })
}

/// What the judge says of the payment of frame `f` once `ab` of the permanent `who` names is
/// tapped for its mana. `None` for one with another cost, which is not judged.
fn own_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    who: (u8, u16),
    ab: &Ability<'_>,
) -> Result<Option<Said>, StepError> {
    if !ab.tap || ab.cost != [0; 8] || !ab.costs.is_empty() {
        return Ok(None);
    }
    let made = made_of(cx, who, (0, ab), false)?;
    // Units of a colour the player picks pay as any of them.
    let (words, picked) = made.parts();
    let Ok(asked) = question::window(cx, f, picked) else {
        return Ok(None);
    };
    let Some(life) = with_loss(cx, (who, ab), 0, asked.has().1)? else {
        return Ok(None);
    };
    let after = Change {
        add: words,
        life,
        tapped: asked.bits(|s| s == who.1),
        ..Change::default()
    };
    Ok(Some(said(asked.says(&after))))
}

/// `life` and what the effect of `ab` takes besides (CR 119.3, 120.3a), for a payment with `there`
/// to spend. `None` when that is not known, or when it is too much and the payment itself costs no
/// life: it need not be there, as a cost has.
fn with_loss<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ((seat, slot), ab): ((u8, u16), &Ability<'_>),
    life: u32,
    there: u32,
) -> Result<Option<u32>, StepError> {
    let loss = super::super::question::amount(cx, slot, ab)?.map_or(0, |(_, loss)| loss);
    // Engine point (wrong): the life is still there to pay with.
    if loss == 0 || gx_state::mutant::on("pay-window-given-source-loss-unread") {
        return Ok(Some(life));
    }
    let all = life.saturating_add(loss.into());
    let has = (cx.g.regions().seats.get(usize::from(seat))).map_or(0, |s| s.life.max(0));
    let owes = u32::try_from(has).unwrap_or(0) > there;
    Ok((loss != u16::MAX && (all <= there || owes)).then_some(all))
}

fn said(a: Answer) -> Said {
    match a {
        Answer::Yes => Said::Pays,
        Answer::No => Said::Lost,
        Answer::Unknown(_) => Said::Unknown,
    }
}

#[cfg(test)]
#[path = "given/tests.rs"]
mod tests;
