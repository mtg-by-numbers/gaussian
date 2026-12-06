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
use gx_core::control::cast::{self, convoke};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, step,
};
use gx_core::legal::{self, Sink, arg_of, class, class_of, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing, mana_bit};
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

const STONE_W: u16 = 40;
const DORK_G: u16 = 41;

const ADD_W: u32 = mana::word(mana::key(0, 0, mana::GENERIC), 1);
const ADD_G: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const K_W: [u32; 1] = [ADD_W];
const K_G: [u32; 1] = [ADD_G];

struct Book {
    ret: [Op; 2],
    add: [Op; 3],
    convoke_rec: [Casting; 1],
    improvise_rec: [Casting; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add = [Op::ZERO; 3];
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
            improvise_rec: [Casting {
                flags: flag::TAP_PAY,
                pips: [0, 0, 0, 0, 0, 0, 0, 1],
                per_types: ARTIFACT,
                ..Default::default()
            }],
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let cost: Pips = match card {
            HYMN => [1, 0, 0, 0, 0, 0, 0, 2],
            PLAIN_SPELL => [1, 0, 0, 0, 0, 0, 0, 1],
            GEAR => [0, 1, 0, 0, 0, 0, 0, 1],
            VOID_GEAR => [0, 0, 0, 0, 0, 1, 0, 1],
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
            HYMN | PLAIN_SPELL | GEAR | VOID_GEAR | GREEN_HYMN | SMALL_GREEN => Face {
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
            _ => None,
        }
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            STONE_W => Some(self.mana_ability(&K_W, STONE_W)),
            DORK_G => Some(self.mana_ability(&K_G, DORK_G)),
            _ => None,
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
}

/// (a) A spell with no `TAP_PAY` record never lists a convoke `CHOOSE` code in
/// the mana window, and `pay::answer` refuses any convoke code for it.
#[test]
fn no_record_spell_never_lists_or_accepts_convoke() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let spell = w.add_card(0, zone::hand(0), PLAIN_SPELL);
    let pale = w.add_card(0, bf, PALE);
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
    let bad = code(class::CHOOSE, convoke::encode(pale, 0));
    assert_eq!(w.pay_answer_raw(win, bad), Err(StepError::OutOfRange));
}

/// (b) `pay::answer` refuses convoke codes for tapped, foreign, phased-out,
/// wrong-colour, wrong-type, and zero-pip requests; valid listed codes stay
/// in canonical order even with out-of-order battlefield slots and decode back
/// through `convoke::decode`.
#[test]
fn answer_refuses_illegal_targets_and_decode_round_trips() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hymn = w.add_card(0, zone::hand(0), HYMN);
    // Insert a higher slot before a lower slot on the battlefield to test canonical ordering.
    let moss = w.put_at(350, 0, bf, MOSS);
    let pale = w.put_at(310, 0, bf, PALE);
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
    // `list` asserts disorder == 0.
    let codes = w.list(win);

    // Every listed CHOOSE code decodes cleanly via convoke::decode.
    let mut choose_codes = Vec::new();
    for &c in codes.iter().filter(|&&c| class_of(c) == class::CHOOSE) {
        let (slot, pip) = convoke::decode(arg_of(c));
        assert_eq!(code(class::CHOOSE, convoke::encode(slot, pip)), c);
        assert!(slot == pale || slot == moss);
        choose_codes.push((slot, pip));
    }
    assert_eq!(
        choose_codes,
        vec![(pale, 0), (pale, GENERIC as u8), (moss, GENERIC as u8)]
    );

    // Refused cases: tapped, opponent, phased-out, wrong colour (G for W),
    // artifact for convoke, and a zero-pip colour (U on {2}{W}).
    for &(slot, pip) in &[
        (tapped, 0u8),
        (tapped, GENERIC as u8),
        (opp, 0),
        (opp, GENERIC as u8),
        (phased, 0),
        (phased, GENERIC as u8),
        (moss, 0),
        (idol, GENERIC as u8),
        (pale, 1),
    ] {
        let bad = code(class::CHOOSE, convoke::encode(slot, pip));
        assert!(
            !codes.contains(&bad),
            "illegal convoke ({slot}, {pip}) was listed"
        );
        assert_eq!(
            w.pay_answer_raw(win, bad),
            Err(StepError::OutOfRange),
            "answer accepted illegal convoke ({slot}, {pip})"
        );
    }
}

/// (c) Abandoning the payment window rolls back every tap made by convoke
/// (CR 601.2h, 734.1).
#[test]
fn abandon_rolls_back_convoke_taps() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hymn = w.add_card(0, zone::hand(0), HYMN); // {2}{W} convoke
    let pale = w.add_card(0, bf, PALE);
    let moss = w.add_card(0, bf, MOSS);
    // Pool {C} + pale + moss can pay {2}{W} only if pale pays {W}. Tapping pale
    // for generic leaves {1}{W} with only {C} + moss (green) left -> stuck -> ABANDON.
    w.add_mana(0, 5, 1);

    let d = w.enter_main1();
    assert!(w.castable(0, hymn));
    w.apply_code(d, code(class::CAST, cast::operand(hymn, 0, 0)));

    let win1 = w.step_dec();
    assert!(!w.tapped(pale));
    w.apply_code(
        win1,
        code(class::CHOOSE, convoke::encode(pale, GENERIC as u8)),
    );
    assert!(w.tapped(pale), "convoke tapped pale before abandon");

    let win2 = w.step_dec();
    let codes = w.list(win2);
    let abandon = code(class::DONE, cast::ABANDON);
    assert!(codes.contains(&abandon), "expected ABANDON in {codes:#x?}");
    w.apply_code(win2, abandon);

    let after = w.step_dec();
    assert_eq!(after.kind, DecisionKind::Priority);
    assert!(!w.tapped(pale), "abandon must roll back the convoke tap");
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
    assert!(w.castable(0, small), "sick dork still convokes {{G}}");
    assert!(!w.castable(0, big));
}

/// (e) Improvise pays generic pips only, never `{C}` pips (CR 702.126a).
#[test]
fn improvise_never_pays_colourless_pip() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let void_gear = w.add_card(0, zone::hand(0), VOID_GEAR); // {C}{1} improvise
    let idol1 = w.add_card(0, bf, IDOL);
    let _idol2 = w.add_card(0, bf, IDOL);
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
    let codes = w.list(win);
    assert!(codes.contains(&code(class::CHOOSE, convoke::encode(idol1, GENERIC as u8))));
    assert!(!codes.contains(&code(class::CHOOSE, convoke::encode(idol1, 5))));
    assert_eq!(
        w.pay_answer_raw(win, code(class::CHOOSE, convoke::encode(idol1, 5))),
        Err(StepError::OutOfRange)
    );
}
