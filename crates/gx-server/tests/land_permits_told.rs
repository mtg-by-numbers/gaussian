//! The plays of one land that several permissions cover, one for each (CR 601.3), are told apart wherever an
//! action is shown: the wire's option, the encoder's row and the search's edge. Hand-built store, no card data.

gx_alloc::install!();

use gx_core::control::{Decision, DecisionKind, Topic, land};
use gx_core::legal::{class, code};
use gx_encode::SeatEncoder;
use gx_encode::rows::{OPTION_W, Rows1};
use gx_encode::view::{Board, Pending, SeatView};
use gx_server::json::Out;
use gx_server::session::{Dv, N, St};
use gx_server::view::{Defs, For, Numbers, write_option};
use gx_server::wire;
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::NoProgram;

const PLAYED: u16 = 3;

/// The land in seat 0's graveyard, and its plays with the first three permissions.
fn posed() -> (Box<St>, [u32; 3]) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let to = pack_dest(zone::graveyard(0), Pos::Bottom);
    let ev = Event::zone_move(0, u32::from(PLAYED), to, Cause::Create).with_b(142);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
    let play = |b| code(class::SPECIAL, land::operand(PLAYED, b));
    let [second, third] = [1, 2].map(|k| play(land::with_use(0, k)));
    (g, [play(0), second, third])
}

/// What is written of option `c`, its id aside.
fn wire_of(g: &mut St, c: u32) -> (Option<i64>, String) {
    let (mut out, mut defs) = (Out::new(), Defs::default());
    let nums = Numbers::of(g);
    let mut f = For {
        g,
        seat: 0,
        defs: &mut defs,
        nums: &nums,
    };
    write_option(&mut out, &mut f, &NoProgram, c, Topic::Plain);
    let line = out.finish();
    let v = wire::read(&line).expect("json");
    let id = wire::int(&v, "id").expect("an id").to_string();
    (wire::int(&v, "permit"), line.replacen(&id, "", 1))
}

#[test]
fn the_plays_of_a_land_by_each_permission_are_told_apart() {
    let (mut g, codes) = posed();
    assert_eq!(N, 4);
    let told = codes.map(|c| wire_of(&mut g, c));
    // The plain play has no such field, so an option without a choice of permissions reads as before.
    assert_eq!(told.clone().map(|t| t.0), [None, Some(1), Some(2)]);
    assert!(told[0].1 != told[1].1 && told[1].1 != told[2].1);

    let dec = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: 3,
        tag: 0,
    };
    let keys = codes.map(|c| gx_search::tree::key::key(&g, &dec, 0, c, false).0);
    assert!(keys[0] != keys[1] && keys[1] != keys[2] && keys[0] != keys[2]);

    let width = usize::from(OPTION_W);
    let mut rows = vec![0i32; width * 3];
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let n = Rows1.encode_options(&v, &Pending::of(&dec, &codes), &mut rows);
    assert_eq!(n, Ok(3));
    let row = |i: usize| &rows[i * width..(i + 1) * width];
    assert!(row(0) != row(1) && row(1) != row(2) && row(0) != row(2));
}
