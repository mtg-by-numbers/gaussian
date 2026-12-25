//! Combat in the engine's half of `payment_window_search`: a game that stands at a declaration, and
//! its list, which leaves the game as it is.

use gx_core::control::{Ctx, DecisionKind, Env, StoreRng};
use gx_core::legal::{self, operand::Action};
use gx_log::log::FullRing;
use gx_prog::filter::{Atom, Filter, atom, cmp, sig, status};
use gx_prog::op::spec::chars_field;
use gx_prog::spell::{Leg, leg};
use gx_state::event::emit::open_mark;
use gx_state::event::{EmitStore, Event, EventKind, facet, mana};
use gx_state::journal::{Full, FullLog, NoJournal};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_prog::count::{COUNT_UNTAPPED, REL_YOU};
use gx_view::ce::part::{Filter as PartFilter, Op as PartOp, Part, Rel, Static, layer};

use super::super::{CARDS, Mode, Start, ty};
use super::{FIRST, Payment, Spot, St, TOLL};

static WHILE_UNTAPPED: [Static; 1] = [Static {
    routine: TOLL,
    parts: 0,
    zones: 0,
}];

/// The card of [`CARDS`] called `name`.
const fn called(name: &str) -> u16 {
    let mut i = 0;
    while i < CARDS.len() {
        let (a, b) = (CARDS[i].name.as_bytes(), name.as_bytes());
        let (mut k, mut same) = (0, a.len() == b.len());
        while same && k < a.len() {
            same = a[k] == b[k];
            k += 1;
        }
        if same {
            return FIRST + i as u16;
        }
        i += 1;
    }
    panic!("no such card")
}
/// "As long as this is untapped, creatures you control get +3/+0."
const WARDEN: u16 = called("WARDEN");
/// "As long as you control no untapped land, creatures you control get +3/+0."
pub(super) const ECHO: u16 = called("ECHO");
/// 5/1: "This gets -1/-0 for each untapped creature you control."
pub(super) const SWARM: u16 = called("SWARM");
const LORD: u16 = 98;
const MANY: u16 = 97;
static MANIES: [Static; 1] = [Static {
    routine: MANY,
    parts: 1,
    zones: 0,
}];
static LORDS: [Static; 1] = [Static {
    routine: LORD,
    parts: 1,
    zones: 0,
}];

/// The static abilities of `c`; the [`TOLL`] has one when it `reads` whether it is tapped.
pub(super) fn statics(c: u16, reads: bool) -> &'static [Static] {
    match c {
        TOLL if reads => &WHILE_UNTAPPED,
        WARDEN | ECHO => &LORDS,
        SWARM => &MANIES,
        _ => &[],
    }
}

/// What [`LORDS`] and [`MANIES`] do.
pub(super) fn part(r: u16, i: u8) -> Option<Part> {
    if r == MANY && i == 0 {
        let filter = PartFilter {
            self_only: true,
            ..PartFilter::default()
        };
        return Some(Part {
            ext: 0,
            layer: layer::L7C,
            op: PartOp::ModPtCount,
            arg: u64::from(ty::CREATURE) | REL_YOU | COUNT_UNTAPPED,
            p: -1,
            t: 0,
            from_regs: false,
            cda: false,
            filter,
        });
    }
    (r == LORD && i == 0).then_some(Part {
        ext: 0,
        layer: layer::L7C,
        op: PartOp::ModPt,
        arg: 0,
        p: 3,
        t: 0,
        from_regs: false,
        cda: false,
        filter: PartFilter {
            types_any: ty::CREATURE,
            ctl: Rel::You,
            ..PartFilter::default()
        },
    })
}

/// What is untapped.
pub(super) static UNTAPPED: Filter = {
    let mut f = Filter::ANY;
    f.clauses[0].mask = 1 << (sig::STATUS + status::TAPPED);
    (f.n, f.self_reads) = (1, facet::TAPPED);
    f
};
/// "Activate only if you control a creature with power 4 or greater."
pub(super) static BIG: [Leg; 1] = {
    let mut l = super::of(leg::REQUIRES_CONTROL, 1, ty::CREATURE);
    l.filter.atoms[0] = Atom {
        kind: atom::POWER,
        cmp: cmp::GE,
        value: 4,
        clauses: 1,
    };
    (l.filter.atoms_n, l.filter.chars_reads) = (1, chars_field::CHARS_PT);
    [l]
};

impl Payment {
    /// The position in which the seat may attack with `cards`, and the seat after it has a
    /// [`TOLL`]; with `reads` something on the board reads what is tapped.
    pub fn attack(cards: &[usize], start: &Start, reads: bool) -> (Self, Spot) {
        let (mut me, mut at) = Self::taxed_game(cards, start, (false, reads));
        while at.asked.kind != DecisionKind::DeclareAttackers {
            let pass = me
                .list(&mut at)
                .iter()
                .position(|&c| matches!(legal::operand::decode(c), Action::Pass));
            assert!(pass.is_some(), "{:?}", at.asked);
            at = me.answer(&at, pass.unwrap());
        }
        (me, at)
    }

    /// The position in which the seat may block, with `cards`, a creature that costs
    /// [`super::super::attack::TOLL`] to block, and whether it is asked for blocks at all: if not,
    /// the position in which that creature may attack.
    pub fn block(cards: &[usize], start: &Start) -> (Self, Spot, bool) {
        use legal::operand::{Ref, decode};
        let (mut me, mut at) = Self::taxed_game(cards, start, (true, false));
        let (seat, raider) = (Ref::Seat(me.seat), me.taxed());
        let mut before: Option<Spot> = None;
        while at.asked.kind != DecisionKind::DeclareBlockers {
            let list = me.list(&mut at);
            let find = |f: &dyn Fn(Action) -> bool| list.iter().position(|&c| f(decode(c)));
            let hits = find(&|a| matches!(a, Action::Attack { target, .. } if target == seat));
            let attacks = at.asked.kind == DecisionKind::DeclareAttackers;
            let raid = hits.filter(|_| attacks && at.asked.seat == raider);
            if let Some(b) = before.take_if(|_| attacks && (raid.is_some() || at.asked.seat != raider)) {
                return (me, b, false);
            }
            if raid.is_some() {
                before = Some(at.clone());
            }
            // Else the first answer: what is discarded as the turn ends.
            let on = || find(&|a| matches!(a, Action::Pass | Action::Done));
            at = me.answer(&at, raid.or_else(on).unwrap_or(0));
        }
        assert_eq!(Ref::Seat(at.asked.seat), seat);
        (me, at, true)
    }

    /// A game with `cards`, and a [`TOLL`] of the seat after.
    fn taxed_game(cards: &[usize], start: &Start, (raid, reads): (bool, bool)) -> (Self, Spot) {
        let (mut me, mut at) = Self::new(cards, (0, 0, 0, 0), Mode::Plain, start);
        (me.book.toll, me.book.raid, me.book.reads) = (true, raid, reads);
        let taxed = me.taxed();
        me.with(&mut at, |cx| {
            let (b, to) = (
                cx.batch().unwrap(),
                pack_dest(zone::battlefield(4), Pos::Bottom),
            );
            let ev = Event::zone_move(b, 350, to, Cause::Create)
                .with_b(u32::from(TOLL) | u32::from(taxed) << 24);
            let slot = cx.emit_with(&ev, &[]).unwrap().slot;
            cx.g.slots[usize::from(slot)].set_controller(taxed);
        });
        (me, at)
    }

    /// The seat with the [`TOLL`].
    pub fn taxed(&self) -> u8 {
        (self.seat + 1) % 4
    }

    /// The codes of the answers listed at `at`. Listing them is no part of the game: the store,
    /// with its generator, its batch numbers and its undo marks, and the `Full` log, its length and
    /// its hash, are the same afterwards.
    pub fn list_apart(&mut self, at: &mut Spot) -> Vec<u32> {
        let (f, k) = (at.asked.frame, at.asked.kind);
        let (before, mut ring) = (at.g.clone(), FullRing::new());
        ring.append(&Event::new(EventKind::AddMana, 0));
        let start = (ring.len(), ring.hash());
        let (mut src, g, d) = (StoreRng, &mut *at.g, &mut *at.d);
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let log: &mut dyn FullLog = &mut ring;
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(g, d, log, &mut env);
        let f = cx.frame(f).unwrap();
        let n = legal::fill(&mut cx, f, k);
        let list = (0..n)
            .map(|i| legal::nth(&mut cx, f, k, i).unwrap())
            .collect();
        assert!(*at.g == *before, "a listing changed the game");
        assert_eq!((ring.len(), ring.hash()), start, "a listing is in the log");
        list
    }

    /// What is listed at `at` when the undo buffer has `room` bytes left, or, with `None`, no mark
    /// is left to open. The game is the same afterwards.
    pub fn list_cramped(&mut self, at: &Spot, room: Option<usize>) -> Vec<u32> {
        let (mut at, seat) = (at.clone(), self.seat);
        let (f, k) = (at.asked.frame, at.asked.kind);
        let mut before = at.g.clone();
        let list = self.with(&mut at, |cx| {
            if let Some(room) = room {
                let ev = Event::new(EventKind::AddMana, 0).with_seat(seat);
                let mut on = true;
                while on {
                    let add = ev.with_c(mana::word(mana::key(0, 3, 0), 1));
                    let undo = Event::new(EventKind::EmptyPool, 0).with_seat(seat);
                    on = cx.emit_with(&add, &[]).is_ok() && cx.emit_with(&undo, &[]).is_ok();
                }
                let head = cx.g.regions().mb.head();
                cx.g.regions().mb.truncate_to(head - room);
            } else {
                while open_mark::<NoJournal, (), St>(cx.g, cx.log).is_ok() {}
            }
            (*before).clone_from(cx.g);
            let f = cx.frame(f).unwrap();
            let n = legal::fill(cx, f, k);
            (0..n).map(|i| legal::nth(cx, f, k, i).unwrap()).collect()
        });
        assert!(*at.g == *before, "a listing with {room:?} changed the game");
        list
    }
}
