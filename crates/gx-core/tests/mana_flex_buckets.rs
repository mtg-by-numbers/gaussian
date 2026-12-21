//! Flexible mana bucketing in the potential and payment window
//! (05 "Mana potential"; CR 106.1, 601.2g, 605.3a; issue #444).
//!
//! Identical flexible sources (same restriction class/attributes key and type
//! mask) merge into one counted bucket in [`gx_core::mana::Flex`] so 41+ duals
//! do not overflow [`gx_core::mana::FLEX`] or drop payable casts from the legal
//! list. Every listing and potential scan is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::{operand, potential};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_core::mana::{FLEX, Flex, Supply, plan_flex};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 7;
/// Non-sacrificing two-colour source: ab 0 adds `{B}`, ab 1 adds `{R}`.
const DUAL_BR: u16 = 2;
/// Non-sacrificing two-colour source: ab 0 adds `{W}`, ab 1 adds `{U}`.
const DUAL_WU: u16 = 3;
/// Self-sacrificing two-colour source: ab 0 adds `{B}`, ab 1 adds `{R}`.
const SAC_DUAL_BR: u16 = 4;
/// Self-sacrificing five-colour source: ab 0..5 add W, U, B, R, G.
const GEM: u16 = 5;

const BASE_SLOT: u16 = 300;
const ROUTINES: u16 = 100;
const DECK: [u16; 20] = [1; 20];

const fn word(ty: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), 1)
}
const WORDS: [[u32; 1]; 5] = [[word(0)], [word(1)], [word(2)], [word(3)], [word(4)]];

const SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

fn mana_code(slot: u16, ab: u8) -> u32 {
    code(class::MANA, operand(slot, ab))
}

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    cost: Pips,
}

impl Book {
    fn new(cost: Pips) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { spell, add, cost }
    }

    fn spell_row(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: SPELL,
            ..Spell::EMPTY
        }
    }

    fn mana(&self, routine: u16, k: usize, costs: &'static [Leg]) -> Option<Ability<'_>> {
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: WORDS.get(k)?,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = ROUTINES + 8 * card + u16::from(i);
        match (card, i) {
            (DUAL_BR, 0) => self.mana(r, 2, &[]),
            (DUAL_BR, 1) => self.mana(r, 3, &[]),
            (DUAL_WU, 0) => self.mana(r, 0, &[]),
            (DUAL_WU, 1) => self.mana(r, 1, &[]),
            (SAC_DUAL_BR, 0) => self.mana(r, 2, &SELF),
            (SAC_DUAL_BR, 1) => self.mana(r, 3, &SELF),
            (GEM, 0..5) => self.mana(r, usize::from(i), &SELF),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == 1).then(|| self.spell_row())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL).then(|| self.spell_row())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl World {
    fn new(cards: &[u16], cost: Pips) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        for (k, &card) in cards.iter().enumerate() {
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev = Event::zone_move(b, u32::from(BASE_SLOT) + k as u32, to, Cause::Create)
                    .with_b(u32::from(card));
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[o.slot as usize].set_controller(0);
        }
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
    }

    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.seat == 0 {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no seat 0 priority");
    }

    fn enumerate_window(&mut self, d: &Decision) -> (u32, u32) {
        let posing = d.frame;
        let kind = d.kind;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            let n = gx_core::legal::fill(cx, f, kind);
            (n, cx.env.mana_approx)
        })
    }

    fn offered(&self, n: u32) -> &[u32] {
        &self.x.legal[..n as usize]
    }

    fn potential(&mut self, seat: u8) -> (Supply, u32) {
        self.with(|cx| {
            let s = potential(cx, seat);
            (s, cx.env.mana_approx)
        })
    }
}

/// CR 601.2g, 106.1: 41 identical `{B}/{R}` duals merge into one bucket so a
/// spell costing `{R}` x 41 is listed at priority with `mana_approx == 0`.
#[test]
fn forty_one_duals_list_every_payable_cast() {
    let cards = [DUAL_BR; FLEX + 1];
    let mut cost = [0u8; 8];
    cost[3] = (FLEX + 1) as u8; // {R} x 41

    let mut w = World::new(&cards, cost);
    let p = w.priority();

    let armed = gx_alloc::check::arm();
    let (n, approx) = w.enumerate_window(&p);
    let has_cast = w.offered(n).iter().any(|&c| class_of(c) == class::CAST);
    let (pot, pot_approx) = w.potential(0);
    assert_eq!(armed.disarm(), 0);

    assert!(has_cast, "41 {{B}}/{{R}} duals must list a {{R}}x41 cast");
    assert_eq!((approx, pot_approx), (0, 0));
    assert_eq!((pot.flex.len, pot.flex.counts[0]), (1, (FLEX + 1) as u8));
    assert_eq!(pot.units(), (FLEX + 1) as u32);
}

/// CR 601.2g, 106.1: 30 `{W}/{U}` duals and 30 `{B}/{R}` duals (60 sources,
/// 2 distinct buckets) pay `{R}` x 30 + `{W}` x 30 with `mana_approx == 0`.
#[test]
fn two_masks_are_two_buckets() {
    let mut cards = [DUAL_WU; 60];
    cards[30..].fill(DUAL_BR);
    let mut cost = [0u8; 8];
    cost[0] = 30; // {W} x 30
    cost[3] = 30; // {R} x 30

    let mut w = World::new(&cards, cost);
    let p = w.priority();

    let armed = gx_alloc::check::arm();
    let (n, approx) = w.enumerate_window(&p);
    let has_cast = w.offered(n).iter().any(|&c| class_of(c) == class::CAST);
    let (pot, pot_approx) = w.potential(0);
    assert_eq!(armed.disarm(), 0);

    assert!(
        has_cast,
        "30 {{W}}/{{U}} + 30 {{B}}/{{R}} duals must list a {{W}}x30+{{R}}x30 cast"
    );
    assert_eq!((approx, pot_approx), (0, 0));
    assert_eq!(pot.flex.len, 2);
    assert_eq!((pot.flex.counts[0], pot.flex.counts[1]), (30, 30));
    assert_eq!(pot.units(), 60);
}

/// CR 601.2g, 605.3a: removing one source from a 41-unit bucket leaves 40
/// units in `SlotPot::without_slot`, so in the payment window for `{R}` x 41
/// each sacrificing `{B}/{R}` source offers only `{R}` (ab 1) and withholds
/// `{B}` (ab 0); and once one of 41 sources is spent/tapped, the `{R}` x 41
/// cast is no longer listed. Also exercises swap-removing a count-1 bucket.
#[test]
fn removing_a_source_decrements_its_bucket() {
    let cards = [SAC_DUAL_BR; FLEX + 1];
    let mut cost = [0u8; 8];
    cost[3] = (FLEX + 1) as u8; // {R} x 41

    let mut w = World::new(&cards, cost);
    let p = w.priority();
    let cast = w
        .find(&p, class::CAST)
        .expect("41 sacrificing {B}/{R} duals must list {R}x41");
    let win = decision(w.apply(&p, cast));

    let armed = gx_alloc::check::arm();
    let (n, approx) = w.enumerate_window(&win);
    assert_eq!(armed.disarm(), 0);

    assert_eq!(approx, 0);
    let expected: Vec<u32> = (0..=FLEX as u16)
        .map(|k| mana_code(BASE_SLOT + k, 1))
        .collect();
    assert_eq!(
        w.offered(n),
        expected.as_slice(),
        "without_slot leaves 40 so every source must offer {{R}} only, not {{B}}"
    );

    // Tap one of 41 non-sacrificing duals (as if already spent): only 40 remain
    // and the {R} x 41 cast is no longer listed.
    let mut w2 = World::new(&[DUAL_BR; FLEX + 1], cost);
    let p2 = w2.priority();
    w2.g.slots[usize::from(BASE_SLOT)].status |= status::TAPPED;
    gx_state::event::EmitDerived::regions(&mut *w2.d).bump(gx_state::event::facet::TAPPED);
    let armed = gx_alloc::check::arm();
    let (n2, approx2) = w2.enumerate_window(&p2);
    let has_cast = w2.offered(n2).iter().any(|&c| class_of(c) == class::CAST);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(approx2, 0);
    assert!(
        !has_cast,
        "after spending one of 41 duals, only 40 remain so {{R}}x41 is not listed"
    );

    // Swap-remove path: 1 GEM (bucket count 1) + 40 SAC_DUAL_BR (bucket count 40)
    // paying {W} + {R} x 40. Removing GEM empties its bucket and swaps the 40-count
    // bucket into slot 0; GEM must offer {W} only and each dual must offer {R} only.
    let mut mixed = [SAC_DUAL_BR; FLEX + 1];
    mixed[0] = GEM;
    let mut mixed_cost = [0u8; 8];
    mixed_cost[0] = 1; // {W}
    mixed_cost[3] = FLEX as u8; // {R} x 40
    let mut w3 = World::new(&mixed, mixed_cost);
    let p3 = w3.priority();
    let cast3 = w3
        .find(&p3, class::CAST)
        .expect("1 gem + 40 duals must list {W}+{R}x40");
    let win3 = decision(w3.apply(&p3, cast3));

    let armed = gx_alloc::check::arm();
    let (n3, approx3) = w3.enumerate_window(&win3);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(approx3, 0);
    let mut exp3 = Vec::with_capacity(FLEX + 1);
    exp3.push(mana_code(BASE_SLOT, 0)); // GEM: {W} only
    for k in 1..=FLEX as u16 {
        exp3.push(mana_code(BASE_SLOT + k, 1)); // SAC_DUAL_BR: {R} only
    }
    assert_eq!(w3.offered(n3), exp3.as_slice());
}

/// CR 106.1, 601.2g: `plan_flex` gives a counted bucket capacity `counts[i]`:
/// one bucket of `{B}/{R}` with count 3 pays `{B}{R}{R}` and `{B}{B}{R}`, fails
/// on `{B}{B}{R}{R}` (4 pips), and reports the lowest assigned type in `ty[0]`.
#[test]
fn plan_flex_gives_a_counted_node_capacity() {
    const B: u8 = 1 << 2;
    const R: u8 = 1 << 3;
    let key = mana::key(0, 0, mana::GENERIC);
    let mut s = Supply::of([0; mana::CELLS]);
    for _ in 0..3 {
        assert!(s.flex.push_counted(key, B | R));
    }
    assert_eq!((s.flex.len, s.flex.counts[0], s.units()), (1, 3, 3));

    let mut need_brr = [0u8; 8];
    need_brr[2] = 1; // {B}
    need_brr[3] = 2; // {R}{R}
    let (spent, ty) = plan_flex(&s, &need_brr, 0).expect("3-unit {B}/{R} bucket pays {B}{R}{R}");
    assert_eq!(spent, [0; mana::CELLS]);
    assert_eq!(
        ty[0], 2,
        "lowest type assigned among {{B}} and {{R}} is {{B}}"
    );

    let mut need_rrr = [0u8; 8];
    need_rrr[3] = 3; // {R}{R}{R}
    let (_, ty_r) = plan_flex(&s, &need_rrr, 0).expect("3-unit {B}/{R} bucket pays {R}{R}{R}");
    assert_eq!(ty_r[0], 3, "all three units paid {{R}}");

    let mut need_four = [0u8; 8];
    need_four[2] = 2;
    need_four[3] = 2;
    assert!(
        plan_flex(&s, &need_four, 0).is_none(),
        "3-unit bucket cannot pay 4 pips"
    );
}

/// `Flex::push_counted` merges matching `(key, mask)` units up to `u8::MAX`
/// (255), refuses the 256th without modifying the bucket, ignores typeless
/// masks (CR 106.5), and refuses a 41st distinct `(key, mask)` bucket.
#[test]
fn push_counted_caps_bucket_at_255_and_distinct_buckets_at_flex() {
    let key = mana::key(0, 0, mana::GENERIC);
    let mut f = Flex::NONE;
    assert!(f.push_counted(key, 0));
    assert!(f.push_counted(key, 0xC0));
    assert_eq!(f.len, 0);

    for expected in 1..=u8::MAX {
        // Different type nibbles normalise to NO_TYPE and merge into bucket 0.
        let k = mana::key(0, expected % 6, mana::GENERIC);
        assert!(f.push_counted(k, (1 << 2) | (1 << 3)));
        assert_eq!((f.len, f.counts[0]), (1, expected));
    }
    let at_cap = f;
    assert!(!f.push_counted(key, (1 << 2) | (1 << 3)));
    assert_eq!(f, at_cap, "256th unit in one bucket leaves Flex unchanged");

    // 40 distinct masks fill FLEX; a 41st distinct mask is refused.
    let mut distinct = Flex::NONE;
    let mut masks = (0u8..64).filter(|m| m.count_ones() >= 2);
    for _ in 0..FLEX {
        let m = masks.next().unwrap();
        assert!(distinct.push_counted(key, m));
    }
    assert_eq!(usize::from(distinct.len), FLEX);
    let before = distinct;
    let extra = masks.next().unwrap();
    assert!(!distinct.push_counted(key, extra));
    assert_eq!(
        distinct, before,
        "41st distinct bucket leaves Flex unchanged"
    );
}
