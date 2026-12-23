//! `gx-core::control::question`: reads a position into a question for the payment judge
//! ([`crate::judge`]; CR 601.2f to 601.2h, 602.2b, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "The judge".
//!
//! [`window`] asks about the payment a frame stands in, at its mana window: the pool, the locked
//! total, what the play's own cost still takes (`cast::question`, `activate::question`), the
//! seat's mana abilities. It has no caller yet.
//!
//! What the judge cannot hold is told apart by what it can do to the answer. Left out of the
//! question ([`left`]), it could only have helped: a yes stands and a no is unknown. A
//! [`Skip`] is a payment that is not asked about at all.

use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};

use super::{Ctx, FrameKind, FrameRef, GameStore, StepError, activate, cast};
use crate::judge::{Answer, How, OBJS, OWN, Plan, Question, Take, USES, Use, Yield, judge};

/// What a question leaves out that could only help to pay ([`Asked::left`], a bit each).
pub mod left {
    /// A mana ability that costs mana (CR 605.3a, 602.2b).
    pub const COSTS_MANA: u8 = 1;
    /// A "tapped for mana" trigger (CR 106.12a).
    pub const TRIGGER: u8 = 2;
    /// A mana ability with another cost the judge does not hold.
    pub const LEG: u8 = 4;
    /// A mana ability whose mana is not read (counted, or a condition's).
    pub const AMOUNT: u8 = 8;
}

/// Why a payment is not asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    /// The play's own cost has a part of this kind.
    Leg(u8),
    /// A cast that convoke, improvise or delve helps to pay.
    Helped,
    /// A cast with a spliced card (CR 702.47a).
    Spliced,
    /// A mana ability in use has a condition the payment could change (CR 602.5b).
    Condition,
    /// A replacement could change the mana (CR 106.12b).
    Replaced,
    /// The payment of a mana ability, or of a cost an instruction makes.
    Frame,
    /// More objects or abilities than a question holds.
    Room,
    /// A view did not fit.
    Stall,
}

impl From<StepError> for Skip {
    fn from(_: StepError) -> Self {
        Self::Stall
    }
}

/// A question with the arrays it borrows, and the slots of its objects.
#[derive(Clone, Copy, Debug)]
pub struct Asked {
    q: Question<'static>,
    uses: [Use; USES],
    n: usize,
    own: [Take; OWN],
    m: usize,
    objs: [u16; OBJS],
    k: usize,
    /// What the question leaves out ([`left`]).
    pub left: u8,
    /// A mana ability in it has a condition, or one is left out for its condition.
    pub(super) conditions: (bool, bool),
}

impl Asked {
    /// Nothing asked yet.
    fn new() -> Self {
        let q = Question {
            pool: [0; gx_state::event::mana::CELLS],
            life: 0,
            total: [0; 8],
            admit: 0,
            uses: &[],
            own: &[],
            tapped: 0,
            gone: 0,
            yard: 0,
            delve: 0,
            fed: false,
            more: false,
        };
        Self {
            q,
            uses: [Use::default(); USES],
            n: 0,
            own: [Take::default(); OWN],
            m: 0,
            objs: [0; OBJS],
            k: 0,
            left: 0,
            conditions: (false, false),
        }
    }

    /// The question.
    pub fn question(&self) -> Question<'_> {
        Question {
            uses: self.uses.get(..self.n).unwrap_or(&[]),
            own: self.own.get(..self.m).unwrap_or(&[]),
            more: self.left != 0,
            ..self.q
        }
    }

    /// The slots of the question's objects, by their number in it.
    pub fn slots(&self) -> &[u16] {
        self.objs.get(..self.k).unwrap_or(&[])
    }

    /// The number of the object in `slot`, given now if it has none.
    pub(super) fn obj(&mut self, slot: u16) -> Result<u8, Skip> {
        if let Some(i) = self.slots().iter().position(|&s| s == slot) {
            return Ok(i as u8);
        }
        *self.objs.get_mut(self.k).ok_or(Skip::Room)? = slot;
        self.k += 1;
        Ok((self.k - 1) as u8)
    }

    pub(super) fn add_use(&mut self, u: Use) -> Result<(), Skip> {
        *self.uses.get_mut(self.n).ok_or(Skip::Room)? = u;
        self.n += 1;
        Ok(())
    }

    pub(super) fn add_own(&mut self, t: Take) -> Result<(), Skip> {
        if t.n != 0 {
            *self.own.get_mut(self.m).ok_or(Skip::Room)? = t;
            self.m += 1;
        }
        Ok(())
    }

    /// Takes `n` life off what is there for mana; more than there is leaves none.
    pub(super) fn owes_life(&mut self, n: u16) {
        self.q.life = self.q.life.saturating_sub(u32::from(n));
    }
}

/// What leg kind `k` does to the objects it takes; `None` for a kind that takes none, or takes
/// them in a way the judge does not hold.
pub(super) const fn how(k: u8) -> Option<How> {
    Some(match k {
        leg::TAP_UNTAPPED => How::Tap,
        leg::SACRIFICE
        | leg::SACRIFICE_OTHER
        | leg::SACRIFICE_OTHER_POWER
        | leg::DISCARD
        | spell_legs::SACRIFICE_POWER
        | spell_legs::SACRIFICE_TOUGHNESS
        | spell_legs::SACRIFICE_OTHER_TOUGHNESS
        | spell_legs::SACRIFICE_MANA_VALUE
        | spell_legs::SACRIFICE_OTHER_MANA_VALUE => How::Leave,
        leg::MOVE | leg::MOVE_EXILE | spell_legs::EXILE_FROM_HAND => How::Exile,
        spell_legs::EXILE_FROM_GRAVEYARD | spell_legs::RETURN_FROM_GRAVEYARD => How::Yard,
        _ => return None,
    })
}

/// Whether a leg of kind `k` is no payment: a limit or a reduction the caller has read.
pub(super) const fn passive(l: &Leg) -> bool {
    matches!(
        l.kind,
        leg::ONCE_PER_TURN
            | leg::INSTANT_ONLY
            | leg::REDUCE_EACH
            | leg::REDUCE_IF
            | leg::LOYALTY_ADD
            | leg::LOYALTY_REMOVE
            | leg::ADD_COUNTERS_SELF
            | leg::REMOVE_COUNTERS_SELF
            | spell_legs::ONCE_EVER
            | spell_legs::MAX_PER_TURN
            | spell_legs::RECORD_PAID
            // CR 107.3b: X of the mana part, 0 in a listing and in the locked total later.
            | leg::X_MANA
    ) || condition(l.kind)
}

/// Whether a leg of kind `k` is a condition on the activation, never paid (CR 602.5b).
pub(super) const fn condition(k: u8) -> bool {
    matches!(
        k,
        leg::REQUIRES_CONTROL
            | leg::REQUIRES_SAME_NAME
            | spell_legs::COULD_PRODUCE
            | spell_legs::REQUIRES_POWER_SUM
            | spell_legs::REQUIRES_POWERS
            | spell_legs::REQUIRES_YARD
            | spell_legs::REQUIRES_OPPONENT
    )
}

/// The payment frame `f` stands in, at its mana window, as a question. `to_come` is mana the seat
/// gets besides (the units an ability still asks for).
pub fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    to_come: Yield,
) -> Result<Asked, Skip> {
    let mut a = Asked::new();
    let seat = super::pay::payer(cx, f);
    begin(cx, seat, &mut a)?;
    a.q.total = cx.read_plan(usize::from(f.at)).saturating_pips();
    a.q.admit = super::admit::admit(cx, f)?;
    match f.kind {
        FrameKind::Cast => cast::question::window(cx, seat, f, &mut a)?,
        FrameKind::Activate => activate::question::window(cx, f, &mut a)?,
        _ => return Err(Skip::Frame),
    }
    // From an object nothing else names.
    if to_come.n != 0 {
        let obj = a.obj(u16::MAX)?;
        a.add_use(Use {
            obj,
            most: 1,
            add: to_come,
            ..Use::default()
        })?;
    }
    finish(cx, seat, &mut a)?;
    Ok(a)
}

/// The pool and the life of `seat`.
fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &mut Asked,
) -> Result<(), Skip> {
    cx.pull(gx_view::derive::ViewId::Chars)?;
    a.q.pool = crate::mana::pool(cx.g, seat);
    let life = cx.g.regions().seats.get(usize::from(seat));
    let life = life.map_or(0, |s| s.life).max(0);
    // CR 119.4, 119.8: a seat that cannot lose life pays none.
    if super::pay::can_pay_life(cx, seat, life.min(1)) {
        a.q.life = life as u32;
    }
    Ok(())
}

/// The mana abilities, and then the sets over all objects.
fn finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &mut Asked,
) -> Result<(), Skip> {
    activate::question::sources(cx, seat, a)?;
    a.sort();
    let r = cx.g.regions();
    let yard = zone::graveyard(usize::from(seat));
    let mut cards = 0u32;
    let objs = a.objs;
    for (i, &slot) in objs.iter().enumerate().take(a.k) {
        let Some(s) = r.slots.get(usize::from(slot)) else {
            continue;
        };
        let bit = 1u32 << i;
        if s.zone == yard {
            a.q.yard |= bit;
        }
        if s.status & status::TAPPED != 0 {
            a.q.tapped |= bit;
        }
        if s.status & (status::TOKEN | status::COPY) == 0 {
            cards |= bit;
        }
    }
    // What a cost could put into the graveyard.
    let dies = |t: &[Take]| {
        let t = t.iter().filter(|t| t.how == How::Leave && t.n != 0);
        t.fold(0, |m, t| m | t.from)
    };
    let own = dies(&a.own);
    let made = a.uses.iter().fold(0, |m, u| {
        m | dies(&u.takes) | u32::from(u.leaves) << (u.obj & 31)
    });
    a.q.fed = (made | own) & cards != 0;
    // CR 602.5b: a condition holds on for as long as nothing leaves its zone.
    let away = |t: &Take| t.n != 0 && t.how != How::Tap;
    let goes = a.uses.iter().any(|u| u.leaves || u.takes.iter().any(away));
    if goes || a.own.iter().any(away) {
        if a.conditions.0 {
            return Err(Skip::Condition);
        }
        if a.conditions.1 {
            a.left |= left::LEG;
        }
    }
    Ok(())
}

impl Asked {
    /// Puts the abilities of one object together.
    fn sort(&mut self) {
        let uses = self.uses.get_mut(..self.n).unwrap_or(&mut []);
        for i in 1..uses.len() {
            let mut j = i;
            while j > 0 && uses.get(j - 1).map(|u| u.obj) > uses.get(j).map(|u| u.obj) {
                uses.swap(j - 1, j);
                j -= 1;
            }
        }
    }

    /// Whether the payment can be finished with the mana word `w` in the pool besides.
    pub fn with(&self, w: u32, plan: &mut Plan) -> Answer {
        let mut a = *self;
        crate::mana::merge(&mut a.q.pool, w);
        // A pool with no cell for it (`mana::merge`) says nothing.
        if a.q.pool == self.q.pool {
            return Answer::Unknown(crate::judge::Why::Room);
        }
        judge(&a.question(), plan)
    }
}
