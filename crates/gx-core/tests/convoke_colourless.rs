//! Convoke on a spell whose cost includes `{C}` pays only coloured and generic
//! pips by tapping creatures; `{C}` must come from mana (CR 702.51a).
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, SORCERY};
use gx_core::control::cast::{self, convoke};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, Sink, class, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Pips, Spell, Timing};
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

const VOID_HYMN: u16 = 2; // {1}{C}{G} convoke
const MOSS: u16 = 3; // G creature

struct Book {
    ret: [Op; 2],
    convoke_rec: [Casting; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        Self {
            ret,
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
            // {1}{C}{G}: W=0 U=0 B=0 R=0 G=1 C=1 S=0 generic=1
            VOID_HYMN => [0, 0, 0, 0, 1, 1, 0, 1],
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
            VOID_HYMN => Face {
                types: SORCERY,
                name,
                ..Face::default()
            },
            MOSS => Face {
                types: CREATURE,
                colours: 1 << 4,
                power: 1,
                toughness: 1,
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
        if face == 0 && card == VOID_HYMN {
            &self.convoke_rec
        } else {
            &[]
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        (face == 0).then(|| self.spell_of(card)).flatten()
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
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
        w.g.set_rng(&Xoshiro256::from_seed(70251));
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
        o.slot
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

    fn pool_mana(&self, seat: u8) -> u32 {
        (0..mana::CELLS)
            .map(|i| {
                u32::from(mana::count(mana::cell(
                    &self.g.seats[usize::from(seat)].mana_pool,
                    i,
                )))
            })
            .sum()
    }
}

/// CR 702.51a: a Convoke spell costing `{1}{C}{G}` cannot be cast with 0 mana
/// and 3 green creatures (`{C}` cannot be paid with convoke), and IS castable
/// with 1 `{C}` mana and 2 green creatures, tapping both creatures for `{1}{G}`
/// and spending `{C}` from the mana pool.
#[test]
fn convoke_spell_with_colourless_pip_uses_creatures_for_colour_and_generic_only() {
    let bf = zone::battlefield(4);

    // Case 1: 0 mana + 3 green creatures -> NOT castable (`{C}` unpaid).
    {
        let mut w = World::new();
        let spell = w.add_card(0, zone::hand(0), VOID_HYMN);
        let _m1 = w.add_card(0, bf, MOSS);
        let _m2 = w.add_card(0, bf, MOSS);
        let _m3 = w.add_card(0, bf, MOSS);
        let _d = w.enter_main1();
        assert!(
            !w.castable(0, spell),
            "three green creatures cannot pay {{C}} via convoke"
        );
    }

    // Case 2: 1 {C} mana + 2 green creatures -> castable, tapping both for {1}{G}
    // and spending {C} from pool.
    {
        let mut w = World::new();
        let spell = w.add_card(0, zone::hand(0), VOID_HYMN);
        let m1 = w.add_card(0, bf, MOSS);
        let m2 = w.add_card(0, bf, MOSS);
        w.add_mana(0, 5, 1); // {C} in pool
        let d = w.enter_main1();
        assert!(w.castable(0, spell));

        w.apply_code(d, code(class::CAST, cast::operand(spell, 0, 0)));

        // Payment window opens: tap m1 for {G} (lane 4), then m2 for {1} (GENERIC).
        let win1 = w.step_dec();
        assert_eq!(win1.kind, DecisionKind::Choose);
        let codes1 = w.list(win1);
        // Never offers lane 5 ({C}) for convoke.
        assert!(
            !codes1.contains(&code(class::CHOOSE, convoke::encode(m1, 5))),
            "convoke must not offer {{C}} pip: {codes1:#x?}"
        );
        w.apply_code(win1, code(class::CHOOSE, convoke::OPEN));
        let l1 = w.step_dec();
        w.apply_code(l1, code(class::CHOOSE, OBJECT_BASE + u32::from(m1)));
        let l2 = w.step_dec();
        w.apply_code(l2, code(class::CHOOSE, OBJECT_BASE + u32::from(m2)));

        // Remaining cost is {C}, paid from pool; spell is now on the stack.
        let after = w.step_dec();
        assert_eq!(after.kind, DecisionKind::Priority);
        assert!(w.tapped(m1), "m1 tapped to pay {{G}}");
        assert!(w.tapped(m2), "m2 tapped to pay {{1}}");
        assert_eq!(w.pool_mana(0), 0, "{{C}} spent from pool");
        assert_eq!(
            w.g.slots[usize::from(spell)].zone,
            zone::stack(4),
            "spell moved to the stack"
        );
    }
}
