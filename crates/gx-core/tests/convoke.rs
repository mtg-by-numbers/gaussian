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
const DELVE_2W: u16 = 13; // {2}{W} delve
const DELVE_1C: u16 = 14; // {1}{C} delve
const DELVE_FB: u16 = 15; // {1}{W} delve + flashback {1}{W}
const BOTH_2W: u16 = 16; // {2}{W} convoke + delve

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

/// The window's delve action, `CHOOSE | delve::OPEN`.
const OPEN: u32 = code(class::CHOOSE, delve::OPEN);

/// A pick of graveyard card `slot` in delve's pick list.
fn pick(slot: u16) -> u32 {
    code(class::CHOOSE, OBJECT_BASE + u32::from(slot))
}

impl World {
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

    // Closing the list with no pick pays nothing and poses the window again.
    w.apply_code(win, OPEN);
    let list = w.step_dec();
    assert_eq!(w.frame_kind(list), FrameKind::Choose);
    assert_eq!(
        w.list(list),
        [pick(g1), pick(g2), pick(g3), code(class::DONE, 0)]
    );
    for bad in [pick(tok), pick(opp), pick(hand), pick(spell)] {
        assert_eq!(w.choose_raw(list, bad), Err(StepError::OutOfRange));
    }
    w.apply_code(list, code(class::DONE, 0));
    let win = w.step_dec();
    assert_eq!(w.frame_kind(win), FrameKind::Cast);
    assert!(w.list(win).contains(&OPEN));

    // A pick moves nothing; the second fills the generic part and the two
    // cards leave together.
    w.apply_code(win, OPEN);
    let list = w.step_dec();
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
    let cr = w.add_card(0, zone::battlefield(4), PALE);
    w.add_mana(0, 5, 1); // {C} + cr({W}) + gy({1}) pays {2}{W}
    let prio = w.enter_main1();
    assert!(w.castable(0, both));
    w.apply_code(prio, code(class::CAST, cast::operand(both, 0, 0)));
    let d1 = w.step_dec();
    let codes = w.list(d1); // asserts disorder == 0
    assert!(codes.contains(&code(class::CHOOSE, convoke::encode(cr, GENERIC as u8))));
    assert!(codes.contains(&OPEN));
    w.apply_code(d1, OPEN);
    let list = w.step_dec();
    // The only candidate picked: the list closes by itself.
    w.apply_code(list, pick(gy));
    let d2 = w.step_dec();
    assert_eq!(w.frame_kind(d2), FrameKind::Cast);
    assert_eq!(w.g.slots[usize::from(gy)].zone, zone::exile(4));
    // Tapping cr for generic leaves {W} unpayable with {C} -> rolls back.
    w.apply_code(d2, code(class::CHOOSE, convoke::encode(cr, GENERIC as u8)));
    let after = w.step_dec();
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[usize::from(gy)].zone, zone::graveyard(0));
    assert_eq!(w.g.slots[usize::from(both)].zone, zone::hand(0));
}
