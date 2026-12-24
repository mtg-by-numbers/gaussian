//! Convoke and improvise engine invariants (CR 702.51a, 702.51b, 702.126a):
//!
//! (a) a spell with no `TAP_PAY` record never lists a convoke code;
//! (b) `cast::resume` (which delegates to `pay::answer`) refuses codes for
//!     tapped, opponent, phased-out, wrong-colour, wrong-type, zero-pip, or
//!     no-record casts;
//! (c) abandoning the payment window rolls every convoke tap back;
//! (d) dual-use mana creatures are not double-counted when ready and still
//!     convoke when summoning sick;
//! (e) improvise never pays `{C}` pips;
//! (f) window codes stay in canonical ascending order (`disorder == 0`) even
//!     when battlefield slots are out of slot order, and round-trip through
//!     `convoke::decode`.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, SORCERY};
use gx_core::control::cast::{self, convoke, delve};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, step,
};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, Sink, class, class_of, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing, mana_bit};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const HYMN: u16 = 2; // {2}{W} convoke
const PLAIN_SPELL: u16 = 3; // {1}{W} no convoke
const GEAR: u16 = 4; // {1}{U} improvise
const VOID_GEAR: u16 = 5; // {C}{1} improvise
const GREEN_HYMN: u16 = 6; // {1}{G} convoke
const SMALL_GREEN: u16 = 7; // {G} convoke
const PALE: u16 = 8; // W creature
const MOSS: u16 = 9; // G creature
const IDOL: u16 = 10; // colourless artifact
const STONE: u16 = 11; // {T}: add {W} (mana ability to open window)
const DORK: u16 = 12; // G creature, {T}: add {G}
const DELVE_2W: u16 = 13; // {2}{W} delve
const DELVE_1C: u16 = 14; // {1}{C} delve
const DELVE_FB: u16 = 15; // {1}{W} delve + flashback {1}{W}
const BOTH_2W: u16 = 16; // {2}{W} convoke + delve
const W_TWICE: u16 = 17; // W creature, {T}: add {W}{W}

const STONE_W: u16 = 40;
const DORK_G: u16 = 41;
const TWICE_W: u16 = 42;

const ADD_W: u32 = mana::word(mana::key(0, 0, mana::GENERIC), 1);
const ADD_G: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const K_W: [u32; 1] = [ADD_W];
const K_G: [u32; 1] = [ADD_G];
const K_WW: [u32; 1] = [mana::word(mana::key(0, 0, mana::GENERIC), 2)];

struct Book {
    ret: [Op; 2],
    add: [Op; 3],
    convoke_rec: [Casting; 1],
    improvise_rec: [Casting; 1],
    delve_rec: [Casting; 1],
    fb_delve: [Casting; 2],
    both_rec: [Casting; 2],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let cv = Casting {
            flags: flag::TAP_PAY,
            pips: [1, 1, 1, 1, 1, 0, 0, 1],
            per_types: CREATURE,
            ..Default::default()
        };
        let dlv = Casting {
            flags: flag::DELVE,
            pips: [0, 0, 0, 0, 0, 0, 0, 1],
            ..Default::default()
        };
        let fb = Casting {
            flags: flag::FLASHBACK,
            pips: [1, 0, 0, 0, 0, 0, 0, 1],
            ..Default::default()
        };
        Self {
            ret,
            add,
            convoke_rec: [cv],
            improvise_rec: [Casting {
                flags: flag::TAP_PAY,
                pips: [0, 0, 0, 0, 0, 0, 0, 1],
                per_types: ARTIFACT,
                ..Default::default()
            }],
            delve_rec: [dlv],
            fb_delve: [fb, dlv],
            both_rec: [cv, dlv],
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let cost: Pips = match card {
            HYMN | DELVE_2W | BOTH_2W => [1, 0, 0, 0, 0, 0, 0, 2],
            PLAIN_SPELL | DELVE_FB => [1, 0, 0, 0, 0, 0, 0, 1],
            GEAR => [0, 1, 0, 0, 0, 0, 0, 1],
            VOID_GEAR | DELVE_1C => [0, 0, 0, 0, 0, 1, 0, 1],
            GREEN_HYMN => [0, 0, 0, 0, 1, 0, 0, 1],
            SMALL_GREEN => [0, 0, 0, 0, 1, 0, 0, 0],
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

    fn mana_ability(&self, consts: &'static [u32], routine: u16) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let name = u32::from(card) + 1;
        match card {
            HYMN | PLAIN_SPELL | GEAR | VOID_GEAR | GREEN_HYMN | SMALL_GREEN | DELVE_2W
            | DELVE_1C | DELVE_FB | BOTH_2W => Face {
                types: SORCERY,
                name,
                ..Face::default()
            },
            PALE | W_TWICE => Face {
                types: CREATURE,
                colours: 1 << 0,
                power: 1,
                toughness: 1,
                name,
                ..Face::default()
            },
            MOSS | DORK => Face {
                types: CREATURE,
                colours: 1 << 4,
                power: 1,
                toughness: 1,
                name,
                ..Face::default()
            },
            IDOL | STONE => Face {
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
            HYMN | GREEN_HYMN | SMALL_GREEN => &self.convoke_rec,
            GEAR | VOID_GEAR => &self.improvise_rec,
            DELVE_2W | DELVE_1C => &self.delve_rec,
            DELVE_FB => &self.fb_delve,
            BOTH_2W => &self.both_rec,
            _ => &[],
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        (face == 0).then(|| self.spell_of(card)).flatten()
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        if face != 0 || i != 0 {
            return None;
        }
        match card {
            STONE => Some(self.mana_ability(&K_W, STONE_W)),
            DORK => Some(self.mana_ability(&K_G, DORK_G)),
            W_TWICE => Some(self.mana_ability(&K_WW, TWICE_W)),
            _ => None,
        }
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            STONE_W => Some(self.mana_ability(&K_W, STONE_W)),
            DORK_G => Some(self.mana_ability(&K_G, DORK_G)),
            TWICE_W => Some(self.mana_ability(&K_WW, TWICE_W)),
            _ => None,
        }
    }
}

#[path = "convoke/stuck.rs"]
mod stuck;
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
        w.g.set_rng(&Xoshiro256::from_seed(914));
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
        let o: ObjRef = self.with_cx(|cx| {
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

    fn add_mana(&mut self, seat: u8, ty: u8, n: u8) {
        let key = mana::key(0, ty, mana::GENERIC);
        self.with_cx(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n));
            cx.emit_with(&ev, &[]).unwrap();
        });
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

    fn pay_answer_raw(&mut self, d: Decision, action: u32) -> Result<(), StepError> {
        let armed = gx_alloc::check::arm();
        let r = self.with_cx(|cx| {
            let f = cx.frame(d.frame).expect("frame");
            cast::resume(cx, f, d, action)
        });
        assert_eq!(armed.disarm(), 0, "pay::answer allocated");
        r
    }

    fn castable(&mut self, seat: u8, slot: u16) -> bool {
        let armed = gx_alloc::check::arm();
        let ok = self
            .with_cx(|cx| cast::castable(cx, seat, slot))
            .expect("castable");
        assert_eq!(armed.disarm(), 0, "castable allocated");
        ok
    }

    fn tapped(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].status & status::TAPPED != 0
    }

    /// Taps `slot` outside the rules.
    fn tap_by_hand(&mut self, slot: u16) {
        self.g.slots[usize::from(slot)].status |= status::TAPPED;
        gx_state::event::EmitDerived::regions(&mut *self.d).bump(gx_state::event::facet::TAPPED);
    }
}

/// (a) A spell with no `TAP_PAY` record never lists a convoke `CHOOSE` code in
/// the mana window, and `pay::answer` refuses any convoke code for it.
#[test]
fn no_record_spell_never_lists_or_accepts_convoke() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let spell = w.add_card(0, zone::hand(0), PLAIN_SPELL);
    let _pale = w.add_card(0, bf, PALE);
    let _stone = w.add_card(0, bf, STONE);
    w.add_mana(0, 5, 1); // {C} in pool; STONE provides {W} to pay {1}{W}

    let d = w.enter_main1();
    w.apply_code(d, code(class::CAST, cast::operand(spell, 0, 0)));
    let win = w.step_dec();
    assert_eq!(win.kind, DecisionKind::Choose);
    let codes = w.list(win);
    assert!(
        codes.iter().all(|&c| class_of(c) != class::CHOOSE),
        "plain spell listed convoke codes: {codes:#x?}"
    );
    let bad = code(class::CHOOSE, convoke::OPEN);
    assert_eq!(w.pay_answer_raw(win, bad), Err(StepError::OutOfRange));
}

#[test]
fn convoke_is_one_pick_list_not_a_choice_per_creature() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hymn = w.add_card(0, zone::hand(0), HYMN);
    // Insert a higher slot before a lower slot on the battlefield to test canonical ordering.
    let moss = w.put_at(350, 0, bf, MOSS);
    let pale = w.put_at(310, 0, bf, PALE);
    let pale2 = w.put_at(330, 0, bf, PALE);
    let tapped = w.add_card(0, bf, PALE);
    let phased = w.add_card(0, bf, PALE);
    let opp = w.add_card(1, bf, PALE);
    let idol = w.add_card(0, bf, IDOL);
    w.g.slots[usize::from(tapped)].status |= status::TAPPED;
    w.g.slots[usize::from(phased)].status |= status::PHASED_OUT;
    // Pool {C} alone cannot pay {2}{W}; convoke opens the window.
    w.add_mana(0, 5, 1);

    let d = w.enter_main1();
    w.apply_code(d, code(class::CAST, cast::operand(hymn, 0, 0)));
    let win = w.step_dec();
    assert_eq!(w.chooses(win), [CV_OPEN]);
    let enc = code(class::CHOOSE, convoke::encode(pale, 0));
    assert_eq!(w.pay_answer_raw(win, enc), Err(StepError::OutOfRange));
    let list = w.step_with(win, CV_OPEN);
    assert_eq!(w.list(list), [pick(pale), pick(pale2), pick(moss)]);
    for bad in [pick(tapped), pick(phased), pick(opp), pick(idol)] {
        assert_eq!(w.choose_raw(list, bad), Err(StepError::OutOfRange));
    }
    let l2 = w.step_with(list, pick(pale));
    assert!(!w.tapped(pale) && !w.list(l2).contains(&pick(pale)));
    let l3 = w.step_with(l2, pick(moss));
    assert!(!w.tapped(pale) && !w.tapped(moss));
    let win = w.step_with(l3, code(class::DONE, 0));
    assert!(w.tapped(pale) && w.tapped(moss) && !w.tapped(pale2));
    assert_eq!(w.cast_plan(win.frame), [0, 0, 0, 0, 0, 0, 0, 1]);
}

/// A convoke list opened from the window takes a pick before it closes: with
/// none, closing changes nothing and poses the same window, whose only action
/// is the list again, so a seat that always closed would loop in the cast's
/// one open mark until the undo buffer is full (CR 601.2g, 601.2h).
#[test]
fn convoke_list_needs_a_pick_before_it_closes() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hymn = w.add_card(0, zone::hand(0), HYMN);
    let pale = w.put_at(310, 0, bf, PALE);
    let moss = w.put_at(350, 0, bf, MOSS);
    w.add_mana(0, 5, 1);

    let d = w.enter_main1();
    w.apply_code(d, code(class::CAST, cast::operand(hymn, 0, 0)));
    let win = w.step_dec();
    assert_eq!(w.chooses(win), [CV_OPEN]);
    let list = w.step_with(win, CV_OPEN);
    assert_eq!(w.list(list), [pick(pale), pick(moss)]);
    assert_eq!(
        w.choose_raw(list, code(class::DONE, 0)),
        Err(StepError::OutOfRange)
    );
    let l2 = w.step_with(list, pick(pale));
    assert!(w.list(l2).contains(&code(class::DONE, 0)));
}

#[test]
fn convoke_assigns_picks_to_coloured_pips_first() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let sp = w.add_card(0, zone::hand(0), GREEN_HYMN);
    let (m, p1, p2) = (
        w.add_card(0, bf, MOSS),
        w.add_card(0, bf, PALE),
        w.add_card(0, bf, PALE),
    );
    let d = w.enter_main1();
    let win = w.step_with(d, code(class::CAST, cast::operand(sp, 0, 0)));
    let l1 = w.step_with(win, CV_OPEN);
    let l2 = w.step_with(l1, pick(p1));
    assert!(!w.list(l2).contains(&pick(p2)) && w.list(l2).contains(&pick(m)));
    assert_eq!(w.choose_raw(l2, pick(p2)), Err(StepError::OutOfRange));
    assert_eq!(w.step_with(l2, pick(m)).kind, DecisionKind::Priority);
    assert!(w.tapped(m) && w.tapped(p1) && !w.tapped(p2));
    assert_eq!(w.g.slots[usize::from(sp)].zone, zone::stack(4));
}

/// (c) Abandoning the payment window rolls back every tap made by convoke
/// (CR 601.2h, 734.1).
#[test]
fn abandon_rolls_back_convoke_taps() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hymn = w.add_card(0, zone::hand(0), HYMN); // {2}{W} convoke
    let pale = w.add_card(0, bf, W_TWICE);
    w.g.slots[usize::from(pale)].status &= !status::SICK;
    let moss = w.add_card(0, bf, MOSS);
    let other = w.add_card(0, bf, PALE);

    let d = w.enter_main1();
    assert!(w.castable(0, hymn));
    w.apply_code(d, code(class::CAST, cast::operand(hymn, 0, 0)));

    let win1 = w.step_dec();
    assert!(!w.tapped(other));
    let l1 = w.step_with(win1, CV_OPEN);
    let l2 = w.step_with(l1, pick(other));
    // By hand, since no listed answer loses the payment: now nothing pays the rest.
    w.tap_by_hand(pale);
    let win2 = w.step_with(l2, code(class::DONE, 0));
    assert!(w.tapped(other), "convoke tapped it before abandon");

    let codes = w.list(win2);
    let abandon = code(class::DONE, cast::ABANDON);
    assert!(codes.contains(&abandon), "expected ABANDON in {codes:#x?}");
    w.apply_code(win2, abandon);

    let after = w.step_dec();
    assert_eq!(after.kind, DecisionKind::Priority);
    assert!(!w.tapped(other), "abandon must roll back the convoke tap");
    assert!(!w.tapped(moss));
    assert_eq!(
        w.g.slots[usize::from(hymn)].zone,
        zone::hand(0),
        "abandoned spell returns to hand"
    );
}

/// (d) A ready mana creature `{T}: Add {G}` is not double-counted by convoke
/// affordability, while a summoning-sick one still makes convoke castable.
#[test]
fn dual_use_mana_creature_not_double_counted_and_sick_still_convokes() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let big = w.add_card(0, zone::hand(0), GREEN_HYMN); // {1}{G} convoke
    let small = w.add_card(0, zone::hand(0), SMALL_GREEN); // {G} convoke
    let dork = w.add_card(0, bf, DORK);
    w.g.slots[usize::from(dork)].status &= !status::SICK;
    let _ = w.enter_main1();
    assert!(w.castable(0, small), "1 dork pays {{G}}");
    assert!(
        !w.castable(0, big),
        "1 dork must not pay {{1}}{{G}} by both mana and convoke"
    );

    w.g.slots[usize::from(dork)].status |= status::SICK;
    gx_state::event::EmitDerived::regions(&mut *w.d).bump(gx_state::event::facet::CONTROL_SINCE);
    assert!(w.castable(0, small), "sick dork still convokes {{G}}");
    assert!(!w.castable(0, big));
}

/// (e) Improvise pays generic pips only, never `{C}` pips (CR 702.126a).
#[test]
fn improvise_is_one_pick_list_of_artifacts() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let void_gear = w.add_card(0, zone::hand(0), VOID_GEAR); // {C}{1} improvise
    let idol1 = w.add_card(0, bf, IDOL);
    let idol2 = w.add_card(0, bf, IDOL);
    let pale = w.add_card(0, bf, PALE);
    w.g.turn_plan.cursor = gx_core::control::step::id::MAIN1;
    assert!(
        !w.castable(0, void_gear),
        "two artifacts must not pay {{C}}{{1}} with improvise"
    );

    w.add_mana(0, 5, 1);
    assert!(w.castable(0, void_gear));
    let d = w.enter_main1();
    w.apply_code(d, code(class::CAST, cast::operand(void_gear, 0, 0)));
    let win = w.step_dec();
    assert_eq!(w.chooses(win), [CV_OPEN]);
    let list = w.step_with(win, CV_OPEN);
    assert_eq!(w.list(list), [pick(idol1), pick(idol2)]);
    assert_eq!(w.choose_raw(list, pick(pale)), Err(StepError::OutOfRange));
    assert_eq!(w.step_with(list, pick(idol1)).kind, DecisionKind::Priority);
    assert!(w.tapped(idol1) && !w.tapped(idol2));
}

/// The window's delve action, `CHOOSE | delve::OPEN`.
const OPEN: u32 = code(class::CHOOSE, delve::OPEN);
const CV_OPEN: u32 = code(class::CHOOSE, convoke::OPEN);

/// A pick of graveyard card `slot` in delve's pick list.
fn pick(slot: u16) -> u32 {
    code(class::CHOOSE, OBJECT_BASE + u32::from(slot))
}

impl World {
    fn step_with(&mut self, d: Decision, c: u32) -> Decision {
        self.apply_code(d, c);
        self.step_dec()
    }

    fn chooses(&mut self, d: Decision) -> Vec<u32> {
        self.list(d)
            .into_iter()
            .filter(|&c| class_of(c) == class::CHOOSE)
            .collect()
    }

    fn cast_plan(&mut self, frame_at: u16) -> Pips {
        let off = core::mem::offset_of!(gx_state::store::d05_cast_resolve::CastFrame, plan);
        self.with_cx(|cx| cx.read(usize::from(frame_at) + off, 8).to_le_bytes())
    }

    fn frame_kind(&mut self, d: Decision) -> FrameKind {
        self.with_cx(|cx| cx.frame(d.frame).expect("frame").kind)
    }

    fn choose_raw(&mut self, d: Decision, action: u32) -> Result<(), StepError> {
        let armed = gx_alloc::check::arm();
        let r = self.with_cx(|cx| {
            let f = cx.frame(d.frame).expect("frame");
            gx_core::control::choose::resume(cx, f, d, action)
        });
        assert_eq!(armed.disarm(), 0, "choose::resume allocated");
        r
    }
}

/// (g) Delve is one pick list, never one choice per card (CR 702.66a): with
/// three graveyard cards the mana window lists one delve action, and answering
/// it poses one `Choose` frame whose candidates are the caster's own non-token
/// graveyard cards, capped at the generic part. Picks change nothing until the
/// list closes; then the picked cards are exiled together, each paying `{1}`.
#[test]
fn delve_is_one_pick_list_not_a_choice_per_card() {
    let mut w = World::new();
    let spell = w.add_card(0, zone::hand(0), DELVE_2W);
    let g1 = w.add_card(0, zone::graveyard(0), PALE);
    let g2 = w.add_card(0, zone::graveyard(0), PALE);
    let g3 = w.add_card(0, zone::graveyard(0), PALE);
    let tok = w.add_card(0, zone::graveyard(0), PALE);
    w.g.slots[usize::from(tok)].status |= status::TOKEN;
    let opp = w.add_card(1, zone::graveyard(1), PALE);
    let hand = w.add_card(0, zone::hand(0), PALE);
    let _stone = w.add_card(0, zone::battlefield(4), STONE);

    let prio = w.enter_main1();
    assert!(w.castable(0, spell));
    w.apply_code(prio, code(class::CAST, cast::operand(spell, 0, 0)));
    let win = w.step_dec();
    assert_eq!(w.frame_kind(win), FrameKind::Cast);
    let chooses: Vec<u32> = w
        .list(win)
        .into_iter()
        .filter(|&c| class_of(c) == class::CHOOSE)
        .collect();
    assert_eq!(chooses, [OPEN], "the window poses delve per card");

    // A list opened from the window takes a pick before it closes: closing
    // with none changes nothing and poses the same window, so a seat that
    // always closed would never leave it (601.2g; the cast's one mark fills).
    w.apply_code(win, OPEN);
    let list = w.step_dec();
    assert_eq!(w.frame_kind(list), FrameKind::Choose);
    assert_eq!(w.list(list), [pick(g1), pick(g2), pick(g3)]);
    assert_eq!(
        w.choose_raw(list, code(class::DONE, 0)),
        Err(StepError::OutOfRange)
    );
    for bad in [pick(tok), pick(opp), pick(hand), pick(spell)] {
        assert_eq!(w.choose_raw(list, bad), Err(StepError::OutOfRange));
    }

    // A pick moves nothing; the second fills the generic part and the two
    // cards leave together.
    w.apply_code(list, pick(g1));
    let list = w.step_dec();
    assert_eq!(w.frame_kind(list), FrameKind::Choose);
    assert_eq!(w.g.slots[usize::from(g1)].zone, zone::graveyard(0));
    assert!(!w.list(list).contains(&pick(g1)));
    w.apply_code(list, pick(g2));
    let win = w.step_dec();
    assert_eq!(w.frame_kind(win), FrameKind::Cast);
    assert!(!w.list(win).contains(&OPEN), "no generic left to delve");
    assert_eq!(w.g.slots[usize::from(g1)].zone, zone::exile(4));
    assert_eq!(w.g.slots[usize::from(g2)].zone, zone::exile(4));
    assert_eq!(w.g.slots[usize::from(g3)].zone, zone::graveyard(0));
    assert_eq!(w.pay_answer_raw(win, OPEN), Err(StepError::OutOfRange));
}

#[test]
fn delve_rollback_plain_colourless_yard_self_and_convoke_order() {
    // Plain spell never offers or accepts delve.
    let mut w0 = World::new();
    let plain = w0.add_card(0, zone::hand(0), PLAIN_SPELL);
    let _g0 = w0.add_card(0, zone::graveyard(0), PALE);
    let _s0 = w0.add_card(0, zone::battlefield(4), STONE);
    w0.add_mana(0, 0, 1);
    let p0 = w0.enter_main1();
    w0.apply_code(p0, code(class::CAST, cast::operand(plain, 0, 0)));
    let win0 = w0.step_dec();
    assert!(!w0.list(win0).contains(&OPEN));
    assert_eq!(w0.pay_answer_raw(win0, OPEN), Err(StepError::OutOfRange));

    // {C} cannot be paid by delve.
    let mut wc = World::new();
    let c_spell = wc.add_card(0, zone::hand(0), DELVE_1C);
    let _gc1 = wc.add_card(0, zone::graveyard(0), PALE);
    let _gc2 = wc.add_card(0, zone::graveyard(0), PALE);
    let _ = wc.enter_main1();
    assert!(!wc.castable(0, c_spell));

    // Graveyard-castable delve spell does not count itself (CR 601.2a).
    let mut wfb = World::new();
    let _fb = wfb.add_card(0, zone::graveyard(0), DELVE_FB);
    wfb.add_mana(0, 0, 1);
    let pfb = wfb.enter_main1();
    assert!(!wfb.list(pfb).iter().any(|&c| class_of(c) == class::CAST));
    let _other = wfb.add_card(0, zone::graveyard(0), PALE);
    assert!(wfb.list(pfb).iter().any(|&c| class_of(c) == class::CAST));

    // Convoke + delve: canonical order (convoke codes, then the delve action),
    // combined affordability, and rollback restores the exiled card.
    let mut w = World::new();
    let both = w.add_card(0, zone::hand(0), BOTH_2W);
    let gy = w.add_card(0, zone::graveyard(0), PALE);
    let cr = w.add_card(0, zone::battlefield(4), W_TWICE);
    w.g.slots[usize::from(cr)].status &= !status::SICK;
    let moss = w.add_card(0, zone::battlefield(4), MOSS);
    let prio = w.enter_main1();
    assert!(w.castable(0, both));
    w.apply_code(prio, code(class::CAST, cast::operand(both, 0, 0)));
    let d1 = w.step_dec();
    let codes = w.list(d1); // asserts disorder == 0
    assert!(codes.contains(&CV_OPEN));
    assert!(codes.contains(&OPEN));
    w.apply_code(d1, OPEN);
    let list = w.step_dec();
    // The only candidate picked: the list closes by itself.
    w.apply_code(list, pick(gy));
    let d2 = w.step_dec();
    assert_eq!(w.frame_kind(d2), FrameKind::Cast);
    assert_eq!(w.g.slots[usize::from(gy)].zone, zone::exile(4));
    // cr convokes for {W}; with moss tapped by hand the {1} left is unpayable -> rolls back.
    let list = w.step_with(d2, CV_OPEN);
    let list = w.step_with(list, pick(cr));
    w.tap_by_hand(moss);
    let after = w.step_with(list, code(class::DONE, 0));
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[usize::from(gy)].zone, zone::graveyard(0));
    assert_eq!(w.g.slots[usize::from(both)].zone, zone::hand(0));
}
