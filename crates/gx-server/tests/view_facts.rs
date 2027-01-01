//! A view's stack and combat facts (CR 113.7, 509.1, 509.1h, 602.2, 603.3):
//! a triggered ability on the stack says `"trig":1`, an ability lists its
//! source's slot while the source is in a zone, an attacker says
//! the seat it attacks `"atk"` (CR 508.1b, 310.9), lists its blockers `"blk"` and stays blocked `"blkd"` after they leave. Hand-built
//! store and program, no card data.

gx_alloc::install!();

use gx_server::json::Out;
use gx_server::session::{Dv, N, Scratch, St};
use gx_server::view::{Defs, For, Numbers, write_view_with};
use gx_state::event::push_ability::ACTIVATED_FLAG;
use gx_state::event::{Event, EventKind as K, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::ty;

struct Prog;

/// A planeswalker's and a battle's card ids; every other card is a creature.
const WALKER: u16 = 8;
const SIEGE_CARD: u16 = 9;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: match card {
                WALKER => ty::PLANESWALKER,
                SIEGE_CARD => ty::BATTLE,
                _ => ty::CREATURE,
            },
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
        self.put_card(slot, seat, 7);
    }

    fn put_card(&mut self, slot: u16, seat: u32, card: u16) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(
            Event::zone_move(0, u32::from(slot), to, Cause::Create)
                .with_b(u32::from(card) | seat << 24),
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
        let nums = Numbers::of(&mut self.g);
        let mut f = For {
            g: &mut self.g,
            seat,
            defs: &mut defs,
            nums: &nums,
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

/// CR 800.4a, 608.2m: an ability whose controller left keeps its slot for the rest of its text and has
/// ceased to exist, so nobody is shown it; another player's ability is still there.
#[test]
fn the_ability_of_a_player_who_left_is_not_shown() {
    let mut t = Game::new();
    t.put(10, 2);
    let src = t.obj(10);
    t.push(20, src, true);
    let theirs = Event::new(K::PushAbility, 1).with_seat(2).with_a(21).with_b(src).with_c(1);
    t.em(theirs.with_flags(ACTIVATED_FLAG));
    let listed = |t: &mut Game, slot: u16| t.view(0).contains(&format!("{{\"o\":{slot},"));
    assert!(listed(&mut t, 20) && listed(&mut t, 21));
    t.em(Event::new(K::SeatLeaves, 1).with_b(1 << 1));
    assert!(!listed(&mut t, 20) && listed(&mut t, 21));
}

/// A face-down source is named by its number only; neither its slot nor its card is sent to
/// the opponent.
#[test]
fn a_face_down_source_shows_only_its_number() {
    let mut t = Game::new();
    t.put(10, 1);
    let src = t.obj(10);
    t.em(Event::new(K::TurnFaceDown, 0).with_a(src));
    t.push(20, src, false);
    let line = t.view(0);
    let down = Numbers::of(&mut t.g).num(0, 10);
    assert_ne!(down, 10);
    assert!(obj_of(&line, 20).contains(&format!("\"src\":{down}")), "{line}");
    assert!(!obj_of(&line, down).contains("\"card\""), "{line}");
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

/// CR 508.1b, 506.2: at four seats each attacker says whom it attacks: a
/// player, or the controller of the planeswalker it attacks. Every seat is
/// told the same; a creature that does not attack says nothing.
#[test]
fn an_attacker_says_the_seat_it_attacks() {
    let mut t = Game::new();
    for s in [10, 11, 12, 13] {
        t.put(s, 0);
    }
    t.put_card(20, 3, WALKER);
    let (a, b, c, walker) = (t.obj(10), t.obj(11), t.obj(12), t.obj(20));
    t.em(Event::new(K::DeclareAttacker, 1).with_a(a).with_b(1));
    t.em(Event::new(K::DeclareAttacker, 1).with_a(b).with_b(2));
    t.em(Event::new(K::DeclareAttacker, 1).with_a(c).with_b(walker));
    for seat in 0..4 {
        let line = t.view(seat);
        assert!(obj_of(&line, 10).contains("\"atk\":1"), "{line}");
        assert!(obj_of(&line, 11).contains("\"atk\":2"), "{line}");
        assert!(obj_of(&line, 12).contains("\"atk\":3"), "{line}");
        assert!(!obj_of(&line, 13).contains("\"atk\""), "{line}");
    }
    t.em(Event::new(K::RemoveFromCombat, 1).with_a(a));
    let line = t.view(0);
    assert!(!obj_of(&line, 10).contains("\"atk\""), "removed from combat: {line}");
}

/// CR 310.9d: a battle's protector defends it, not its controller.
#[test]
fn an_attacker_of_a_battle_names_its_protector() {
    let mut t = Game::new();
    t.put(10, 0);
    t.put_card(20, 1, SIEGE_CARD);
    let (a, battle) = (t.obj(10), t.obj(20));
    t.em(Event::new(K::Designate, 0).with_a(battle).with_c(u32::from(designation::PROTECTOR) | 3 << 8));
    t.em(Event::new(K::DeclareAttacker, 1).with_a(a).with_b(battle));
    let line = t.view(3);
    assert!(obj_of(&line, 10).contains("\"atk\":2"), "{line}");
}
