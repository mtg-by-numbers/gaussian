//! A view's stack and combat facts (CR 113.7, 509.1, 509.1h, 602.2, 603.3):
//! a triggered ability on the stack says `"trig":1`, an ability lists its
//! source's slot while the source is in a zone, an attacker lists its
//! blockers `"blk"` and stays blocked `"blkd"` after they leave. Hand-built
//! store and program, no card data.

gx_alloc::install!();

use gx_server::json::Out;
use gx_server::session::{Dv, N, Scratch, St};
use gx_server::view::{Defs, For, write_view_with};
use gx_state::event::push_ability::ACTIVATED_FLAG;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::ty;

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: ty::CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
}

struct Game {
    g: Box<St>,
    d: Box<Dv>,
}

impl Game {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
        }
    }

    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }

    /// A creature of `seat` in `slot` on the battlefield.
    fn put(&mut self, slot: u16, seat: u32) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(
            Event::zone_move(0, u32::from(slot), to, Cause::Create)
                .with_b(7 | seat << 24),
        );
    }

    fn obj(&self, slot: u16) -> u32 {
        self.g.obj(slot).expect("live").to_u32()
    }

    /// An ability object in `slot` whose source is `src` (0: sourceless).
    fn push(&mut self, slot: u16, src: u32, activated: bool) {
        let mut ev = Event::new(K::PushAbility, 1)
            .with_seat(1)
            .with_a(u32::from(slot))
            .with_b(src)
            .with_c(1);
        if activated {
            ev = ev.with_flags(ACTIVATED_FLAG);
        }
        self.em(ev);
    }

    fn view(&mut self, seat: u8) -> String {
        let mut x = Box::new(Scratch::ZERO);
        let mut c = Box::new(Dv::ZERO);
        chars::pull(&*self.g, &mut *c, &Prog, &mut *x).expect("chars");
        let mut defs = Defs::default();
        let mut f = For {
            g: &mut self.g,
            seat,
            defs: &mut defs,
        };
        let mut o = Out::new();
        o.obj();
        write_view_with(&mut o, &mut f, Some(&c.view()));
        o.end_obj();
        o.finish()
    }
}

/// The member list of object `slot` in a view line.
fn obj_of(line: &str, slot: u16) -> String {
    let at = line
        .find(&format!("{{\"o\":{slot},"))
        .unwrap_or_else(|| panic!("slot {slot} is listed: {line}"));
    let end = line[at..].find('}').expect("closed");
    line[at..at + end].to_string()
}

/// CR 603.3 against 602.2: a triggered ability is marked, an activated one
/// is not; both name their source (CR 113.7); a spell-less ability whose
/// source is none names nothing.
#[test]
fn a_triggered_ability_is_marked_and_both_name_their_source() {
    let mut t = Game::new();
    t.put(10, 1);
    let src = t.obj(10);
    t.push(20, src, false);
    t.push(21, src, true);
    t.push(22, 0, false);
    let line = t.view(0);
    let (trig, act, bare) = (obj_of(&line, 20), obj_of(&line, 21), obj_of(&line, 22));
    assert!(trig.contains("\"trig\":1") && trig.contains("\"src\":10"), "{trig}");
    assert!(!act.contains("\"trig\"") && act.contains("\"src\":10"), "{act}");
    assert!(bare.contains("\"trig\":1") && !bare.contains("\"src\""), "{bare}");
    assert!(
        !obj_of(&line, 10).contains("\"trig\"") && !obj_of(&line, 10).contains("\"src\""),
        "a permanent has neither"
    );
}

/// A source that left its zone writes no `src` (never a stale slot).
#[test]
fn a_source_that_left_writes_no_src() {
    let mut t = Game::new();
    t.put(10, 1);
    let src = t.obj(10);
    t.push(20, src, true);
    let to = pack_dest(zone::graveyard(1), Pos::Top);
    t.em(Event::zone_move(0, src, to, Cause::Destroy));
    let line = t.view(0);
    assert!(!obj_of(&line, 20).contains("\"src\""), "{line}");
}

/// A face-down source is named by its slot only; its card is not sent to
/// the opponent.
#[test]
fn a_face_down_source_shows_only_its_slot() {
    let mut t = Game::new();
    t.put(10, 1);
    let src = t.obj(10);
    t.em(Event::new(K::TurnFaceDown, 0).with_a(src));
    t.push(20, src, false);
    let line = t.view(0);
    assert!(obj_of(&line, 20).contains("\"src\":10"), "{line}");
    assert!(!obj_of(&line, 10).contains("\"card\""), "{line}");
}

/// CR 509.1, 509.1h: two blockers on one attacker are both listed, in pair
/// order; the attacker stays blocked once they are gone.
#[test]
fn an_attacker_lists_its_blockers_and_stays_blocked() {
    let mut t = Game::new();
    t.put(10, 0);
    t.put(11, 1);
    t.put(12, 1);
    t.put(13, 0);
    let (a, b1, b2, free) = (t.obj(10), t.obj(11), t.obj(12), t.obj(13));
    t.em(Event::new(K::DeclareAttacker, 1).with_a(a).with_b(1));
    t.em(Event::new(K::DeclareAttacker, 1).with_a(free).with_b(1));
    t.em(Event::new(K::DeclareBlocker, 1).with_a(b1).with_b(a));
    t.em(Event::new(K::DeclareBlocker, 1).with_a(b2).with_b(a));
    let line = t.view(0);
    let o = obj_of(&line, 10);
    assert!(o.contains("\"blk\":[11,12]") && o.contains("\"blkd\":1"), "{o}");
    let u = obj_of(&line, 13);
    assert!(!u.contains("\"blk\"") && !u.contains("\"blkd\""), "{u}");
    t.em(Event::new(K::RemoveFromCombat, 1).with_a(b1));
    t.em(Event::new(K::RemoveFromCombat, 1).with_a(b2));
    let o = obj_of(&t.view(0), 10);
    assert!(!o.contains("\"blk\"") && o.contains("\"blkd\":1"), "{o}");
}
