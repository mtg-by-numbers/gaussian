//! Last-known information for a departed damage source and for a departed
//! commander (CR 113.7a, 608.2h, 903.3, 903.3d): a resolving spell that
//! destroys its own target and then damages through the saved reference reads
//! the target's characteristics from the `Resolve` frame's LKI tail, and a
//! departed commander still answers a filter's commander atom because a
//! physical card's slot keeps its marker through every zone change (CR 903.3).
//!
//! Every engine call runs with the allocation guard armed.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, SORCERY};
use gx_core::act::{self, ActError};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::damage;
use gx_core::legal::{arg_of, operand::OBJECT_BASE};
use gx_prog::filter::{Atom, Clause, Filter, MAX_WORDS, atom, cmp, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{On, Spell, Target, Timing, Trigger, seat, this};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::kw;
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// The commander index a slot's marker names (`cmdr & 3 == 1`, CR 903.3).
const CMDR_MARK: u8 = 1;
/// The signature zone bit of the battlefield (`zone_code`'s order, 02-signature `zones`).
const ZONE_BIT_BF: u8 = 1 << gx_core::exec::zone_code::BATTLEFIELD;
/// Protection from red (CR 702.16a): the colour byte's red bit.
const FROM_RED: u8 = 1 << 3;

const WATCH_RED: u16 = 40; // enchantment: a red creature deals damage -> its controller gains 1
const WATCH_CMDR: u16 = 41; // enchantment: a commander deals damage -> its controller gains 1
const WATCH_DIE: u16 = 42; // enchantment: one or more commanders die -> gain 1 per member
const BLOW: u16 = 43; // sorcery {0}: destroy target creature, then it deals 2 to an opponent
const WARD_BLOW: u16 = 44; // sorcery {0}: destroy target creature, then it deals 2 to a second target creature
const RED_HOUND: u16 = 45; // red 2/2 creature with lifelink
const GREEN_WARD: u16 = 46; // green 2/4 creature with protection from red
const PLAIN_UNIT: u16 = 47; // 2/2 creature

const RT_WATCH_RED: u16 = 201;
const RT_WATCH_CMDR: u16 = 202;
const RT_WATCH_DIE: u16 = 203;
const RT_BLOW: u16 = 204;
const RT_WARD_BLOW: u16 = 205;

/// "Target creature".
const ONE_CREATURE: [Target; 1] = [Target::plain(ZONE_BIT_BF, CREATURE, false)];
/// "Two target creatures".
const TWO_CREATURES: [Target; 2] = [
    Target::plain(ZONE_BIT_BF, CREATURE, false),
    Target::plain(ZONE_BIT_BF, CREATURE, false),
];

/// A creature filter holding one [`atom::COMMANDER`] atom (CR 903.3).
fn commander_filter() -> Filter {
    let mut f = Filter::ANY;
    let mask = u128::from(CREATURE) << sig::TYPES;
    f.clauses[0] = Clause {
        mask,
        want: mask,
        patch: 0,
    };
    f.n = 1;
    f.atoms[0] = Atom {
        kind: atom::COMMANDER,
        cmp: cmp::EQ,
        value: 1,
        clauses: 1,
    };
    f.atoms_n = 1;
    f.with_reads()
}

/// A creature filter on red (CR 105.2).
fn red_creature_filter() -> Filter {
    let mut f = Filter::ANY;
    let mask = u128::from(CREATURE) << sig::TYPES | u128::from(FROM_RED) << sig::COLOURS;
    f.clauses[0] = Clause {
        mask,
        want: mask,
        patch: 0,
    };
    f.n = 1;
    f.with_reads()
}

/// The resolving event group's members that pass [`commander_filter`]
/// (CR 603.2c, 903.3d): the `EVENT_GROUP` atom selects the group, the
/// commander atom tests each member.
fn commander_group_filter() -> Filter {
    let mut f = Filter::EVENT_GROUP;
    f.atoms[1] = Atom {
        kind: atom::COMMANDER,
        cmp: cmp::EQ,
        value: 1,
        clauses: 0xff,
    };
    f.atoms_n = 2;
    f.with_reads()
}

struct Book {
    watch: [Op; 4],
    watch_n: usize,
    watch_die: [Op; 6],
    watch_die_n: usize,
    blow: [Op; 8],
    blow_n: usize,
    ward_blow: [Op; 8],
    ward_blow_n: usize,
    consts: [u32; MAX_WORDS],
    consts_n: usize,
}

impl Book {
    fn new() -> Self {
        let mut watch = [Op::ZERO; 4];
        let watch_n = assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut watch).expect("watch");
        let mut watch_die = [Op::ZERO; 6];
        let watch_die_n = assemble(
            "COUNT r0, #0\nGAIN_LIFE ctx.controller, r0\nRET",
            &mut watch_die,
        )
        .expect("watch_die");
        let mut blow = [Op::ZERO; 8];
        let blow_n = assemble(
            "LOAD r2, #1\nLOAD r3, r0\nDESTROY r0\nDEAL_DAMAGE r3, r2, #2\nRET",
            &mut blow,
        )
        .expect("blow");
        let mut ward_blow = [Op::ZERO; 8];
        let ward_blow_n = assemble(
            "LOAD r3, r0\nDESTROY r0\nDEAL_DAMAGE r3, r1, #2\nRET",
            &mut ward_blow,
        )
        .expect("ward_blow");
        let mut consts = [0u32; MAX_WORDS];
        let consts_n = commander_group_filter().encode(&mut consts);
        Self {
            watch,
            watch_n,
            watch_die,
            watch_die_n,
            blow,
            blow_n,
            ward_blow,
            ward_blow_n,
            consts,
            consts_n,
        }
    }

    fn consts(&self) -> &[u32] {
        &self.consts[..self.consts_n]
    }

    fn trig_of(&self, rt: u16) -> Option<Trigger<'_>> {
        let (on, this, filter, kind) = match rt {
            RT_WATCH_RED => (On::Damage, this::ANY, red_creature_filter(), 0),
            RT_WATCH_CMDR => (On::Damage, this::ANY, commander_filter(), 1),
            RT_WATCH_DIE => (
                On::Die,
                this::ANY | this::BATCH | this::GROUP,
                Filter::ANY,
                2,
            ),
            _ => return None,
        };
        let (ops, regs): (&[Op], u8) = match kind {
            0 | 1 => (&self.watch[..self.watch_n], 0),
            _ => (&self.watch_die[..self.watch_die_n], 1),
        };
        Some(Trigger {
            on,
            seat: seat::ANY,
            this,
            filter,
            effect: Spell {
                ops,
                consts: self.consts(),
                routine: rt,
                regs,
                ..Spell::EMPTY
            },
        })
    }

    fn spell_of(&self, rt: u16) -> Option<Spell<'_>> {
        let (targets, ops, n, regs) = match rt {
            RT_BLOW => (&ONE_CREATURE[..], &self.blow, self.blow_n, 0),
            RT_WARD_BLOW => (&TWO_CREATURES[..], &self.ward_blow, self.ward_blow_n, 0),
            _ => return None,
        };
        Some(Spell {
            cost: [0; 8],
            targets,
            timing: Timing::Instant,
            ops: &ops[..n],
            consts: &[],
            regs,
            routine: rt,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            WATCH_RED | WATCH_CMDR | WATCH_DIE => Face {
                types: ENCHANTMENT,
                name,
                ..Face::default()
            },
            BLOW | WARD_BLOW => Face {
                types: SORCERY,
                name,
                ..Face::default()
            },
            RED_HOUND => Face {
                types: CREATURE,
                colours: FROM_RED,
                power: 2,
                toughness: 2,
                keywords: kw::LIFELINK,
                name,
                ..Face::default()
            },
            GREEN_WARD => Face {
                types: CREATURE,
                colours: 1 << 4,
                power: 2,
                toughness: 4,
                keywords: kw::PROTECTION,
                protection: FROM_RED,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn part(&self, _routine: u16, _i: u8) -> Option<Part> {
        None
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if i != 0 {
            return None;
        }
        match card {
            WATCH_RED => self.trig_of(RT_WATCH_RED),
            WATCH_CMDR => self.trig_of(RT_WATCH_CMDR),
            WATCH_DIE => self.trig_of(RT_WATCH_DIE),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.trig_of(routine)
    }

    fn trigger_batch(&self, routine: u16) -> bool {
        routine == RT_WATCH_DIE
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        match card {
            BLOW => self.spell_of(RT_BLOW),
            WARD_BLOW => self.spell_of(RT_WARD_BLOW),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell_of(routine)
    }
}

/// A four-seat game over `deck`, with a quiet journal (`NoJournal`) and no log.
struct World<'a> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a Book,
}

impl<'a> World<'a> {
    fn new(book: &'a Book, deck: &'a [u16]) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [deck, deck, deck, deck];
        let mut log = ();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .expect("start");
        Self { g, d, x, book }
    }

    fn step(&mut self) -> Outcome {
        step::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step")
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        self.apply_tag(d.tag, i)
    }

    fn apply_tag(&mut self, tag: u32, i: u16) -> Outcome {
        apply::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
            tag,
            i,
        )
        .expect("apply")
    }

    fn decision(o: Outcome) -> Decision {
        match o {
            Outcome::Decision(d) => d,
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    fn apply_zero(&mut self, tag: u32) -> Decision {
        Self::decision(self.apply_tag(tag, 0))
    }

    /// Steps to main phase 1 of the active seat; returns (active, next).
    fn main1(&mut self) -> (u8, u8) {
        let mut d = Self::decision(self.step());
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1 {
                let s0 = self.g.turn_plan.active;
                return (s0, (s0 + 1) % 4);
            }
            d = self.apply_zero(d.tag);
        }
        panic!("drive limit reached");
    }

    fn act_evs(&mut self, evs: &[Event]) -> Result<(), ActError> {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &mut pcx, evs, &[], &[])
            .map(|_| ())
    }

    /// Puts `card` onto the battlefield under `owner`.
    fn spawn(&mut self, owner: u8, card: u16, token: bool) -> ObjRef {
        let bf = zone::battlefield(n4::N);
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let mut ev = Event::zone_move(0, slot as u32, pack_dest(bf, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | (u32::from(owner) << 24));
        if token {
            ev = ev.with_flags(gx_state::event::emit::CREATE_TOKEN);
        }
        self.act_evs(&[ev]).expect("spawn");
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    /// Marks slot `o`'s card as its seat's commander (CR 903.3) via `Designate`
    /// so `Derived` (`facet::DESIGNATION`) refreshes its signature commander bit.
    fn mark_commander(&mut self, o: ObjRef) {
        let ev = Event::new(gx_state::event::EventKind::Designate, 0)
            .with_a(o.to_u32())
            .with_c(
                u32::from(gx_state::event::designation::COMMANDER) | (u32::from(CMDR_MARK) << 8),
            );
        gx_state::event::emit::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &ev, &[])
            .expect("designate commander");
    }

    fn pending_count(&mut self) -> usize {
        let r = self.g.regions();
        (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    /// Puts every pending trigger on the stack and drains it (CR 603.3b).
    fn drain(&mut self) -> Decision {
        let mut d = Self::decision(self.step());
        for _ in 0..64 {
            if self.stack_len() == 0 && self.pending_count() == 0 {
                return d;
            }
            d = self.apply_zero(d.tag);
        }
        panic!("stack did not drain");
    }

    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }

    fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }

    fn damage(&self, o: ObjRef) -> u16 {
        self.g.slots[usize::from(o.slot)].damage
    }

    /// Moves `o` to its owner's graveyard (CR 701.8a).
    fn destroy(&mut self, o: ObjRef) -> Result<(), ActError> {
        let owner = self.g.slots[usize::from(o.slot)].owner() as usize;
        let ev = Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::graveyard(owner), Pos::Top),
            Cause::Destroy,
        );
        self.act_evs(&[ev])
    }

    /// Passes (entry 0) until a priority decision that lists a cast.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}");
            };
            if d.kind == DecisionKind::Priority && d.count > 1 {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    /// The candidate of `t` whose operand is `want` (`OBJECT_BASE` + a slot).
    fn choose(&mut self, t: &Decision, want: u32) -> u16 {
        (0..t.count)
            .find(|&i| arg_of(self.code(t, i)) == want)
            .unwrap_or_else(|| panic!("no candidate {want}"))
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, self.book, &mut *self.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let f = cx.frame(posing).expect("frame");
        gx_core::legal::nth(&mut cx, f, d.kind, u32::from(i)).expect("candidate")
    }

    /// Applies `0` until a priority decision with an empty stack.
    fn resolve(&mut self, mut d: Decision) -> Decision {
        for _ in 0..64 {
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return d;
            }
            d = Self::decision(self.apply(&d, 0));
        }
        panic!("the resolution never ended");
    }

    /// Casts the offered spell at `target` and resolves it.
    fn finish_cast(&mut self, d: Decision, target: ObjRef) {
        let t = Self::decision(self.apply(&d, 1));
        let i = self.choose(&t, OBJECT_BASE + u32::from(target.slot));
        let p = Self::decision(self.apply(&t, i));
        let _ = self.resolve(p);
    }

    /// Casts the offered two-target spell at `first` then `second`.
    fn finish_cast2(&mut self, d: Decision, first: ObjRef, second: ObjRef) {
        let t0 = Self::decision(self.apply(&d, 1));
        let i0 = self.choose(&t0, OBJECT_BASE + u32::from(first.slot));
        let t1 = Self::decision(self.apply(&t0, i0));
        let i1 = self.choose(&t1, OBJECT_BASE + u32::from(second.slot));
        let p = Self::decision(self.apply(&t1, i1));
        let _ = self.resolve(p);
    }
}

const DECK_BLOW: [u16; 20] = [BLOW; 20];
const DECK_WARD_BLOW: [u16; 20] = [WARD_BLOW; 20];

/// CR 113.7a, 608.2h, 903.3: a commander that has left the battlefield still
/// dealt the damage, and a trigger filtering on its source by the commander
/// atom reads the LKI row the resolving stack object holds - the marker stays
/// on the card's slot across the zone change.
#[test]
fn departed_commander_source_matches_commander_damage_trigger() {
    let book = Book::new();
    let mut w = World::new(&book, &DECK_BLOW);
    let cmdr = w.spawn(2, PLAIN_UNIT, false);
    w.mark_commander(cmdr);
    w.spawn(3, WATCH_CMDR, false);
    let d = w.until_cast();
    let armed = gx_alloc::check::arm();
    w.finish_cast(d, cmdr);
    assert_eq!(
        w.zone_of(cmdr),
        zone::graveyard(2),
        "the commander left before the damage"
    );
    assert_eq!(w.life(1), 18, "the damage still lands");
    assert_eq!(
        w.life(3),
        21,
        "the trigger fired and its controller gained 1"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 603.2c, 608.2h, 903.3d: a batch trigger counting its event group with the
/// commander atom counts the commander that died, read from the member's LKI
/// row.
#[test]
fn departed_commander_in_event_group_matches_commander_filter() {
    let book = Book::new();
    let mut w = World::new(&book, &DECK_BLOW);
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_DIE, false);
    let cmdr = w.spawn(s1, PLAIN_UNIT, false);
    w.mark_commander(cmdr);
    w.destroy(cmdr).expect("the commander dies");

    let armed = gx_alloc::check::arm();
    assert_eq!(w.pending_count(), 1);
    let _ = w.drain();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.life(usize::from(s0)),
        21,
        "the group holds one departed commander"
    );
}

/// CR 903.3a, 707.2, 608.2h: a token copy of a commander is not a card, so its
/// LKI row names no slot and the commander atom never passes for it.
#[test]
fn departed_commander_token_copy_does_not_match_commander_filter() {
    let book = Book::new();
    let mut w = World::new(&book, &DECK_BLOW);
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_CMDR, false);
    let copy = w.spawn(s1, PLAIN_UNIT, true);
    w.g.slots[usize::from(copy.slot)].cmdr = CMDR_MARK;
    w.g.slots[usize::from(copy.slot)].status |= status::COPY;
    w.destroy(copy).expect("the token copy leaves");

    let armed = gx_alloc::check::arm();
    w.act_evs(&[damage(copy.to_u32(), u32::from(s0), 2, false)])
        .expect("damage");
    assert_eq!(w.pending_count(), 0, "a token copy is no commander");
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.life(usize::from(s0)), 18, "the damage still lands");
}

/// CR 608.2h, 120.3, 702.15b, 702.16e: a resolving spell that destroys its own
/// target and then deals damage through the saved reference reads the target's
/// last known information - so lifelink gains life, a source-filtered damage
/// trigger fires, and protection from red prevents the damage.
#[test]
fn departed_target_damage_source_reads_target_lki_for_lifelink_protection_and_triggers() {
    // Against an opponent's seat: lifelink and the red-creature trigger.
    let book = Book::new();
    let mut w = World::new(&book, &DECK_BLOW);
    let hound = w.spawn(2, RED_HOUND, false);
    w.spawn(3, WATCH_RED, false);
    let d = w.until_cast();
    let armed = gx_alloc::check::arm();
    w.finish_cast(d, hound);
    assert_eq!(
        w.zone_of(hound),
        zone::graveyard(2),
        "DESTROY moved the target"
    );
    assert_eq!(w.life(2), 22, "lifelink: its controller gains 2");
    assert_eq!(w.life(3), 21, "the red-creature trigger fired");
    assert_eq!(armed.disarm(), 0);

    // Against a creature with protection from red: the damage is prevented.
    let mut w2 = World::new(&book, &DECK_WARD_BLOW);
    let hound2 = w2.spawn(2, RED_HOUND, false);
    let ward = w2.spawn(3, GREEN_WARD, false);
    let d2 = w2.until_cast();
    let armed = gx_alloc::check::arm();
    w2.finish_cast2(d2, hound2, ward);
    assert_eq!(
        w2.zone_of(hound2),
        zone::graveyard(2),
        "DESTROY moved the source"
    );
    assert_eq!(
        w2.damage(ward),
        0,
        "702.16e: protection from red prevents the damage"
    );
    assert_eq!(armed.disarm(), 0);
}
