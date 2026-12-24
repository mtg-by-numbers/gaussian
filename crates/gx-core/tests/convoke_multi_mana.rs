//! #1618: a permanent that adds two or more mana and can also tap for convoke
//! or improvise offers either its mana or its tap-pay unit, never both
//! (CR 702.51a, 702.126a, 601.2g, 601.2h). The source is one `Multi` bucket of
//! exclusive alternatives; a source with too many alternatives keeps the old
//! mana-only count and bumps `env.mana_approx`.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use core::mem::offset_of;
use gx_view::ce::part::features::Features;

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::cast::{self, convoke};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, Sink, class, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

// Invented spell ids
const SPELL_G: u16 = 2; // {G} convoke creature-typed spell
const SPELL_RRG: u16 = 3; // {R}{R}{G} convoke spell
const GEAR_1: u16 = 4; // {1} improvise artifact-typed spell
const GEAR_C: u16 = 5; // {C} improvise artifact-typed spell
const SPELL_RG: u16 = 6; // {R}{G} convoke spell
const GEAR_CCG: u16 = 7; // {C}{C}{1} improvise
const GEAR_CCC: u16 = 8; // {C}{C}{C} improvise

// Invented permanent ids
const RR_SPROUT: u16 = 10; // G body, {T}: add {R}{R}
const CC_GEAR: u16 = 11; // artifact, {T}: add {C}{C}
const FOUR_WAY: u16 = 12; // G body, four abilities: {W}{W} / {U}{U} / {B}{B} / {R}{R}
const R_SPROUT: u16 = 13; // G body, {T}: add {R}

// Routines
const R_RR: u16 = 40;
const R_CC: u16 = 41;
const R_WW: u16 = 42;
const R_UU: u16 = 43;
const R_BB: u16 = 44;
const R_R: u16 = 45;

const fn w(ty: u8, n: u8) -> [u32; 1] {
    [mana::word(mana::key(0, ty, mana::GENERIC), n)]
}
const K_RR: [u32; 1] = w(3, 2);
const K_CC: [u32; 1] = w(5, 2);
const K_WW: [u32; 1] = w(0, 2);
const K_UU: [u32; 1] = w(1, 2);
const K_BB: [u32; 1] = w(2, 2);
const K_R: [u32; 1] = w(3, 1);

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
            SPELL_G => [0, 0, 0, 0, 1, 0, 0, 0],
            SPELL_RRG => [0, 0, 0, 2, 1, 0, 0, 0],
            SPELL_RG => [0, 0, 0, 1, 1, 0, 0, 0],
            GEAR_1 => [0, 0, 0, 0, 0, 0, 0, 1],
            GEAR_C => [0, 0, 0, 0, 0, 1, 0, 0],
            GEAR_CCG => [0, 0, 0, 0, 0, 2, 0, 1],
            GEAR_CCC => [0, 0, 0, 0, 0, 3, 0, 0],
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

    fn mana_ab(&self, consts: &'static [u32], routine: u16) -> Ability<'_> {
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
        let (types, colours, pt) = match card {
            SPELL_G | SPELL_RRG | SPELL_RG => (CREATURE, 1 << 4, 2),
            GEAR_1 | GEAR_C | GEAR_CCG | GEAR_CCC => (ARTIFACT, 0, 0),
            RR_SPROUT | FOUR_WAY | R_SPROUT => (CREATURE, 1 << 4, 1),
            CC_GEAR => (ARTIFACT, 0, 0),
            _ => (0, 0, 0),
        };
        Face {
            types,
            colours,
            power: pt,
            toughness: pt,
            name,
            ..Face::default()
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
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }

    fn casting(&self, card: u16, face: u8) -> &[Casting] {
        if face != 0 {
            return &[];
        }
        match card {
            SPELL_G | SPELL_RRG | SPELL_RG => &self.convoke_rec,
            GEAR_1 | GEAR_C | GEAR_CCG | GEAR_CCC => &self.improvise_rec,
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
        if face != 0 {
            return None;
        }
        let r = match (card, i) {
            (RR_SPROUT, 0) | (FOUR_WAY, 3) => R_RR,
            (CC_GEAR, 0) => R_CC,
            (FOUR_WAY, 0) => R_WW,
            (FOUR_WAY, 1) => R_UU,
            (FOUR_WAY, 2) => R_BB,
            (R_SPROUT, 0) => R_R,
            _ => return None,
        };
        self.ability_by_routine(r)
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            R_RR => Some(self.mana_ab(&K_RR, R_RR)),
            R_CC => Some(self.mana_ab(&K_CC, R_CC)),
            R_WW => Some(self.mana_ab(&K_WW, R_WW)),
            R_UU => Some(self.mana_ab(&K_UU, R_UU)),
            R_BB => Some(self.mana_ab(&K_BB, R_BB)),
            R_R => Some(self.mana_ab(&K_R, R_R)),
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
        w.g.set_rng(&Xoshiro256::from_seed(1397));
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

    fn add_card(&mut self, seat: u8, z: u8, card: u16) -> u16 {
        let slot = self.next_slot;
        self.next_slot += 1;
        let to = pack_dest(z, Pos::Bottom);
        let o: ObjRef = self.with_cx(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        self.g.slots[usize::from(o.slot)].status &= !status::SICK;
        o.slot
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

    fn cast_plan(&mut self, frame_at: u16) -> Pips {
        self.with_cx(|cx| {
            cx.read(usize::from(frame_at) + offset_of!(CastFrame, plan), 8)
                .to_le_bytes()
        })
    }
}

impl World {
    fn castable_approx(&mut self, seat: u8, slot: u16) -> (bool, u32) {
        let armed = gx_alloc::check::arm();
        let (ok, approx) = self.with_cx(|cx| {
            let before = cx.env.mana_approx;
            let ok = cast::castable(cx, seat, slot).expect("castable");
            (ok, cx.env.mana_approx - before)
        });
        assert_eq!(armed.disarm(), 0, "castable allocated");
        (ok, approx)
    }
}

/// CR 702.51a: a creature with `{T}: Add {R}{R}` still convokes `{G}`; casting
/// it by tapping that creature for convoke works.
#[test]
fn double_mana_creature_convokes() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let spell = w.add_card(0, zone::hand(0), SPELL_G);
    let sprout = w.add_card(0, bf, RR_SPROUT);
    let d = w.enter_main1();
    assert!(
        w.castable(0, spell),
        "a {{T}}: Add {{R}}{{R}} green creature must convoke {{G}}"
    );
    w.apply_code(d, code(class::CAST, cast::operand(spell, 0, 0)));
    let win = w.step_dec();
    let frame = win.frame;
    assert_eq!(w.cast_plan(frame)[4], 1);
    w.apply_code(win, code(class::CHOOSE, convoke::OPEN));
    let list = w.step_dec();
    w.apply_code(list, code(class::CHOOSE, OBJECT_BASE + u32::from(sprout)));
    let _ = w.step_dec();
    assert!(w.tapped(sprout), "the convoke tap happened");
    assert_eq!(w.cast_plan(frame)[4], 0, "the {{G}} pip is paid");
}

/// CR 601.2h: one tap is either the mana or the tap-pay unit, so the same board
/// does not pay `{R}{R}{G}` (that would need the mana and the tap).
#[test]
fn one_tap_is_mana_or_convoke_never_both() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let rrg = w.add_card(0, zone::hand(0), SPELL_RRG);
    let _sprout = w.add_card(0, bf, RR_SPROUT);
    let _ = w.enter_main1();
    assert!(!w.castable(0, rrg), "{{R}}{{R}}{{G}} needs mana and a tap");
}

/// CR 702.126a: an artifact with `{T}: Add {C}{C}` improvises a `{1}` spell.
/// The improvise unit pays generic only, so a `{C}` spell is paid by the
/// `{C}{C}` alternative alone.
#[test]
fn improvise_unit_pays_generic_never_colourless() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let one = w.add_card(0, zone::hand(0), GEAR_1);
    let _gear = w.add_card(0, bf, CC_GEAR);
    let _ = w.enter_main1();
    assert!(w.castable(0, one), "the artifact improvises {{1}}");
    // `{C}`: the `{C}{C}` alternative pays it.
    let mut w2 = World::new();
    let c = w2.add_card(0, zone::hand(0), GEAR_C);
    let _g = w2.add_card(0, bf, CC_GEAR);
    let _ = w2.enter_main1();
    assert!(w2.castable(0, c), "the {{C}}{{C}} alternative pays {{C}}");
    // Two artifacts: one taps for {C}{C}, the other improvises {1}.
    let mut w3 = World::new();
    let ccg = w3.add_card(0, zone::hand(0), GEAR_CCG);
    let _g1 = w3.add_card(0, bf, CC_GEAR);
    let _g2 = w3.add_card(0, bf, CC_GEAR);
    let _ = w3.enter_main1();
    assert!(w3.castable(0, ccg), "{{C}}{{C}} from one, {{1}} improvised");
    // One artifact is two units at most, never three: `{C}{C}{C}` is out.
    let mut w4 = World::new();
    let ccc = w4.add_card(0, zone::hand(0), GEAR_CCC);
    let _g = w4.add_card(0, bf, CC_GEAR);
    let _ = w4.enter_main1();
    assert!(
        !w4.castable(0, ccc),
        "one tap is {{C}}{{C}} or {{1}}, not both"
    );
}

/// CR 702.51a: four alternatives plus the tap unit exceed `ALTS`, so the count of the mana
/// leaves the tap out and `env.mana_approx` goes up by one. The payment judge, asked where that
/// count finds too little, says that the green creature pays `{G}`.
#[test]
fn too_many_alternatives_fall_back_and_count() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let spell = w.add_card(0, zone::hand(0), SPELL_G);
    let _four = w.add_card(0, bf, FOUR_WAY);
    let _ = w.enter_main1();
    let (ok, approx) = w.castable_approx(0, spell);
    assert!(ok, "the creature convokes {{G}}");
    assert_eq!(approx, 1, "the fallback is a counted approximation");
}

/// A single-unit `{T}: Add {R}` creature is the `SingleFixed` arm: unchanged.
#[test]
fn single_unit_creature_unchanged() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let g = w.add_card(0, zone::hand(0), SPELL_G);
    let rg = w.add_card(0, zone::hand(0), SPELL_RG);
    let _r = w.add_card(0, bf, R_SPROUT);
    let _ = w.enter_main1();
    assert!(w.castable(0, g), "the creature convokes {{G}}");
    assert!(!w.castable(0, rg), "one creature is one unit, not two");
}
