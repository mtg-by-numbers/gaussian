//! Command-zone objects that are not commanders take no created ref (#6016;
//! CR 114.1, 309.4, 724): the next created object is still `0x4000`.

use gx_bench::transition::n4::{Dv, St};
use gx_oracle::canon::CREATED_BASE;
use gx_prog::format::FormatId;
use gx_state::event::{EmitStore, Event, emit::emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::*;
use crate::self_check::{StandInBook, standin_decks};

/// Creates a card for seat 0 in the command zone or on the battlefield.
fn create_in(g: &mut St, d: &mut Dv, to_command: bool) -> ObjRef {
    let (n, slot) = {
        let r = EmitStore::regions(g);
        let slot = gx_state::free_scan::first_set_from(r.free, 0, r.slots.len()).expect("slot");
        (r.n, slot)
    };
    let z = if to_command {
        zone::command(n)
    } else {
        zone::battlefield(n)
    };
    let ev = Event::zone_move(
        0,
        slot as u32 | 1 << 16,
        pack_dest(z, Pos::Top),
        Cause::Create,
    )
    .with_b(1);
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("create")
}

#[test]
fn command_zone_object_takes_no_created_ref() {
    let book = StandInBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let decks: Vec<&[u16]> = seats.iter().map(|s| s.main).collect();
    let cmds: Vec<&[u16]> = seats.iter().map(|s| s.commanders).collect();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let mut rng = CountingRng::new(42);
    {
        let mut env = gx_core::control::Env::new(&mut rng, &book, &mut *x);
        let mut log = ();
        let mut cx = gx_core::control::Ctx::<NoJournal, (), St, CountingRng>::new(
            &mut g, &mut d, &mut log, &mut env,
        );
        let setup = gx_core::control::game::Setup {
            decks: &decks,
            life: 40,
            format: FormatId::Commander as u8,
        };
        let opts = gx_core::control::game::Options { autopay: true };
        gx_core::control::commander::start_with(&mut cx, &setup, &cmds, opts).expect("start");
    }
    let (_, mut refs) = snapshot_deal(&mut g, 0, 42, &seats, 40).expect("snapshot");

    // The monarch's marker (or an initiative dungeon, or an emblem) first.
    let marker = create_in(&mut g, &mut d, true);
    assert_eq!(refs.ref_of_objref(&mut g, marker), None, "no created ref");
    // Then a created permanent: it is the first created object.
    let made = create_in(&mut g, &mut d, false);
    assert_eq!(
        refs.ref_of_objref(&mut g, made),
        Some(CREATED_BASE),
        "the created permanent is 0x4000"
    );
    // The marker still has none afterwards (a trigger's source is REF_NONE).
    assert_eq!(refs.ref_and_owner_of_objref(&mut g, marker), None);
}

/// The objects one event made are put together by kind, in the order the kinds were first made; objects of different
/// events, and those whose event is not known, keep their order.
#[test]
fn tokens_of_one_event_are_numbered_by_kind() {
    let order = |objs: &[(Option<u16>, u32)]| {
        let mut v: Vec<(usize, Option<u16>, u32)> = objs
            .iter()
            .enumerate()
            .map(|(i, o)| (i, o.0, o.1))
            .collect();
        super::group_kinds(&mut v, |o| o.1, |o| o.2);
        v.iter().map(|o| o.0).collect::<Vec<_>>()
    };
    let set = |b| [(b, 7), (b, 5), (b, 9)];
    let one = [set(Some(1)), set(Some(1))].concat();
    assert_eq!(order(&one), [0, 3, 1, 4, 2, 5]);
    let two = [set(Some(1)), set(Some(2))].concat();
    assert_eq!(order(&two), [0, 1, 2, 3, 4, 5]);
    let unknown = [set(None), set(None)].concat();
    assert_eq!(order(&unknown), [0, 1, 2, 3, 4, 5]);
}
