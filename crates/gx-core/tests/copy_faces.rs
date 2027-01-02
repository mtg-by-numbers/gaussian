//! `gx-core::exec` token, copy and face ops (11 "Algorithms", "Legality
//! checks on face events"; CR 111.2, 111.4, 707.2, 707.2b, 708.2, 708.8,
//! 712.12a, 712.15, 701.27d, 701.27e, 613.7g), and the `chars` layer-0 and
//! layer-1 values they lead to. Zero allocations while a routine runs.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT, SORCERY};
use gx_core::act;
use gx_core::exec::{Context, Done, Exec, ExecError, Routine, Work};
use gx_prog::copy::{self as copy_ex, CopyExcept, flag as copy_flag};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, assemble};
use gx_state::event::emit::{CREATE_PATCH, CREATE_TOKEN, patch_to_words};
use gx_state::event::verify::PatchRefs;
use gx_state::event::{Event, EventKind as K, emit, emit_batch};
use gx_state::event::{Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op as CeOp, Part, Program, Static, copy_val, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx};

const GOBLIN: u16 = 1;
const ZOMBIE: u16 = 2;
const SPIRIT: u16 = 3;
const WHITE: u8 = 1;
const BLACK: u8 = 4;
const RED: u8 = 8;
const LEGENDARY: u8 = 2;
const COLOURLESS: u8 = 32;
const HASTE: u64 = gx_view::chars::kw::HASTE;

/// Card 7: a 1/1 whose back face (1) is a 3/3. Card 8: a 4/5 with no back.
/// Card 9: a 2/2 whose back face is a sorcery (02-signature bit 13).
/// Card 10: a 2/2 whose back face is a phenomenon (bit 9): not an instant
/// or sorcery, so not refused by 701.27e. Card 16: a flip card, a 1/2 whose lower half is a 3/4.
struct Faces;

impl Program for Faces {
    fn face(&self, card: u16, face: u8) -> Face {
        let c = |p: i16, t: i16, types: u16| Face {
            types,
            power: p,
            toughness: t,
            name: u32::from(card) * 16 + u32::from(face) + 1,
            ..Face::default()
        };
        match (card, face) {
            (7, 0) => c(1, 1, 1 << 3),
            (7, 1) => c(3, 3, 1 << 3),
            (8, 0) => c(4, 5, 1 << 3),
            (9, 0) => c(2, 2, 1 << 3),
            (9, 1) => c(0, 0, 1 << 13),
            (10, 0) => c(2, 2, 1 << 3),
            (10, 1) => c(0, 0, 1 << 3 | 1 << 9),
            (11, 0) => c(0, 0, INSTANT),
            (12, 0) => c(0, 0, SORCERY),
            (13, 0) => Face { colours: RED, mana_value: 3, ..c(2, 3, 1 << 3) },
            (14, 0) => Face { supertypes: LEGENDARY, ..c(0, 0, 1) },
            (15, 0) => c(2, 2, 1 << 3),
            (15, 1) => c(4, 2, 1 << 3),
            (16, 0) => c(1, 2, 1 << 3),
            (16, 1) => c(3, 4, 1 << 3),
            _ => Face::default(),
        }
    }
    fn layout(&self, card: u16) -> u8 {
        use gx_view::ce::part::layout;
        match card {
            7 | 9 | 10 | 15 => layout::TRANSFORMING,
            16 => layout::FLIP,
            _ => layout::NORMAL,
        }
    }
    fn subtypes(&self, card: u16, _: u8) -> gx_prog::filter::Subtypes {
        [if card == 13 { GOBLIN } else { 0 }, 0, 0, 0, 0, 0]
    }
    fn subtype_types(&self, id: u16) -> u16 {
        u16::from(matches!(id, GOBLIN | ZOMBIE | SPIRIT)) << 3
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == 99 && part == 0).then_some(Part {
            layer: layer::L1A, op: CeOp::Copy, filter: Filter::default(),
            arg: 0, p: 6, t: 7, from_regs: true, cda: false, ext: 0,
        })
    }
    fn copy_except(&self, id: u16) -> CopyExcept {
        let mk = |flags, colours, (power, toughness), sub| CopyExcept {
            flags, colours, power, toughness, add_subtypes: [sub, 0, 0, 0, 0, 0], ..CopyExcept::NONE
        };
        let (sc, sp, nc) = (copy_flag::SET_COLOURS, copy_flag::SET_PT, copy_flag::NO_COST);
        match id {
            1 => mk(sc | sp | nc, BLACK, (4, 4), ZOMBIE),
            2 => mk(sc | nc, WHITE, (0, 0), ZOMBIE),
            3 => mk(sc, WHITE, (0, 0), SPIRIT),
            // An artifact becomes a 4/4 artifact creature Zombie.
            4 => CopyExcept { add_types: CREATURE, ..mk(sp, 0, (4, 4), ZOMBIE) },
            // Not legendary, and it has haste.
            5 => CopyExcept { remove_supertypes: LEGENDARY, add_keywords: HASTE, ..CopyExcept::NONE },
            _ => CopyExcept::NONE,
        }
    }
}

type St = n4::Store;
type Dv = n4::Derived;

/// Counts emitted rows by kind and remembers each row's batch id.
struct Count {
    kinds: [u32; 128],
    batches: [u16; 64],
    rows: usize,
}

impl Count {
    fn new() -> Self {
        Self {
            kinds: [0; 128],
            batches: [0; 64],
            rows: 0,
        }
    }
    fn of(&self, k: K) -> u32 {
        self.kinds[k as usize]
    }
}

impl FullLog for Count {
    fn append(&mut self, ev: &Event) {
        self.kinds[(ev.kind & 0x7f) as usize] += 1;
        if self.rows < 64 {
            self.batches[self.rows] = ev.batch;
        }
        self.rows += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

/// A tape of queued `Chance` values and shuffle orders.
struct Queue {
    values: [u32; 8],
    order: [u16; 8],
    at: usize,
}

impl ChanceSource for Queue {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        let v = self.values[self.at];
        self.at += 1;
        if v < bound {
            Ok(v)
        } else {
            Err(ChanceError::BadResult { draw: 0 })
        }
    }
    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        order.copy_from_slice(&self.order[..order.len()]);
        Ok(())
    }
}

fn tape() -> Queue {
    Queue {
        values: [0; 8],
        order: [0; 8],
        at: 0,
    }
}

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    /// The derive walk's `Scratch` (D2).
    x: Box<gx_state::scratch::n4::Scratch>,
    log: Count,
    next: u16,
    card_id: u16,
    source: u32,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Count::new(),
            next: 0,
            card_id: 7,
            source: 0,
        }
    }

    /// Brings card `card` owned by `owner` into zone `to`; returns its ObjRef.
    fn card(&mut self, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(u32::from(self.card_id) | (owner as u32) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Count::new(), &ev, &[]);
        r.unwrap()
    }

    fn bf(&mut self, owner: u8) -> ObjRef {
        self.card(owner, zone::battlefield(4))
    }

    /// Runs `text` with `regs` preloaded, armed: asserts zero allocations.
    fn run_with<C: ChanceSource>(
        &mut self,
        text: &str,
        regs: &[u32],
        chance: &mut C,
    ) -> Result<(Done, [u32; 8]), ExecError> {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[3, 40],
        };
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 128];
        let armed = gx_alloc::check::arm();
        let mut ctx = Context::seats(0, 0);
        ctx.slots[Ctx::Source as usize] = self.source;
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Faces, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let r = ex.run::<Full, dyn FullLog, St, C>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            chance,
            &routine,
            1000,
        );
        let out = ex.regs.r;
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.map(|d| (d, out))
    }

    fn run(&mut self, text: &str, regs: &[u32]) -> Result<(Done, [u32; 8]), ExecError> {
        self.run_with(text, regs, &mut tape())
    }

    fn live(&self, r: ObjRef) -> bool {
        self.g.resolve(r).is_some()
    }
}

impl Game {
    fn ch(&mut self, r: ObjRef) -> gx_state::store::d06_layers::ChEntry {
        gx_view::chars::pull(&*self.g, &mut *self.d, &Faces, &mut *self.x).unwrap();
        gx_view::chars::get(&gx_view::derive::Buffer::view(&*self.d), r.slot as usize).unwrap()
    }

    fn chars(&mut self, r: ObjRef) -> (i16, i16, u32) {
        let e = self.ch(r);
        (e.power, e.toughness, e.copy)
    }
}

/// CR 111.2, 111.4: a token of card 8 is the creator's, on the battlefield,
/// with that card's values; the register holds the new object.
#[test]
fn create_token_makes_the_creators_token() {
    let mut t = Game::new();
    t.next = 4;
    let (_, regs) = t.run("CREATE_TOKEN r0, #8, r1", &[0, 1]).unwrap();
    let tok = ObjRef::from_u32(regs[0]);
    assert!(t.live(tok));
    let s = t.g.slots[tok.slot as usize];
    assert_eq!(s.zone, zone::battlefield(4));
    assert_eq!((s.owner(), s.controller()), (1, 1));
    assert_ne!(s.status & status::TOKEN, 0);
    assert_eq!(t.chars(tok).0, 4);
}

/// CR 707.2, 707.2b: a token copy takes the source's copiable values at
/// the time it is made; a later face change of the source does not reach it.
#[test]
fn token_copy_snapshots_the_copiable_values() {
    let mut t = Game::new();
    let src = t.bf(0);
    t.run("SET_FACE r0, #0, #0", &[src.to_u32()]).unwrap();
    assert_eq!(t.chars(src).0, 3);
    t.next = 5;
    let (_, regs) = t
        .run("CREATE_TOKEN_COPY r1, r0, ctx.controller", &[src.to_u32()])
        .unwrap();
    let tok = ObjRef::from_u32(regs[1]);
    assert_eq!(t.chars(tok).0, 3, "the copy is the back face");
    t.run("SET_FACE r0, #0, #0", &[src.to_u32()]).unwrap();
    assert_eq!(t.chars(src).0, 1);
    assert_eq!(t.chars(tok).0, 3, "707.2b: the copy did not change");
}

/// CR 712.15, 613.7g: transforming keeps the object and gives it a new
/// timestamp; transforming again shows the front.
#[test]
fn transform_keeps_the_object_with_a_new_stamp() {
    let mut t = Game::new();
    let a = t.bf(0);
    let ts = t.g.slots[a.slot as usize].timestamp;
    t.run("SET_FACE r0, #0, #0", &[a.to_u32()]).unwrap();
    assert!(t.live(a), "same object");
    let s = t.g.slots[a.slot as usize];
    assert_eq!(s.face, 1);
    assert!(s.timestamp > ts);
    assert_eq!(t.chars(a).0, 3);
    t.run("SET_FACE r0, #0, #0", &[a.to_u32()]).unwrap();
    assert_eq!(t.chars(a).0, 1);
}

/// CR 712.12a, 701.27d, 701.27e: a face-down permanent, a card with no
/// back face and a card whose back is a sorcery do not transform.
#[test]
fn refused_transforms_emit_nothing() {
    let mut t = Game::new();
    let down = t.bf(0);
    t.g.slots[down.slot as usize].status |= status::FACE_DOWN;
    t.card_id = 8;
    let plain = t.bf(0);
    t.card_id = 9;
    let spell = t.bf(0);
    for o in [down, plain, spell] {
        let before = t.log.of(K::SetFace);
        t.run("SET_FACE r0, #0, #0", &[o.to_u32()]).unwrap();
        assert_eq!(t.log.of(K::SetFace), before, "{o:?}");
        assert_eq!(t.g.slots[o.slot as usize].face, 0);
    }
}

/// CR 708.2, 708.2a, 708.8: face down it is a plain 2/2 whose copiable
/// values are the profile; turned face up it is itself again, the same object.
#[test]
fn face_down_is_a_plain_two_two_until_turned_up() {
    let mut t = Game::new();
    t.card_id = 8;
    let a = t.bf(0);
    let mut ops = [Event::ZERO; 1];
    ops[0] = Event::new(K::TurnFaceDown, 0).with_a(a.to_u32());
    emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &ops[0], &[]).unwrap();
    let (p, tg, copy) = t.chars(a);
    assert_eq!((p, tg), (2, 2));
    assert_eq!(
        (copy >> 16) as u8 & 0x80,
        0x80,
        "copiable values are the profile"
    );
    t.run("TURN_FACE_UP r0", &[a.to_u32()]).unwrap();
    assert!(t.live(a));
    assert_eq!(t.chars(a).0, 4);
    assert_eq!(t.g.slots[a.slot as usize].status & status::FACE_DOWN, 0);
}

/// CR 707.2, 708.2, 708.5: a token copy of a face-down permanent is a face-up 2/2 whose slot
/// doesn't hold the number of the hidden card, also once the original is turned face up.
#[test]
fn a_token_copy_of_a_face_down_permanent_names_no_card() {
    let mut t = Game::new();
    t.card_id = 8;
    let a = t.bf(0);
    let down = Event::new(K::TurnFaceDown, 0).with_a(a.to_u32());
    emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &down, &[]).unwrap();
    t.next = 5;
    let (_, regs) =
        t.run("CREATE_TOKEN_COPY r1, r0, ctx.controller", &[a.to_u32()]).unwrap();
    let tok = ObjRef::from_u32(regs[1]);
    for _ in 0..2 {
        let s = t.g.slots[tok.slot as usize];
        assert_eq!((s.card, s.face, s.status & status::FACE_DOWN), (0, 0x80, 0));
        let (p, tg, copy) = t.chars(tok);
        assert_eq!((p, tg, copy as u16), (2, 2, 0));
        t.run("TURN_FACE_UP r0", &[a.to_u32()]).unwrap();
    }
    assert_eq!(t.chars(a).0, 4);
}

/// CR 701.58a, 701.58g: profile `CLOAK` grants ward while face down and clears
/// on turning face up; an instant card stays face down and is revealed instead.
#[test]
fn cloaked_profile_grants_ward_and_instant_stays_face_down() {
    let mut t = Game::new();
    t.card_id = 8;
    let a = t.bf(0);
    let ev = Event::new(K::TurnFaceDown, 0)
        .with_a(a.to_u32())
        .with_cause(gx_view::ce::part::face_down::CLOAK);
    emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &ev, &[]).unwrap();
    gx_view::chars::pull(&*t.g, &mut *t.d, &Faces, &mut *t.x).unwrap();
    let e = gx_view::chars::get(&gx_view::derive::Buffer::view(&*t.d), a.slot as usize).unwrap();
    assert!(gx_view::chars::has(&e, gx_view::chars::kw::WARD));
    assert_eq!((e.power, e.toughness), (2, 2));
    t.run("TURN_FACE_UP r0", &[a.to_u32()]).unwrap();
    gx_view::chars::pull(&*t.g, &mut *t.d, &Faces, &mut *t.x).unwrap();
    let e = gx_view::chars::get(&gx_view::derive::Buffer::view(&*t.d), a.slot as usize).unwrap();
    assert!(!gx_view::chars::has(&e, gx_view::chars::kw::WARD));
    assert_eq!((e.power, e.toughness), (4, 5));

    // CR 701.58g: turning a cloaked instant face up reveals it and leaves it down.
    t.card_id = 11;
    let b = t.bf(0);
    let down = Event::new(K::TurnFaceDown, 0)
        .with_a(b.to_u32())
        .with_cause(gx_view::ce::part::face_down::CLOAK);
    emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &down, &[]).unwrap();
    assert_eq!(t.g.slots[b.slot as usize].known, 1 << 0);
    t.log = Count::new();
    t.run("TURN_FACE_UP r0", &[b.to_u32()]).unwrap();
    assert_ne!(t.g.slots[b.slot as usize].status & status::FACE_DOWN, 0);
    assert_eq!(t.g.slots[b.slot as usize].known, 0b1111);
    assert_eq!(t.log.of(K::TurnFaceUp), 0);
    assert_eq!(t.log.of(K::Reveal), 1);
}

/// CR 702.168b: profile `DISGUISE` shares the 2/2 ward {2} face with `CLOAK`,
/// enters via `PushSpell` operand bits 16..23, and clears on turning face up.
#[test]
fn disguised_profile_grants_ward_via_push_spell_and_clears_on_turn_up() {
    use gx_state::event::emit::cast_as;
    use gx_view::ce::part::{Face, face_down};

    assert_eq!(Face::of_profile(face_down::DISGUISE), Face::FACE_DOWN_CLOAK);
    let mut t = Game::new();
    t.card_id = 8;
    let a = t.card(0, zone::hand(0));
    let c = (u32::from(cast_as::FACE_DOWN) << 8) | (u32::from(face_down::DISGUISE) << 16);
    let push = Event::new(K::PushSpell, 1)
        .with_a(a.to_u32())
        .with_b(0)
        .with_c(c)
        .with_seat(0);
    let on_stack =
        emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &push, &[]).unwrap();
    gx_view::chars::pull(&*t.g, &mut *t.d, &Faces, &mut *t.x).unwrap();
    let e =
        gx_view::chars::get(&gx_view::derive::Buffer::view(&*t.d), on_stack.slot as usize).unwrap();
    assert!(gx_view::chars::has(&e, gx_view::chars::kw::WARD));
    assert_eq!((e.power, e.toughness), (2, 2));

    let res = Event::zone_move(
        2,
        on_stack.to_u32(),
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Resolve,
    );
    let on_bf = emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &res, &[]).unwrap();
    assert_eq!(t.g.slots[on_bf.slot as usize].down, face_down::DISGUISE);
    gx_view::chars::pull(&*t.g, &mut *t.d, &Faces, &mut *t.x).unwrap();
    let e =
        gx_view::chars::get(&gx_view::derive::Buffer::view(&*t.d), on_bf.slot as usize).unwrap();
    assert!(gx_view::chars::has(&e, gx_view::chars::kw::WARD));
    assert_eq!((e.power, e.toughness), (2, 2));

    t.run("TURN_FACE_UP r0", &[on_bf.to_u32()]).unwrap();
    gx_view::chars::pull(&*t.g, &mut *t.d, &Faces, &mut *t.x).unwrap();
    let e =
        gx_view::chars::get(&gx_view::derive::Buffer::view(&*t.d), on_bf.slot as usize).unwrap();
    assert!(!gx_view::chars::has(&e, gx_view::chars::kw::WARD));
    assert_eq!((e.power, e.toughness), (4, 5));
}

/// CR 400.7, 712.6a: a transformed permanent that leaves shows its front.
#[test]
fn a_transformed_card_that_leaves_shows_its_front() {
    let mut t = Game::new();
    let a = t.bf(0);
    t.run("SET_FACE r0, #0, #0", &[a.to_u32()]).unwrap();
    t.run("DESTROY r0", &[a.to_u32()]).unwrap();
    let s = t.g.slots[a.slot as usize];
    assert_eq!((s.zone, s.face), (zone::graveyard(0), 0));
}

/// 02 `SET_FACE`: `b` is the face-change code. Code 2 is a flip (CR 710.4): a flip card shows its lower
/// half and has `FLIPPED`, once and for good. A double-faced card does not flip, and what transforms a
/// permanent does nothing to a flip card (CR 701.27a).
#[test]
fn a_flip_card_flips_once_and_does_not_transform() {
    let mut t = Game::new();
    let two_faced = t.bf(0);
    t.card_id = 16;
    let a = t.bf(0);
    let mut run = |src, o: ObjRef| {
        t.run(src, &[o.to_u32()]).unwrap();
        let s = t.g.slots[o.slot as usize];
        (s.face, s.status & status::FLIPPED != 0)
    };
    assert_eq!(run("SET_FACE r0, #0, #0", a), (0, false));
    assert_eq!(run("SET_FACE r0, #2, #0", two_faced), (0, false));
    assert_eq!(run("SET_FACE r0, #2, #0", a), (1, true));
    assert_eq!(run("SET_FACE r0, #2, #0", a), (1, true));
    assert_eq!(run("SET_FACE r0, #0, #0", a), (1, true));
}

/// CR 701.27e: only an instant or sorcery face is refused; a face that is a
/// creature and a phenomenon (02-signature bit 9) is a transform's target
/// (the mask named bit 9, not sorcery's bit 13).
#[test]
fn only_instant_and_sorcery_faces_refuse_a_transform() {
    let mut t = Game::new();
    t.card_id = 10;
    let a = t.bf(0);
    t.run("SET_FACE r0, #0, #0", &[a.to_u32()]).unwrap();
    assert_eq!(t.g.slots[a.slot as usize].face, 1);
}

/// CR 701.40g: if a face-down permanent represented by an instant or sorcery
/// card would turn face up, it is revealed to all players and left face down,
/// emitting `Reveal` and no `TurnFaceUp`.
#[test]
fn turn_face_up_reveals_and_leaves_instant_or_sorcery_face_down() {
    for card in [11, 12] {
        let mut t = Game::new();
        t.card_id = card;
        let a = t.bf(0);
        let down = Event::new(K::TurnFaceDown, 0).with_a(a.to_u32());
        emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &down, &[]).unwrap();
        assert_eq!(t.g.slots[a.slot as usize].known, 1 << 0);
        t.run("TURN_FACE_UP r0", &[a.to_u32()]).unwrap();
        let s = t.g.slots[a.slot as usize];
        assert_ne!(
            s.status & status::FACE_DOWN,
            0,
            "card {card} stays face down"
        );
        assert_eq!(s.known, (1 << 4) - 1, "card {card} revealed to all seats");
        assert_eq!(t.log.of(K::Reveal), 1, "card {card} emits Reveal");
        assert_eq!(
            t.log.of(K::TurnFaceUp),
            0,
            "card {card} emits no TurnFaceUp"
        );
    }
}

impl Game {
    fn check_patched(&mut self, o: ObjRef, want: (i16, i16, u8, u8), subs: &[u16]) {
        chars::pull(&*self.g, &mut *self.d, &Faces, &mut *self.x).unwrap();
        let e = chars::get(&self.d.view(), o.slot as usize).unwrap();
        assert_eq!((e.power, e.toughness, e.mana_value, chars::colours(&e)), want);
        assert!(subs.iter().all(|&s| chars::has_subtype(&Faces, &e, s)));
        assert_eq!(self.g.check_patches(), Ok(()));
    }
}

/// Red-first on origin/main: plain `CREATE_TOKEN_COPY` keeps the source's patch (CR 707.9b, 707.3).
#[test]
fn token_copy_preserves_patch_chain() {
    let (mut t, mut pay, mut out) = (Game::new(), [0u16; 8], [ObjRef::NONE; 2]);
    assert!(patch_to_words(0, 1, &mut pay));
    let mut rows = [
        Event::new(K::PatchAdd, 1).with_a(0).with_c(1),
        Event::zone_move(1, 13u32 << 16, pack_dest(zone::battlefield(4), Pos::Top), Cause::Create)
            .with_b(13 | (1 << 24)).with_seat(0).with_flags(CREATE_TOKEN | CREATE_PATCH),
    ];
    emit_batch::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &mut rows, &pay, &mut out).unwrap();
    let (_, r) = t.run("CREATE_TOKEN_COPY r1, r0, ctx.controller\nRET", &[out[1].to_u32()]).unwrap();
    let copy = ObjRef::from_u32(r[1]);
    assert_eq!(copy_val::patch(t.g.slots[copy.slot as usize].base), 1);
    t.check_patched(copy, (4, 4, 0, BLACK), &[GOBLIN, ZOMBIE]);
}

/// CR 707.9b, 702.129a, 702.128a, 608.2h, 613.2a, 111.7: copy exceptions on exiled-graveyard
/// LKI (eternalize + `BASE_PT`, embalm), chained patches + layer-1a `COPY_VALUE`, batch share & free.
#[test]
fn copy_exceptions_lki_chain_layer1a_and_batch() {
    let mut t = Game::new();
    t.card_id = 13;
    let card = t.card(0, zone::graveyard(0));
    t.card_id = 8;
    let clone = t.bf(0);
    let ab = Event::new(K::PushAbility, 0).with_a(2).with_b(card.to_u32()).with_c(99).with_seat(0);
    emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &ab, &[]).unwrap();
    let ex = Event::zone_move(0, card.to_u32(), pack_dest(zone::exile(4), Pos::Top), Cause::Cost);
    let mut pcx = PullCx::new(&Faces, &mut *t.x);
    act::act::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &mut pcx, &[ex], &[], &[]).unwrap();
    t.source = card.to_u32();
    let p = |r, id| copy_ex::pack_op(r, false, id);
    let text = format!(
        "CREATE_TOKEN_COPY_EXCEPT #{}, ctx.self, ctx.controller\nBASE_PT r4, r1, #0\n\
         CREATE_TOKEN_COPY_EXCEPT #{}, ctx.self, ctx.controller\n\
         CREATE_TOKEN_COPY_EXCEPT #{}, r1, ctx.controller\nCOPY_VALUE r6, r3, #0\nADD_EFFECT #0, r0, #0\nRET",
        p(1, 1), p(2, 2), p(3, 3),
    );
    let (_, r) = t.run(&text, &[clone.to_u32()]).unwrap();
    assert_eq!(r[4], 4);
    t.check_patched(ObjRef::from_u32(r[1]), (4, 4, 0, BLACK), &[GOBLIN, ZOMBIE]);
    t.check_patched(ObjRef::from_u32(r[2]), (2, 3, 0, WHITE), &[GOBLIN, ZOMBIE]);
    for obj in [ObjRef::from_u32(r[3]), clone] {
        t.check_patched(obj, (4, 4, 0, WHITE), &[GOBLIN, ZOMBIE, SPIRIT]);
    }
    let (mut t2, b) = (Game::new(), format!(
        "BATCH_OPEN\nCREATE_TOKEN_COPY_EXCEPT #{}, r0, ctx.controller\nCREATE_TOKEN_COPY_EXCEPT #{}, r0, ctx.controller\nBATCH_CLOSE\nRET",
        p(1, 1), p(2, 1),
    ));
    t2.card_id = 13;
    let s2 = t2.bf(0);
    let (_, r2) = t2.run(&b, &[s2.to_u32()]).unwrap();
    assert_eq!(t2.g.patches[0].refs, 2);
    for &raw in &r2[1..=2] {
        let tok = ObjRef::from_u32(raw);
        t2.check_patched(tok, (4, 4, 0, BLACK), &[GOBLIN, ZOMBIE]);
        let cease = Event::zone_move(0, tok.to_u32(), pack_dest(zone::NONE, Pos::Top), Cause::Cease);
        emit::<Full, dyn FullLog, St>(&mut t2.g, &mut t2.d, &mut Count::new(), &cease, &[]).unwrap();
    }
    assert_eq!((t2.g.patches[0].refs, t2.g.patches_free[0] & 1, t2.g.check_patches()), (0, 1, Ok(())));
}

impl Game {
    /// The types, supertypes and keywords of `o` by `chars` (what the legend
    /// rule, CR 704.5j, and combat read).
    fn kinds(&mut self, o: ObjRef) -> (u16, u8, u64) {
        chars::pull(&*self.g, &mut *self.d, &Faces, &mut *self.x).unwrap();
        let e = chars::get(&self.d.view(), o.slot as usize).unwrap();
        (chars::types(&e), gx_view::sba_cand::supertypes(&e), chars::keywords(&e))
    }
}

/// CR 707.9b, 707.2, 205.4: an added type is in addition to the printed
/// ones and lets an added creature subtype stand; a removed supertype and an
/// added keyword are copiable values; a copy of the token has all of them and
/// a second exception lands on top (707.3).
#[test]
fn type_supertype_and_keyword_exceptions_are_copiable_values() {
    let mut t = Game::new();
    t.card_id = 14;
    let src = t.bf(0);
    assert_eq!(t.kinds(src), (1, LEGENDARY, 0));
    let p = |r, id| copy_ex::pack_op(r, false, id);
    let text = format!(
        "CREATE_TOKEN_COPY_EXCEPT #{}, r0, ctx.controller\n\
         CREATE_TOKEN_COPY_EXCEPT #{}, r0, ctx.controller\n\
         CREATE_TOKEN_COPY_EXCEPT #{}, r1, ctx.controller\nRET",
        p(1, 4), p(2, 5), p(3, 5),
    );
    let (_, r) = t.run(&text, &[src.to_u32()]).unwrap();
    let (big, plain, chain) = (ObjRef::from_u32(r[1]), ObjRef::from_u32(r[2]), ObjRef::from_u32(r[3]));
    // The artifact stays one and is a creature too; the size and subtype land.
    t.check_patched(big, (4, 4, 0, COLOURLESS), &[ZOMBIE]);
    assert_eq!(t.kinds(big), (1 | CREATURE, LEGENDARY, 0));
    // "It isn't legendary" reaches the legend rule's own read, with haste.
    assert_eq!(t.kinds(plain), (1, 0, HASTE));
    // A copy of the token keeps the exceptions; its own come on top.
    t.check_patched(chain, (4, 4, 0, COLOURLESS), &[ZOMBIE]);
    assert_eq!(t.kinds(chain), (1 | CREATURE, 0, HASTE));
}

/// CR 111.3, 208.2, 707.2, 608.2h, 107.1b: a token made with a size reads it
/// from the register once; two sizes of one face are two patches, a repeat of
/// a size holds one row (not one per token), a copy of the token has the size,
/// and a negative number is a size of 0.
#[test]
fn sized_tokens_hold_their_size_in_a_shared_patch() {
    let mut t = Game::new();
    t.next = 4;
    let sz = |dst, reg| copy_ex::pack_sized(dst, reg);
    let text = format!(
        "LOAD r7, #3\nCREATE_TOKEN_SIZED #{}, #8, ctx.controller\n\
         LOAD r7, #5\nCREATE_TOKEN_SIZED #{}, #8, ctx.controller\n\
         LOAD r7, #3\nCREATE_TOKEN_SIZED #{}, #8, ctx.controller\nRET",
        sz(1, 7),
        sz(2, 7),
        sz(3, 7),
    );
    let (_, r) = t.run(&text, &[]).unwrap();
    let toks = [1, 2, 3].map(|i| ObjRef::from_u32(r[i]));
    assert_eq!(toks.map(|o| t.chars(o).0), [3, 5, 3], "the face's 4 is overruled");
    assert_eq!(toks.map(|o| t.chars(o).1), [3, 5, 3]);
    assert_eq!(t.g.patches.iter().filter(|p| p.refs != 0).count(), 2);
    assert_eq!(t.g.patches[0].refs, 2, "two tokens of one size hold one row");
    assert_eq!(t.g.check_patches(), Ok(()));
    // The value is read when made: a later change of the register is not seen.
    let (_, r) = t
        .run("CREATE_TOKEN_COPY r1, r0, ctx.controller\nRET", &[toks[1].to_u32()])
        .unwrap();
    let copy = ObjRef::from_u32(r[1]);
    assert_eq!((t.chars(copy).0, t.chars(copy).1), (5, 5), "707.2: a copy has the size");
    // 107.1b: a negative number is 0.
    let neg = format!("CREATE_TOKEN_SIZED #{}, #8, ctx.controller\nRET", sz(0, 1));
    let (_, r) = t.run(&neg, &[0, (-2i32) as u32]).unwrap();
    assert_eq!(t.chars(ObjRef::from_u32(r[0])).0, 0);
    // 208.2: two numbers, one register each; the power first, the toughness 0.
    let two = format!("CREATE_TOKEN_SIZED #{}, #8, ctx.controller\nRET", copy_ex::pack_sized_pt(0, 1, 2));
    let (_, r) = t.run(&two, &[0, 5, (-2i32) as u32]).unwrap();
    let o = ObjRef::from_u32(r[0]);
    assert_eq!((t.chars(o).0, t.chars(o).1), (5, 0));
    assert_eq!(t.g.check_patches(), Ok(()));
}

/// A size dies with its last token: the pool row is freed and zero, and an
/// undone creation returns the pool as it was.
#[test]
fn a_sized_token_ceasing_frees_its_row() {
    let mut t = Game::new();
    t.next = 4;
    let text = format!(
        "LOAD r2, #6\nCREATE_TOKEN_SIZED #{}, #8, ctx.controller\nRET",
        copy_ex::pack_sized(1, 2)
    );
    let (_, r) = t.run(&text, &[]).unwrap();
    let tok = ObjRef::from_u32(r[1]);
    assert_eq!((t.g.patches[0].power, t.g.patches[0].flags), (6, 1));
    let cease = Event::zone_move(0, tok.to_u32(), pack_dest(zone::NONE, Pos::Top), Cause::Cease);
    emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &cease, &[]).unwrap();
    assert_eq!(t.g.patches[0], gx_state::store::d11_copy_faces::Patch::ZERO);
    assert_eq!(t.g.check_patches(), Ok(()));
}

/// CR 707.9b, 111.3: a size in a patch is applied in chain order, root to
/// leaf, with the colours of its neighbours: a size under a colour keeps both;
/// a template that sets a size on top of a sized patch wins.
#[test]
fn a_size_patch_and_a_colour_patch_apply_in_chain_order() {
    use gx_state::event::emit::patch::{PatchBody, patch_body_to_words};
    for (root, leaf, want) in [
        // The root is a colour with no size, the leaf only a size.
        ((2, None), (0, Some((7, 7))), (7, 7, 0, WHITE)),
        // The root is a size, the leaf a template that sets colour and size.
        ((0, Some((7, 7))), (1, None), (4, 4, 0, BLACK)),
        // The root is a template that sets colour and size, the leaf only a size.
        ((1, None), (0, Some((6, 6))), (6, 6, 0, BLACK)),
    ] {
        let mut t = Game::new();
        t.card_id = 13;
        let mut pay = [0u16; 2 * gx_state::event::emit::PATCH_WORDS];
        let n = gx_state::event::emit::PATCH_WORDS;
        let mk = |parent, (template, size), out: &mut [u16]| {
            assert!(patch_body_to_words(&PatchBody { parent, template, size }, out));
        };
        mk(0, root, &mut pay[..n]);
        mk(1, leaf, &mut pay[n..]);
        let mut rows = [
            Event::new(K::PatchAdd, 1).with_a(0).with_c(1),
            Event::new(K::PatchAdd, 1).with_a(n as u32).with_c(2),
            Event::zone_move(1, 1 | (13u32 << 16), pack_dest(zone::battlefield(4), Pos::Top), Cause::Create)
                .with_b(13 | (2 << 24)).with_seat(0).with_flags(CREATE_TOKEN | CREATE_PATCH),
        ];
        let mut out = [ObjRef::NONE; 3];
        emit_batch::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &mut rows, &pay, &mut out).unwrap();
        t.check_patched(out[2], want, &[]);
    }
}

/// CR 111.3: tokens of ten sizes hold ten rows; once every row of the pool
/// holds another size, the next new size is the counted capacity stall
/// (`ExecError::Staging`), not a silent stop, and a size already held still fits.
#[test]
fn a_full_patch_pool_is_a_counted_stall() {
    let mut t = Game::new();
    t.next = 4;
    let rows = t.g.patches.len();
    let text = format!(
        "LOAD r7, #1\nCREATE_TOKEN_SIZED #{}, #8, ctx.controller\nADD r7, r7, #1\nJUMP #1\nRET",
        copy_ex::pack_sized(1, 7)
    );
    assert!(matches!(t.run(&text, &[]), Err(ExecError::Staging(_))));
    let held = t.g.patches.iter().filter(|p| p.refs != 0).count();
    assert_eq!(held, rows, "every row holds one size");
    assert_eq!(t.g.check_patches(), Ok(()));
    let again = format!("LOAD r7, #3\nCREATE_TOKEN_SIZED #{}, #8, ctx.controller\nRET", copy_ex::pack_sized(1, 7));
    assert!(t.run(&again, &[]).is_ok(), "a size already held reuses its row");
    assert_eq!(t.g.patches[2].refs, 2);
}

/// CR 707.8a, 701.27c: a token copy of a single-faced card copying a
/// double-faced one is marked single-faced. A second single-faced card that
/// copies that token, copied again, hands the mark on: one patch row, not a
/// chain of two.
#[test]
fn a_single_faced_mark_is_not_added_twice() {
    let mut t = Game::new();
    t.card_id = 15;
    let dfc = t.bf(0);
    t.card_id = 8;
    let (first, second) = (t.bf(0), t.bf(0));
    t.source = dfc.to_u32();
    let ab = Event::new(K::PushAbility, 0).with_a(3).with_b(dfc.to_u32()).with_c(99).with_seat(0);
    emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &ab, &[]).unwrap();
    let copy = "COPY_VALUE r6, r0, #0\nADD_EFFECT #0, r1, #0\nCREATE_TOKEN_COPY r2, r1, ctx.controller\nRET";
    let (_, r) = t.run(copy, &[dfc.to_u32(), first.to_u32()]).unwrap();
    let tok = ObjRef::from_u32(r[2]);
    let (_, r) = t.run(copy, &[tok.to_u32(), second.to_u32()]).unwrap();
    let again = ObjRef::from_u32(r[2]);
    let patch = |t: &Game, o: ObjRef| copy_val::patch(t.g.slots[o.slot as usize].base);
    assert_eq!(patch(&t, tok), patch(&t, again));
    assert_eq!(t.g.patches.iter().filter(|p| p.refs != 0).count(), 1);
    for o in [tok, again] {
        assert!(chars::single_faced_token(&t.g.patches, &t.g.slots[o.slot as usize]));
    }
    assert_eq!(t.g.check_patches(), Ok(()));
}

/// CR 707.8a, 701.27h: a token copy of a back-face-up double-faced permanent copying a
/// single-faced card enters back face up with both faces equal to the copied card, transforms in
/// place keeping its copied characteristics, passes its current face up to a token copy of itself,
/// and yields a single-faced token when copied through a single-faced card.
#[test]
fn a_token_copy_of_a_turned_dfc_copying_a_single_faced_card_enters_transformed_and_transforms() {
    let mut t = Game::new();
    t.card_id = 15;
    let dfc = t.bf(0);
    t.card_id = 8;
    let (plain, clone) = (t.bf(0), t.bf(0));
    // Transform DFC to back face up, then make it a copy of plain (card 8, 4/5).
    t.run("SET_FACE r0, #0, #0\nRET", &[dfc.to_u32()]).unwrap();
    t.source = dfc.to_u32();
    let ab = Event::new(K::PushAbility, 0).with_a(3).with_b(dfc.to_u32()).with_c(99).with_seat(0);
    emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &ab, &[]).unwrap();
    let copy = "COPY_VALUE r6, r0, #0\nADD_EFFECT #0, r1, #0\nCREATE_TOKEN_COPY r2, r1, ctx.controller\nRET";
    let (_, r) = t.run(copy, &[plain.to_u32(), dfc.to_u32()]).unwrap();
    let tok = ObjRef::from_u32(r[2]);
    let transformed_bit = 1u16 << gx_prog::filter::status::TRANSFORMED;
    let ch_tok = t.ch(tok);
    assert_eq!((ch_tok.power, ch_tok.toughness), (4, 5));
    assert_ne!(chars::status(&ch_tok) & transformed_bit, 0);
    assert!(chars::same_faces_token(&t.g.patches, &t.g.slots[tok.slot as usize]));
    assert!(chars::is_back_face_up(&Faces, &t.g.patches, &t.g.slots[tok.slot as usize]));

    // Token copy of the back-face-up token enters back face up and reuses the same patch.
    let (_, r) = t.run("CREATE_TOKEN_COPY r2, r0, ctx.controller\nRET", &[tok.to_u32()]).unwrap();
    let tok_back = ObjRef::from_u32(r[2]);
    assert_ne!(chars::status(&t.ch(tok_back)) & transformed_bit, 0);
    assert_eq!(
        copy_val::patch(t.g.slots[tok.slot as usize].base),
        copy_val::patch(t.g.slots[tok_back.slot as usize].base),
    );

    // Transform tok to front face up: stays 4/5, no longer transformed.
    t.run("SET_FACE r0, #0, #0\nRET", &[tok.to_u32()]).unwrap();
    let ch_front = t.ch(tok);
    assert_eq!((ch_front.power, ch_front.toughness), (4, 5));
    assert_eq!(chars::status(&ch_front) & transformed_bit, 0);
    assert!(!chars::is_back_face_up(&Faces, &t.g.patches, &t.g.slots[tok.slot as usize]));

    // Token copy of tok while front face up enters front face up, and can transform to back face up.
    let (_, r) = t.run("CREATE_TOKEN_COPY r2, r0, ctx.controller\nRET", &[tok.to_u32()]).unwrap();
    let tok_front = ObjRef::from_u32(r[2]);
    assert_eq!(chars::status(&t.ch(tok_front)) & transformed_bit, 0);
    t.run("SET_FACE r0, #0, #0\nRET", &[tok_front.to_u32()]).unwrap();
    assert_ne!(chars::status(&t.ch(tok_front)) & transformed_bit, 0);

    // A single-faced card copying the back-face-up token yields a single-faced token that can't transform.
    let (_, r) = t.run(copy, &[tok_back.to_u32(), clone.to_u32()]).unwrap();
    let single = ObjRef::from_u32(r[2]);
    assert_eq!(chars::status(&t.ch(single)) & transformed_bit, 0);
    assert!(chars::single_faced_token(&t.g.patches, &t.g.slots[single.slot as usize]));
    assert!(!chars::same_faces_token(&t.g.patches, &t.g.slots[single.slot as usize]));
    let before = t.log.of(K::SetFace);
    t.run("SET_FACE r0, #0, #0\nRET", &[single.to_u32()]).unwrap();
    assert_eq!(t.log.of(K::SetFace), before);
    assert_eq!(t.g.check_patches(), Ok(()));
}

/// CR 707.8a: a front-face-up double-faced permanent that becomes a copy of another front-face-up
/// copy of the same card still applies that copy effect to both faces of a token copy, so turning
/// the token over keeps the front face's characteristics (2/2, not 4/2).
#[test]
fn a_token_copy_of_a_dfc_copying_itself_keeps_copied_face_when_transformed() {
    let mut t = Game::new();
    t.card_id = 15;
    let (a, b) = (t.bf(0), t.bf(0));
    t.source = a.to_u32();
    let ab = Event::new(K::PushAbility, 0).with_a(3).with_b(a.to_u32()).with_c(99).with_seat(0);
    emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &ab, &[]).unwrap();
    let copy = "COPY_VALUE r6, r0, #0\nADD_EFFECT #0, r1, #0\nCREATE_TOKEN_COPY r2, r1, ctx.controller\nRET";
    let (_, r) = t.run(copy, &[a.to_u32(), b.to_u32()]).unwrap();
    let tok = ObjRef::from_u32(r[2]);
    let transformed_bit = 1u16 << gx_prog::filter::status::TRANSFORMED;
    let ch = t.ch(tok);
    assert_eq!((ch.power, ch.toughness), (2, 2));
    assert_eq!(chars::status(&ch) & transformed_bit, 0);
    assert!(chars::same_faces_token(&t.g.patches, &t.g.slots[tok.slot as usize]));

    t.run("SET_FACE r0, #0, #0\nRET", &[tok.to_u32()]).unwrap();
    let ch = t.ch(tok);
    assert_eq!((ch.power, ch.toughness), (2, 2), "must not flip to card 15's 4/2 back face");
    assert_ne!(chars::status(&ch) & transformed_bit, 0);
    assert_eq!(t.g.check_patches(), Ok(()));
}

/// CR 707.8a, 707.9b: `CREATE_TOKEN_COPY_EXCEPT` on a back-face-up same-faces token preserves both
/// the new copy exception (4/4 black Zombie) and back-face-up entry.
#[test]
fn a_token_copy_except_of_a_same_faces_back_token_keeps_exception_and_back_face() {
    let mut t = Game::new();
    t.card_id = 15;
    let dfc = t.bf(0);
    t.card_id = 13;
    let gob = t.bf(0);
    t.run("SET_FACE r0, #0, #0\nRET", &[dfc.to_u32()]).unwrap();
    t.source = dfc.to_u32();
    let ab = Event::new(K::PushAbility, 0).with_a(3).with_b(dfc.to_u32()).with_c(99).with_seat(0);
    emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Count::new(), &ab, &[]).unwrap();
    let copy = "COPY_VALUE r6, r0, #0\nADD_EFFECT #0, r1, #0\nCREATE_TOKEN_COPY r2, r1, ctx.controller\nRET";
    let (_, r) = t.run(copy, &[gob.to_u32(), dfc.to_u32()]).unwrap();
    let tok = ObjRef::from_u32(r[2]);
    let op = format!("CREATE_TOKEN_COPY_EXCEPT #{}, r0, ctx.controller\nRET", copy_ex::pack_op(2, false, 1));
    let (_, r) = t.run(&op, &[tok.to_u32()]).unwrap();
    let ex_tok = ObjRef::from_u32(r[2]);
    let transformed_bit = 1u16 << gx_prog::filter::status::TRANSFORMED;
    t.check_patched(ex_tok, (4, 4, 0, BLACK), &[GOBLIN, ZOMBIE]);
    assert_ne!(chars::status(&t.ch(ex_tok)) & transformed_bit, 0);
    assert!(chars::same_faces_token(&t.g.patches, &t.g.slots[ex_tok.slot as usize]));
    assert_eq!(t.g.check_patches(), Ok(()));
}
