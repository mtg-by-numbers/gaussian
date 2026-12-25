//! A replacement that drops a convoke tap (CR 118.11, 702.51a): the cost is
//! still paid, so the pip leaves `PLAN` and the payment window closes, whether
//! the drop happens inline, after a CR 616.1 ordering choice, or at an optional
//! "you may" the payer applies (the suspended path through
//! `convoke::resumed`).
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, SORCERY};
use gx_core::control::cast::{self, convoke};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, step,
};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, Sink, class, class_of, code};
use gx_core::replace::DECLINE;
use gx_prog::casting::{Casting, flag};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::{ReplDef, class as rclass, filter as rfilter, flags as rflags, routine};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SONG: u16 = 2; // {3} convoke
const ONE_SONG: u16 = 3; // {1} convoke
const PALE: u16 = 4; // W 1/1 creature
const STILL: u16 = 5; // "if a creature you control would become tapped, it doesn't"
const MAYBE_STILL: u16 = 6; // the same, optional ("you may")
const TWO_SONG: u16 = 7; // {2}{W} convoke
const STILL_TOO: u16 = 8; // `STILL` printed on another card, so the two are ordered

const DUET: u16 = 9; // {W}{G} convoke
const PRIEST: u16 = 10; // W and G 1/1 creature, "{T}: Add {W}"
const DRUID: u16 = 11; // W and G 1/1 creature, "{T}: Add {G}"

const WHITE: [u32; 1] = [mana::word(mana::key(0, 0, mana::GENERIC), 1)];
const GREEN: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];

/// A mandatory `class::OTHER` `routine::DROP` replacement on a tap of an
/// object its controller controls (CR 614.1a, 614.6, 118.11).
const STILL_TAP: [ReplDef; 1] = [ReplDef {
    kind: gx_state::event::EventKind::Tap,
    zq: 0,
    qualifier: 0,
    class: rclass::OTHER,
    flags: 0,
    routine: routine::code(routine::DROP, 0),
    affected: rfilter::YOUR_OBJECT,
    source: rfilter::ANY,
}];

/// The same replacement, optional (CR 615.1 "you may"): the payer chooses
/// whether it applies, so the tap suspends in a `Replace` frame.
const MAYBE_STILL_TAP: [ReplDef; 1] = [ReplDef {
    flags: rflags::OPTIONAL,
    ..STILL_TAP[0]
}];

struct Book {
    ret: [Op; 2],
    add: [Op; 2],
    convoke_rec: [Casting; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self {
            ret,
            add,
            convoke_rec: [Casting {
                flags: flag::TAP_PAY,
                pips: [1, 1, 1, 1, 1, 0, 0, 1],
                per_types: CREATURE,
                ..Default::default()
            }],
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let cost: Pips = match card {
            SONG => [0, 0, 0, 0, 0, 0, 0, 3],
            ONE_SONG => [0, 0, 0, 0, 0, 0, 0, 1],
            TWO_SONG => [1, 0, 0, 0, 0, 0, 0, 2],
            DUET => [1, 0, 0, 0, 1, 0, 0, 0],
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let name = u32::from(card) + 1;
        match card {
            SONG | ONE_SONG | TWO_SONG | DUET => Face {
                types: SORCERY,
                name,
                ..Face::default()
            },
            PALE => Face {
                types: CREATURE,
                colours: 1 << 0,
                power: 1,
                toughness: 1,
                name,
                ..Face::default()
            },
            PRIEST | DRUID => Face {
                types: CREATURE,
                colours: 1 << 0 | 1 << 4,
                power: 1,
                toughness: 1,
                name,
                ..Face::default()
            },
            STILL | STILL_TOO | MAYBE_STILL => Face {
                types: ARTIFACT,
                name,
                ..Face::default()
            },
            _ => Face {
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }

    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }

    fn has_casting(&self) -> bool {
        true
    }

    fn casting(&self, card: u16, face: u8) -> &[Casting] {
        if face != 0 {
            return &[];
        }
        match card {
            SONG | ONE_SONG | TWO_SONG | DUET => &self.convoke_rec,
            _ => &[],
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        (face == 0).then(|| self.spell_of(card)).flatten()
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let consts = match (card, i) {
            (PRIEST, 0) => &WHITE,
            (DRUID, 0) => &GREEN,
            _ => return None,
        };
        let mut a = Ability::default();
        (a.tap, a.mana) = (true, mana_bit(false, true, false, false));
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.add, consts, 200 + card);
        Some(a)
    }

    fn has_repl_defs(&self) -> bool {
        true
    }

    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        match card {
            STILL | STILL_TOO => &STILL_TAP,
            MAYBE_STILL => &MAYBE_STILL_TAP,
            _ => &[],
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next_slot: u32,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next_slot: 300,
        };
        w.g.set_rng(&Xoshiro256::from_seed(1620));
        w.g.turn_plan.active = 0;
        w.g.turn_plan.cursor = gx_core::control::step::id::MAIN1;
        w.g.turn_plan.turn_no = 1;
        for s in w.g.seats.iter_mut() {
            s.life = 40;
        }
        w.g.header.seat_fields[0] = 4;
        w.g.header.seat_fields[2] = 0;
        w.g.header.seat_fields[3] = 0;
        w
    }

    fn enter_main1(&mut self) -> Decision {
        self.with_cx(|cx| gx_core::control::turn::enter(cx, gx_core::control::step::id::MAIN1))
            .unwrap();
        self.step_dec()
    }

    fn with_cx<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn put_at(&mut self, slot: u32, seat: u8, z: u8, card: u16) -> u16 {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.with_cx(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o.slot
    }

    fn add_card(&mut self, seat: u8, z: u8, card: u16) -> u16 {
        let slot = self.next_slot;
        self.next_slot += 1;
        self.put_at(slot, seat, z, card)
    }

    fn step_dec(&mut self) -> Decision {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let out = step::<J, (), St, StoreRng>(&mut *self.g, &mut *self.d, &mut (), &mut env)
            .expect("step");
        assert_eq!(armed.disarm(), 0, "step allocated");
        match out {
            Outcome::Decision(d) => d,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn list(&mut self, d: Decision) -> Vec<u32> {
        let mut buf = [0u32; 256];
        let (n, disorder) = self.with_cx(|cx| {
            let f = cx.frame(d.frame).expect("frame");
            let mut s = Sink::all(&mut buf);
            legal::enumerate(cx, f, d.kind, &mut s);
            (s.count() as usize, s.disorder())
        });
        assert_eq!(disorder, 0, "legal list broke canonical order");
        buf[..n].to_vec()
    }

    fn apply_code(&mut self, d: Decision, want: u32) {
        let list = self.list(d);
        let idx = list
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {list:#x?}"));
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut env,
            d.tag,
            idx as u16,
        )
        .expect("apply");
        assert_eq!(armed.disarm(), 0, "apply allocated");
    }

    fn add_mana(&mut self, seat: u8, ty: u8, n: u8) {
        let key = gx_state::event::mana::key(0, ty, gx_state::event::mana::GENERIC);
        self.with_cx(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(gx_state::event::EventKind::AddMana, b)
                .with_seat(seat)
                .with_c(gx_state::event::mana::word(key, n));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn cast_plan(&mut self, frame_at: u16) -> Pips {
        self.with_cx(|cx| {
            cx.read(
                usize::from(frame_at) + core::mem::offset_of!(CastFrame, plan),
                8,
            )
            .to_le_bytes()
        })
    }

    fn tapped(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].status & zone::status::TAPPED != 0
    }

    /// The `CHOOSE` codes carrying a convoke tap of `slot` for `pip`.
    fn convoke_codes(&mut self, d: Decision, _slot: u16, _pip: u8) -> bool {
        self.list(d).contains(&code(class::CHOOSE, convoke::OPEN))
    }

    fn convoke_one(&mut self, win: Decision, slot: u16, close: bool) {
        self.apply_code(win, code(class::CHOOSE, convoke::OPEN));
        let l = self.step_dec();
        self.apply_code(l, code(class::CHOOSE, OBJECT_BASE + u32::from(slot)));
        if close {
            let n = self.step_dec();
            self.apply_code(n, code(class::DONE, 0));
        }
    }
}

/// CR 118.11, 616.1: two sources of "if a creature you control would become
/// tapped, it doesn't" make a CR 616.1 ordering choice on the convoke tap.
/// Whichever is chosen, the tap is dropped and the cost is still paid, so the
/// pip leaves `PLAN` and the `{1}` spell is cast with no mana spent.
#[test]
fn a_suspended_convoke_tap_dropped_by_a_replacement_still_pays_the_pip() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let spell = w.add_card(0, zone::hand(0), ONE_SONG); // {1} convoke
    let pale = w.add_card(0, bf, PALE);
    let _still_a = w.add_card(0, bf, STILL);
    let _still_b = w.add_card(0, bf, STILL_TOO);

    let d = w.enter_main1();
    w.apply_code(d, code(class::CAST, cast::operand(spell, 0, 0)));
    let win = w.step_dec();
    assert_eq!(win.kind, DecisionKind::Choose);
    assert!(
        w.convoke_codes(win, pale, GENERIC as u8),
        "the untapped creature convokes the generic pip"
    );

    // The tap is proposed; two replacements apply, so `act` suspends into a
    // `Replace` frame instead of dropping the tap inline (CR 616.1).
    w.convoke_one(win, pale, false);
    assert!(
        !w.tapped(pale),
        "nothing is tapped while the choice is open"
    );
    let choice = w.step_dec();
    assert_eq!(choice.kind, DecisionKind::Choose, "the ordering choice");
    let entries: Vec<u32> = w
        .list(choice)
        .into_iter()
        .filter(|&c| class_of(c) == class::CHOOSE)
        .collect();
    assert_eq!(entries.len(), 2, "both replacements are candidates");
    w.apply_code(choice, entries[0]);

    // The drop paid the cost, so the window is over and the spell resolves.
    let after = w.step_dec();
    assert_ne!(
        after.kind,
        DecisionKind::Choose,
        "the window is still asking for the same pip: {:#x?}",
        w.list(after)
    );
    assert!(!w.tapped(pale), "the replacement dropped the tap");
    assert_eq!(
        w.g.slots[usize::from(spell)].zone,
        zone::stack(4),
        "the cast committed: the spell is on the stack, paid with no mana"
    );
}

/// CR 118.11: one source of the same replacement drops the tap with no choice
/// to make, so `act` reports it inline and `convoke::answer` pays the pip
/// there. The guard stands beside the test above, which fails until the
/// suspended path pays it too.
#[test]
fn a_convoke_tap_dropped_inline_still_pays_the_pip() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let spell = w.add_card(0, zone::hand(0), ONE_SONG); // {1} convoke
    let pale = w.add_card(0, bf, PALE);
    let _still = w.add_card(0, bf, STILL);

    let d = w.enter_main1();
    w.apply_code(d, code(class::CAST, cast::operand(spell, 0, 0)));
    let win = w.step_dec();
    assert!(w.convoke_codes(win, pale, GENERIC as u8));
    w.convoke_one(win, pale, false);

    let after = w.step_dec();
    assert_ne!(
        after.kind,
        DecisionKind::Choose,
        "the window kept asking for a pip the drop paid"
    );
    assert!(!w.tapped(pale), "the replacement dropped the tap");
    assert_eq!(
        w.g.slots[usize::from(spell)].zone,
        zone::stack(4),
        "the cast committed: the spell is on the stack, paid with no mana"
    );
}

/// #1397 item 2(b), #1620 (CR 118.11, 616.1): an optional tap replacement
/// suspends in a `Replace` frame; `PLAN` stays unchanged while the frame is
/// open, and the pip is paid whichever way the choice goes: an applied skip
/// leaves the permanent untapped yet still pays the cost (CR 118.11), and a
/// decline taps it and pays.
#[test]
fn an_optional_skip_suspends_and_pays_either_way() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let spell = w.add_card(0, zone::hand(0), TWO_SONG); // {2}{W} convoke
    let skipped = w.add_card(0, bf, PALE);
    let declined = w.add_card(0, bf, PALE);
    let _maybe = w.add_card(0, bf, MAYBE_STILL);
    w.add_mana(0, 5, 1);

    let d = w.enter_main1();
    w.apply_code(d, code(class::CAST, cast::operand(spell, 0, 0)));
    let win1 = w.step_dec();
    let cast_frame = win1.frame;
    assert_eq!(w.cast_plan(cast_frame)[0], 1);

    w.convoke_one(win1, skipped, true);
    let repl1 = w.step_dec();
    assert_eq!(
        w.with_cx(|cx| cx.frame(repl1.frame).map(|f| f.kind)),
        Some(FrameKind::Replace),
        "the optional tap replacement must suspend in a Replace frame"
    );
    assert_eq!(
        w.cast_plan(cast_frame)[0],
        1,
        "PLAN[W] must not decrement while the Replace frame is still open"
    );

    let apply_skip = w
        .list(repl1)
        .into_iter()
        .find(|&c| (c & u32::from(DECLINE)) == 0)
        .expect("apply-skip choice");
    w.apply_code(repl1, apply_skip);

    let win2 = w.step_dec();
    assert_eq!(win2.frame, cast_frame);
    assert!(
        !w.tapped(skipped),
        "a skipped tap leaves the permanent untapped"
    );
    assert_eq!(
        w.cast_plan(cast_frame)[0],
        0,
        "CR 118.11: a skipped tap still pays PLAN[W]"
    );

    // The declining half: the second creature's generic pip is paid only when
    // the replacement is declined and the tap happens.
    w.convoke_one(win2, declined, true);
    let repl2 = w.step_dec();
    assert_eq!(w.cast_plan(cast_frame)[7], 2);
    let decline_skip = w
        .list(repl2)
        .into_iter()
        .find(|&c| (c & u32::from(DECLINE)) != 0)
        .expect("decline-skip choice");
    w.apply_code(repl2, decline_skip);

    assert!(
        w.tapped(declined),
        "declining the skip replacement taps the permanent"
    );
    assert_eq!(
        w.cast_plan(cast_frame)[7],
        1,
        "a completed tap decrements PLAN[GENERIC]"
    );
    // The pool pays the last generic pip, so the window's DONE is offered or
    // the frame goes straight to pay.
    let win3 = w.step_dec();
    if w.list(win3).contains(&code(class::DONE, 0)) {
        w.apply_code(win3, code(class::DONE, 0));
    }
    assert_eq!(w.step_dec().kind, DecisionKind::Priority);
}

/// CR 601.2h, 614.6, 702.51a: which colour a creature's tap pays is settled before its controller
/// says whether an effect stops the tap. It is the colour that the pool does not pay: the mana that
/// the creature's own ability could still make, should it stay untapped, may never come.
#[test]
fn a_creature_whose_tap_may_be_stopped_is_not_counted_for_its_mana() {
    for (creature, held) in [(PRIEST, 0), (PRIEST, 4), (DRUID, 0), (DRUID, 4)] {
        let mut w = World::new();
        let bf = zone::battlefield(4);
        let spell = w.add_card(0, zone::hand(0), DUET); // {W}{G} convoke
        let one = w.add_card(0, bf, creature);
        let _maybe = w.add_card(0, bf, MAYBE_STILL);
        w.add_mana(0, held, 1);

        let d = w.enter_main1();
        w.apply_code(d, code(class::CAST, cast::operand(spell, 0, 0)));
        let win = w.step_dec();
        w.convoke_one(win, one, false);
        let stop = w.step_dec();
        let list = w.list(stop);
        let taps = list.iter().find(|&&c| c & u32::from(DECLINE) != 0);
        w.apply_code(stop, *taps.expect("the tap may go on"));
        let mut after = w.step_dec();
        if w.list(after).contains(&code(class::DONE, 0)) {
            w.apply_code(after, code(class::DONE, 0));
            after = w.step_dec();
        }
        let case = (creature, held);
        assert!(w.tapped(one), "{case:?}");
        let zone = w.g.slots[usize::from(spell)].zone;
        assert_eq!(zone, zone::stack(4), "{case:?}: {after:?}");
        assert_eq!(after.kind, DecisionKind::Priority, "{case:?}");
    }
}
