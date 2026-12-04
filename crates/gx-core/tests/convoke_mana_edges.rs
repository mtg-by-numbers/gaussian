//! Edge invariants for #1397 items 1, 2, 4, 5, and 6:
//!
//! 1. Dual-use tap-pay + mana permanents in `convoke::units_slow` and
//!    `activate::potential` (unadmitted restricted mana, narrower-colour mana,
//!    and no double-counting).
//! 2. `convoke` respects `class::CANT` tap prohibitions and suspends/resumes
//!    cleanly across optional `EventKind::Tap` replacements without prematurely
//!    decrementing `PLAN`.
//! 3. `SacCache::keeps_payable` includes tap-pay permanents (other than the
//!    sacrificed slot) during a convoke mana window.
//! 4. `sacrifice::first_sacrificing` uses `sacrifices_self` (not non-empty
//!    `costs`) and `autopay::mechanical` admits deterministic
//!    `leg::REQUIRES_CONTROL`-only mana abilities.
//! 5. `potential` and `SlotPot::build` fall back to `source` / `add_source`
//!    when `want != 0` even with `has_flex_mana() == false`.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use core::mem::offset_of;

use gx_compile::layout::types::{ARTIFACT, CREATURE, SORCERY};
use gx_core::control::activate::{self, Bar};
use gx_core::control::cast::{self, autopay, convoke};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, step,
};
use gx_core::legal::{self, Sink, class, class_of, code};
use gx_core::mana as core_mana;
use gx_core::replace::DECLINE;
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::{ReplDef, class as rclass, filter as rfilter, flags as rflags, routine};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

// Invented spell ids
const SMALL_G: u16 = 2; // {G} convoke creature-typed spell
const BIG_1G: u16 = 3; // {1}{G} convoke creature-typed spell
const BIG_CG: u16 = 4; // {C}{G} convoke creature-typed spell
const CHANT_2G: u16 = 5; // {2}{G} convoke sorcery-typed spell
const CHANT_2W: u16 = 6; // {2}{W} convoke sorcery-typed spell

// Invented permanent ids
const SPROUT: u16 = 10; // G body
const WISP: u16 = 11; // W body
const WHITE_SHARD: u16 = 12; // {T}: add {W}
const CLEAR_SHARD: u16 = 13; // {T}: add {C}
const RESTR_SPROUT: u16 = 14; // G body, {T}: add {G} (instants/sorceries only)
const CLEAR_SPROUT: u16 = 15; // G body, {T}: add {C}
const UB_SPROUT: u16 = 16; // G body, {T}: add {U} or {T}: add {B}
const LOCK_TAP: u16 = 17; // permanents can't become tapped
const SKIP_TAP: u16 = 18; // optional skip tap
const DROP_TAP: u16 = 24; // mandatory: tapping is replaced by nothing
const SAC_SHARD: u16 = 19; // {T}, Sac ~: add {G}
const LIFE_SHARD: u16 = 20; // {T}, Pay 1 life: add {G}
const COND_SHARD: u16 = 21; // {T}: add {G} (requires control >= 2 permanents)
const DUAL_SHARD: u16 = 22; // {T}: add {C}; {T}: add {G} (requires control >= 2)
const PLAIN_SHARD: u16 = 23; // plain permanent (satisfies requires_control >= 2)

// Routines
const R_W: u16 = 40;
const R_C: u16 = 41;
const R_RESTR_G: u16 = 42;
const R_U: u16 = 43;
const R_B: u16 = 44;
const R_SAC_G: u16 = 45;
const R_LIFE_G: u16 = 46;
const R_COND_G: u16 = 47;

/// Restriction class: spell use 5 (instant or sorcery), ability use 0.
const SPELL_GROUP_5: u8 = 5 << 3;

const K_W: [u32; 1] = [mana::word(mana::key(0, 0, mana::GENERIC), 1)];
const K_U: [u32; 1] = [mana::word(mana::key(0, 1, mana::GENERIC), 1)];
const K_B: [u32; 1] = [mana::word(mana::key(0, 2, mana::GENERIC), 1)];
const K_G: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const K_C: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];
const K_RESTR_G: [u32; 1] = [mana::word(mana::key(SPELL_GROUP_5, 4, mana::GENERIC), 1)];

const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];
const PAY_1_LIFE: [Leg; 1] = [Leg {
    kind: leg::LIFE,
    n: 1,
    filter: Filter::ANY,
}];
const REQ_TWO: [Leg; 1] = [Leg {
    kind: leg::REQUIRES_CONTROL,
    n: 2,
    filter: Filter::ANY,
}];

const fn tap_drop(class: u8, flags: u8) -> [ReplDef; 1] {
    [ReplDef {
        kind: K::Tap,
        zq: 0,
        qualifier: 0,
        class,
        flags,
        routine: routine::code(routine::DROP, 0),
        affected: rfilter::ANY,
        source: rfilter::ANY,
    }]
}
const CANT_TAP_REPL: [ReplDef; 1] = tap_drop(rclass::CANT, 0);
const MAY_SKIP_TAP_REPL: [ReplDef; 1] = tap_drop(rclass::OTHER, rflags::OPTIONAL);
const MUST_DROP_TAP_REPL: [ReplDef; 1] = tap_drop(rclass::OTHER, 0);

struct Book {
    ret: [Op; 2],
    add: [Op; 3],
    convoke_rec: [Casting; 1],
    flex_mana: bool,
}

impl Book {
    fn new(flex_mana: bool) -> Self {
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
            flex_mana,
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let cost: Pips = match card {
            SMALL_G => [0, 0, 0, 0, 1, 0, 0, 0],
            BIG_1G => [0, 0, 0, 0, 1, 0, 0, 1],
            BIG_CG => [0, 0, 0, 0, 1, 1, 0, 0],
            CHANT_2G => [0, 0, 0, 0, 1, 0, 0, 2],
            CHANT_2W => [1, 0, 0, 0, 0, 0, 0, 2],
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

    fn mana_ab(&self, consts: &'static [u32], routine: u16, costs: &'static [Leg]) -> Ability<'_> {
        Ability {
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let name = u32::from(card) + 1;
        let (types, colours, pt) = match card {
            SMALL_G | BIG_1G | BIG_CG => (CREATURE, 1 << 4, 2),
            CHANT_2G | CHANT_2W => (SORCERY, 0, 0),
            SPROUT | RESTR_SPROUT | CLEAR_SPROUT | UB_SPROUT => (CREATURE, 1 << 4, 1),
            WISP => (CREATURE, 1 << 0, 1),
            WHITE_SHARD | CLEAR_SHARD | LOCK_TAP | SKIP_TAP | DROP_TAP | SAC_SHARD | LIFE_SHARD
            | COND_SHARD | DUAL_SHARD | PLAIN_SHARD => (ARTIFACT, 0, 0),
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
    fn has_restricted_mana(&self) -> bool {
        true
    }
    fn has_flex_mana(&self) -> bool {
        self.flex_mana
    }
    fn has_repl_defs(&self) -> bool {
        true
    }

    fn repl_defs(&self, card: u16, face: u8) -> &[ReplDef] {
        if face != 0 {
            return &[];
        }
        match card {
            LOCK_TAP => &CANT_TAP_REPL,
            SKIP_TAP => &MAY_SKIP_TAP_REPL,
            DROP_TAP => &MUST_DROP_TAP_REPL,
            _ => &[],
        }
    }

    fn casting(&self, card: u16, face: u8) -> &[Casting] {
        if face != 0 {
            return &[];
        }
        match card {
            SMALL_G | BIG_1G | BIG_CG | CHANT_2G | CHANT_2W => &self.convoke_rec,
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
            (WHITE_SHARD, 0) => R_W,
            (CLEAR_SHARD, 0) | (CLEAR_SPROUT, 0) | (DUAL_SHARD, 0) => R_C,
            (RESTR_SPROUT, 0) => R_RESTR_G,
            (UB_SPROUT, 0) => R_U,
            (UB_SPROUT, 1) => R_B,
            (SAC_SHARD, 0) => R_SAC_G,
            (LIFE_SHARD, 0) => R_LIFE_G,
            (COND_SHARD, 0) | (DUAL_SHARD, 1) => R_COND_G,
            _ => return None,
        };
        self.ability_by_routine(r)
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            R_W => Some(self.mana_ab(&K_W, R_W, &[])),
            R_C => Some(self.mana_ab(&K_C, R_C, &[])),
            R_RESTR_G => Some(self.mana_ab(&K_RESTR_G, R_RESTR_G, &[])),
            R_U => Some(self.mana_ab(&K_U, R_U, &[])),
            R_B => Some(self.mana_ab(&K_B, R_B, &[])),
            R_SAC_G => Some(self.mana_ab(&K_G, R_SAC_G, &SAC_SELF)),
            R_LIFE_G => Some(self.mana_ab(&K_G, R_LIFE_G, &PAY_1_LIFE)),
            R_COND_G => Some(self.mana_ab(&K_G, R_COND_G, &REQ_TWO)),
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
    fn new(flex_mana: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(flex_mana),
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

    fn cast_plan(&mut self, frame_at: u16) -> Pips {
        self.with_cx(|cx| {
            cx.read(usize::from(frame_at) + offset_of!(CastFrame, plan), 8)
                .to_le_bytes()
        })
    }
}

/// #1397 item 1(a): a green creature whose `{T}: Add {G}` mana is restricted to
/// instants/sorceries (disallowed by `admit`) still convokes a `{G}` spell.
#[test]
fn item1_restricted_mana_dork_still_convokes_disallowed_spell() {
    let mut w = World::new(true);
    let bf = zone::battlefield(4);
    let spell = w.add_card(0, zone::hand(0), SMALL_G);
    let _dork = w.add_card(0, bf, RESTR_SPROUT);
    let _ = w.enter_main1();
    assert!(
        w.castable(0, spell),
        "green creature with instant/sorcery-only mana must still convoke {{G}}"
    );
}

/// #1397 item 1(b): a green creature with `{T}: Add {C}` convokes `{G}` without
/// double-counting as `{C}` + `{G}` for `{1}{G}` or `{C}{G}`; likewise for a
/// green creature with flexible `{T}: Add {U}/{B}`.
#[test]
fn item1_narrower_mana_creature_convokes_without_double_count() {
    let mut w = World::new(true);
    let bf = zone::battlefield(4);
    let small_g = w.add_card(0, zone::hand(0), SMALL_G);
    let big_1g = w.add_card(0, zone::hand(0), BIG_1G);
    let big_cg = w.add_card(0, zone::hand(0), BIG_CG);
    let _c_dork = w.add_card(0, bf, CLEAR_SPROUT);
    let _ = w.enter_main1();

    assert!(
        w.castable(0, small_g),
        "{{T}}: Add {{C}} green creature must convoke {{G}}"
    );
    assert!(
        !w.castable(0, big_1g),
        "single creature must not double-count {{1}}{{G}}"
    );
    assert!(
        !w.castable(0, big_cg),
        "single creature must not double-count {{C}}{{G}}"
    );

    // Adding one {W} source pays {1}{G} ({W} for {1}, creature convokes {G}), not {C}{G}.
    let _w_src = w.add_card(0, bf, WHITE_SHARD);
    assert!(w.castable(0, big_1g));
    assert!(!w.castable(0, big_cg));

    // Adding a {C} source now pays {C}{G}.
    let _c_src = w.add_card(0, bf, CLEAR_SHARD);
    assert!(w.castable(0, big_cg));

    // Same for a green creature with flexible {U}/{B} mana (neither covers {G}).
    let mut w2 = World::new(true);
    let small2 = w2.add_card(0, zone::hand(0), SMALL_G);
    let big2 = w2.add_card(0, zone::hand(0), BIG_1G);
    let _ub = w2.add_card(0, bf, UB_SPROUT);
    let _ = w2.enter_main1();
    assert!(
        w2.castable(0, small2),
        "flex {{U}}/{{B}} green creature must convoke {{G}}"
    );
    assert!(
        !w2.castable(0, big2),
        "flex {{U}}/{{B}} green creature must not double-count"
    );
}

/// #1397 item 2(a): a `class::CANT` `EventKind::Tap` replacement prevents a
/// permanent from being counted in convoke affordability, listed by convoke, or
/// accepted by `convoke::answer`.
#[test]
fn item2_cant_tap_blocks_convoke_listing_and_affordability() {
    let mut w = World::new(true);
    let bf = zone::battlefield(4);
    let small = w.add_card(0, zone::hand(0), SMALL_G);
    let _sprout = w.add_card(0, bf, SPROUT);
    let _lock = w.add_card(0, bf, LOCK_TAP);
    let _ = w.enter_main1();
    assert!(
        !w.castable(0, small),
        "CANT tap must block convoke affordability"
    );

    let mut w2 = World::new(true);
    let chant = w2.add_card(0, zone::hand(0), CHANT_2W);
    let wisp = w2.add_card(0, bf, WISP);
    let _lock2 = w2.add_card(0, bf, LOCK_TAP);
    let _w_src = w2.add_card(0, bf, WHITE_SHARD);
    w2.add_mana(0, 5, 2);
    let d = w2.enter_main1();
    w2.apply_code(d, code(class::CAST, cast::operand(chant, 0, 0)));
    let win = w2.step_dec();
    let codes = w2.list(win);
    assert!(
        codes.iter().all(|&c| class_of(c) != class::CHOOSE),
        "CANT tap replacement must omit convoke codes: {codes:#x?}"
    );
    assert_eq!(
        w2.pay_answer_raw(win, code(class::CHOOSE, convoke::encode(wisp, 0))),
        Err(StepError::OutOfRange),
        "convoke::answer must refuse a permanent blocked by CANT tap"
    );
}

/// #1397 item 2(b): an optional `EventKind::Tap` replacement suspends in a
/// `Replace` frame; `PLAN` stays unchanged while suspended, stays unchanged if
/// the tap is skipped, and decrements only if the tap happens.
#[test]
fn item2_optional_tap_replacement_suspends_and_respects_outcome() {
    let mut w = World::new(true);
    let bf = zone::battlefield(4);
    let spell = w.add_card(0, zone::hand(0), BIG_1G);
    let sprout = w.add_card(0, bf, SPROUT);
    let _skip = w.add_card(0, bf, SKIP_TAP);
    w.add_mana(0, 5, 1);

    let d = w.enter_main1();
    w.apply_code(d, code(class::CAST, cast::operand(spell, 0, 0)));
    let win1 = w.step_dec();
    let cast_frame = win1.frame;
    assert_eq!(w.cast_plan(cast_frame)[4], 1);

    w.apply_code(win1, code(class::CHOOSE, convoke::encode(sprout, 4)));
    let repl1 = w.step_dec();
    assert_eq!(
        w.with_cx(|cx| cx.frame(repl1.frame).map(|f| f.kind)),
        Some(FrameKind::Replace),
        "optional tap replacement must suspend in Replace frame"
    );
    assert_eq!(
        w.cast_plan(cast_frame)[4],
        1,
        "PLAN[G] must not decrement while Replace frame is still open"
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
        !w.tapped(sprout),
        "skipped tap must leave permanent untapped"
    );
    assert_eq!(
        w.cast_plan(cast_frame)[4],
        1,
        "skipped tap must NOT decrement PLAN[G]"
    );
    assert!(!w.list(win2).contains(&code(class::DONE, 0)));

    w.apply_code(win2, code(class::CHOOSE, convoke::encode(sprout, 4)));
    let repl2 = w.step_dec();
    assert_eq!(w.cast_plan(cast_frame)[4], 1);
    let decline_skip = w
        .list(repl2)
        .into_iter()
        .find(|&c| (c & u32::from(DECLINE)) != 0)
        .expect("decline-skip choice");
    w.apply_code(repl2, decline_skip);

    assert!(
        w.tapped(sprout),
        "declining skip replacement taps permanent"
    );
    assert_eq!(
        w.cast_plan(cast_frame)[4],
        0,
        "completed tap must decrement PLAN[G]"
    );
    assert_eq!(w.step_dec().kind, DecisionKind::Priority);
}

/// #1620 (CR 118.11): a mandatory replacement that drops the tap still pays
/// the convoke pip; the creature stays untapped, the action is not offered again.
#[test]
fn item2_mandatory_dropped_tap_still_pays_the_pip() {
    let mut w = World::new(true);
    let bf = zone::battlefield(4);
    let spell = w.add_card(0, zone::hand(0), BIG_1G);
    let sprout = w.add_card(0, bf, SPROUT);
    let _drop = w.add_card(0, bf, DROP_TAP);
    w.add_mana(0, 5, 1);
    let d = w.enter_main1();
    w.apply_code(d, code(class::CAST, cast::operand(spell, 0, 0)));
    let win = w.step_dec();
    let cast_frame = win.frame;
    let pick = code(class::CHOOSE, convoke::encode(sprout, 4));
    assert_eq!(w.cast_plan(cast_frame)[4], 1);
    w.apply_code(win, pick);
    let after = w.step_dec();
    assert!(!w.tapped(sprout), "the replaced tap does not happen");
    assert_eq!(w.cast_plan(cast_frame)[4], 0, "CR 118.11: pip still paid");
    assert!(!w.list(after).contains(&pick), "paid pip offered again");
}

/// #1397 item 4: during a convoke spell's mana window, a self-sacrificing mana
/// source is offered when sacrificing it plus the remaining tap-pay permanents
/// pays the locked total.
#[test]
fn item3_sac_mana_allowed_during_convoke_window() {
    let mut w = World::new(true);
    let bf = zone::battlefield(4);
    let chant = w.add_card(0, zone::hand(0), CHANT_2G);
    let sac = w.add_card(0, bf, SAC_SHARD);
    let s1 = w.add_card(0, bf, SPROUT);
    let s2 = w.add_card(0, bf, SPROUT);

    let d = w.enter_main1();
    assert!(w.castable(0, chant));
    w.apply_code(d, code(class::CAST, cast::operand(chant, 0, 0)));

    let win1 = w.step_dec();
    let codes = w.list(win1);
    let sac_code = code(class::MANA, activate::operand(sac, 0));
    assert!(
        codes.contains(&sac_code),
        "sacrifice mana ability must be offered with 2 convoke bodies: {codes:#x?}"
    );
    w.apply_code(win1, sac_code);

    let win2 = w.step_dec();
    w.apply_code(
        win2,
        code(class::CHOOSE, convoke::encode(s1, GENERIC as u8)),
    );
    let win3 = w.step_dec();
    w.apply_code(
        win3,
        code(class::CHOOSE, convoke::encode(s2, GENERIC as u8)),
    );
    assert_eq!(w.step_dec().kind, DecisionKind::Priority);
}

/// #1397 item 5: `first_sacrificing` does not misclassify non-sacrifice extra
/// costs (`LIFE` or `REQUIRES_CONTROL`), and `autopay::mechanical` uses a
/// satisfied `REQUIRES_CONTROL`-only mana ability.
#[test]
fn item4_non_sac_cost_and_requires_control_autopay() {
    let mut w = World::new(true);
    let bf = zone::battlefield(4);
    let _life = w.add_card(0, bf, LIFE_SHARD);
    let cond = w.add_card(0, bf, COND_SHARD);
    let _ = w.enter_main1();

    let cost_g: Pips = [0, 0, 0, 0, 1, 0, 0, 0];
    let sac = w.with_cx(|cx| activate::first_sacrificing(cx, 0, Bar::NONE, &cost_g, 0));
    assert_eq!(
        sac, None,
        "first_sacrificing must ignore pay-life and REQUIRES_CONTROL"
    );

    let cond_ab = w.book.ability(COND_SHARD, 0, 0).unwrap();
    assert_ne!(
        autopay::mechanical(&cond_ab),
        0,
        "REQUIRES_CONTROL-only must be mechanical"
    );
    let auto = w.with_cx(|cx| autopay::next(cx, 0, &cost_g));
    assert_eq!(auto, autopay::Auto::Activate(cond, 0));

    let mut w2 = World::new(true);
    let _cond_only = w2.add_card(0, bf, COND_SHARD);
    let _ = w2.enter_main1();
    assert_eq!(
        w2.with_cx(|cx| autopay::next(cx, 0, &cost_g)),
        autopay::Auto::Ask
    );
}

/// #1397 item 6: even with `has_flex_mana() == false`, both `potential` and
/// `SlotPot::build` fall back to `source` / `add_source` when `want != 0` so a
/// second `REQUIRES_CONTROL` mana ability after `{T}: Add {C}` is counted.
#[test]
fn item5_potential_counts_second_ability_when_want_nonzero() {
    let mut w = World::new(false); // has_flex_mana() == false
    let bf = zone::battlefield(4);
    let _dual = w.add_card(0, bf, DUAL_SHARD);
    let sac = w.add_card(0, bf, SAC_SHARD); // also satisfies req >= 2
    let _plain = w.add_card(0, bf, PLAIN_SHARD);
    let _ = w.enter_main1();

    let cost_g: Pips = [0, 0, 0, 0, 1, 0, 0, 0];
    let mut sup = core_mana::Supply::of([0; 12]);
    w.with_cx(|cx| activate::potential_except(cx, 0, sac, &mut sup));
    assert!(
        core_mana::pays(&sup, &cost_g, 0),
        "potential must count ab1 ({{G}} with REQUIRES_CONTROL) when want != 0"
    );

    // Also exercise SlotPot::build (via list_paying_for) for {G}{G}: sacrificing
    // SAC_SHARD ({G}) stays payable only because DUAL_SHARD's ab1 provides {G}.
    let cost_gg: Pips = [0, 0, 0, 0, 2, 0, 0, 0];
    let mut buf = [0u32; 32];
    let n = w.with_cx(|cx| {
        let mut s = Sink::all(&mut buf);
        activate::list_paying_for(cx, 0, Bar::NONE, &cost_gg, 0, &mut s);
        s.count() as usize
    });
    assert!(
        buf[..n].contains(&code(class::MANA, activate::operand(sac, 0))),
        "SlotPot::build must count ab1 ({{G}} with REQUIRES_CONTROL) when want != 0"
    );
}
