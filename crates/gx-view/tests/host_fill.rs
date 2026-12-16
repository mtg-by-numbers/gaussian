//! Host-facts filling (`chars::fill_worn` and `fill_worn_walk`; CR 301.5, 303.4,
//! 613.1b, 613.1d, 613.8, 702.26b): reads the live unphased battlefield host's
//! current card types, controller and attacking status into `Candidate::host`,
//! and allocates nothing.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND, PLANESWALKER};
use gx_prog::filter::{self as pf, Atom, FilterCx, atom, atom::host, cmp};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;

/// 1 creature, 2 land, 3 artifact, 4 enchantment, 5 planeswalker, 10 Aura,
/// 14 layer-4 land-animation, 15 layer-2 control Aura, 16 HOST-scoped flying grant.
struct Prog;

const S14: [Static; 1] = [Static { routine: 14, parts: 1, zones: 0 }];
const S15: [Static; 1] = [Static { routine: 15, parts: 1, zones: 0 }];
const S16: [Static; 1] = [Static { routine: 16, parts: 1, zones: 0 }];

const HOST_CREATURE: pf::Filter = {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom { kind: atom::HOST, cmp: cmp::EQ, value: host::CREATURE as i16, clauses: 0xff };
    f.atoms_n = 1;
    f.with_needs()
};

fn host_filter(op: u8, mask: u8) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom { kind: atom::HOST, cmp: op, value: i16::from(mask), clauses: 0xff };
    f.atoms_n = 1;
    f.with_reads()
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let name = u32::from(card);
        let mk = |types, attach, pt: (i16, i16)| Face {
            types,
            attach,
            power: pt.0,
            toughness: pt.1,
            name,
            ..Face::default()
        };
        match card {
            1 => mk(CREATURE, 0, (2, 2)),
            2 => mk(LAND, 0, (0, 0)),
            3 => mk(ARTIFACT, 0, (0, 0)),
            4 => mk(ENCHANTMENT, 0, (0, 0)),
            5 => mk(PLANESWALKER, 0, (0, 0)),
            10 | 15 => mk(ENCHANTMENT, attach::AURA, (0, 0)),
            _ => mk(ENCHANTMENT, 0, (0, 0)),
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card { 14 => &S14, 15 => &S15, 16 => &S16, _ => &[] }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let fl = |types_any, other| Filter {
            self_only: false, types_any, ctl: Rel::Any, other, attached: false,
        };
        let mk = |layer, op, arg, filter| Part {
            ext: 0, layer, op, arg, p: 0, t: 0, from_regs: false, cda: false, filter,
        };
        Some(match (routine, i) {
            (14, 0) => mk(layer::L4, Op::AddTypes, u64::from(CREATURE), fl(LAND, false)),
            (15, 0) => mk(layer::L2, Op::Control, Part::EFFECT_CONTROLLER, Filter::ATTACHED),
            (16, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, fl(ENCHANTMENT, true)),
            _ => return None,
        })
    }

    fn has_part_filters(&self) -> bool { true }
    fn part_filter(&self, r: u16, p: u8) -> Option<&pf::Filter> {
        (r == 16 && p == 0).then_some(&HOST_CREATURE)
    }
}

struct Game { g: Box<St>, d: Box<Dv>, w: Box<Scratch> }

impl Game {
    fn new() -> Self {
        Self { g: Box::new(St::EMPTY), d: Box::new(Dv::ZERO), w: Box::new(Scratch::ZERO) }
    }
    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }
    fn create(&mut self, slot: u32, card: u32, owner: u32) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(Event::zone_move(0, slot, to, Cause::Create).with_b(card | owner << 24));
    }
    fn attach(&mut self, att: u16, host_slot: u16) {
        let (a, h) = (self.g.obj(att).unwrap().to_u32(), self.g.obj(host_slot).unwrap().to_u32());
        self.em(Event::new(EventKind::Attach, 0).with_a(a).with_b(h));
    }
    fn pull(&mut self) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0, "pull allocated");
    }
    fn matches(&self, slot: usize, f: &pf::Filter, controller: u8) -> bool {
        let (v, obj) = (self.d.view(), self.g.obj(slot as u16).unwrap().to_u32());
        let e = chars::get(&v, slot).expect("entry");
        let mut c = chars::candidate(&Prog, &e, obj, f, self.g.slots.get(slot));
        let st = (&self.g.slots[..], &self.g.counter_spill[..]);
        chars::fill_worn(&mut c, f, (&v, &Prog), st, (slot, controller));
        pf::test(f, &c, &FilterCx { controller, ..FilterCx::default() })
    }
}

#[test]
fn fills_types_attacking_unattached_player_and_phased_out() {
    let mut x = Game::new();
    for (s, card, seat) in [(0, 1, 0), (1, 2, 0), (2, 3, 1), (3, 4, 2), (4, 5, 3)] {
        x.create(s, card, seat);
        x.create(10 + s, 10, 0);
        x.attach((10 + s) as u16, s as u16);
    }
    x.create(15, 10, 0); // unattached Aura
    x.create(16, 1, 1); // attacking creature, seat 1
    x.create(17, 10, 0);
    x.attach(17, 16);
    x.g.slots[16].status |= gx_state::zone::status::ATTACKING;
    x.create(18, 10, 0); // Aura attached to player seat 0
    let a18 = x.g.obj(18).unwrap().to_u32();
    x.em(Event::new(EventKind::Attach, 0).with_a(a18).with_b(gx_state::event::emit::player_host(0).to_u32()));
    x.pull();

    for (aura, bit) in [(10, host::CREATURE), (11, host::LAND), (12, host::ARTIFACT), (13, host::ENCHANTMENT), (14, host::PLANESWALKER)] {
        assert!(x.matches(aura, &host_filter(cmp::EQ, bit), 0), "aura {aura}");
        assert!(!x.matches(15, &host_filter(cmp::EQ, bit), 0), "unattached");
    }
    assert!(x.matches(17, &host_filter(cmp::EQ, host::CREATURE | host::OPPONENT | host::ATTACKING), 0));
    assert!(!x.matches(10, &host_filter(cmp::EQ, host::CREATURE | host::ATTACKING), 0));
    for bit in [host::CREATURE, host::YOU, host::OPPONENT] {
        assert!(!x.matches(18, &host_filter(cmp::EQ, bit), 0), "player host");
    }

    // Phased-out host is treated as not existing (CR 702.26b).
    let o0 = x.g.obj(0).unwrap().to_u32();
    x.em(Event::new(EventKind::PhaseOut, 0).with_a(o0));
    x.pull();
    assert!(!x.matches(10, &host_filter(cmp::EQ, host::CREATURE), 0));
    assert!(!x.matches(10, &host_filter(cmp::EQ, host::YOU), 0));

    // A filter without HOST leaves Candidate::host at 0.
    let (v, obj) = (x.d.view(), x.g.obj(11).unwrap().to_u32());
    let mut c = chars::candidate(&Prog, &chars::get(&v, 11).unwrap(), obj, &pf::Filter::ANY, x.g.slots.get(11));
    chars::fill_worn(&mut c, &pf::Filter::ANY, (&v, &Prog), (&x.g.slots, &x.g.counter_spill), (11, 0));
    assert_eq!(c.host, 0);
}

#[test]
fn layer_changed_host_type_and_controller_follow_chars() {
    let mut x = Game::new();
    x.create(0, 2, 0); // land, seat 0
    x.create(1, 1, 1); // creature, seat 1
    x.create(2, 10, 0);
    x.create(3, 10, 0);
    x.attach(2, 0);
    x.attach(3, 1);
    x.pull();

    let on_cr = host_filter(cmp::EQ, host::CREATURE);
    let your_cr = host_filter(cmp::EQ, host::CREATURE | host::YOU);
    let opp_cr = host_filter(cmp::EQ, host::CREATURE | host::OPPONENT);
    assert!(!x.matches(2, &on_cr, 0));
    assert!(!x.matches(3, &your_cr, 0));
    assert!(x.matches(3, &opp_cr, 0));
    assert!(x.matches(3, &your_cr, 1));

    // Layer-4 land animation (CR 613.1d): land host becomes a creature.
    x.create(4, 14, 0);
    x.pull();
    assert!(x.matches(2, &on_cr, 0));
    assert!(x.matches(2, &host_filter(cmp::EQ, host::LAND | host::CREATURE | host::YOU), 0));

    // Layer-2 control change (CR 613.1b): seat 0 steals seat 1's creature.
    x.create(5, 15, 0);
    x.attach(5, 1);
    x.pull();
    assert!(x.matches(3, &your_cr, 0));
    assert!(!x.matches(3, &opp_cr, 0));
}

#[test]
fn fill_worn_walk_sees_layer4_host_type_in_same_walk() {
    let mut x = Game::new();
    x.create(0, 2, 0);
    x.create(1, 10, 0);
    x.attach(1, 0);
    x.create(2, 16, 0); // static: enchantments attached to creatures gain flying
    x.pull();
    assert!(!chars::has(&chars::get(&x.d.view(), 1).unwrap(), kw::FLYING));

    // Layer-4 land animation in the same walk (CR 613.8).
    x.create(3, 14, 0);
    x.pull();
    assert!(chars::has(&chars::get(&x.d.view(), 1).unwrap(), kw::FLYING));
}
