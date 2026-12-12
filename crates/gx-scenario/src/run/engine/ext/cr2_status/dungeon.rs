//! `gx-scenario::run::engine::ext::cr2_status::dungeon`: the expectations on a
//! seat's venture marker and its dungeon cards (CR 309.2b, 701.49).

use super::super::super::{Game, Layout, Observed};
use super::check;
use crate::dsl::{Arg, ExtFact};
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::sba_cand::ty;

/// `venture-room`, `venture-dungeon` and `dungeon-cards`, read from the game.
pub(super) fn observe<G: Layout>(g: &mut Game<G>, f: &ExtFact) -> Observed {
    match (f.word, f.args.as_slice()) {
        ("venture-room", [Arg::Seat(s), Arg::Int(n)]) => {
            let f = g.g.regions().seat_facts.get(usize::from(s.0)).copied();
            let got = f.map_or(0, |f| if f.dungeon == 0 { 0 } else { i64::from(f.room) + 1 });
            check(got == *n, format!("room {got}"))
        }
        ("venture-dungeon", [Arg::Seat(s), Arg::Name(name)]) => {
            let want = g.prog.token_face(name).map(|c| u32::from(c) + 1);
            let got = g.g.regions().seat_facts.get(usize::from(s.0)).map(|f| u32::from(f.dungeon));
            check(want.is_some() && want == got, format!("dungeon marker {got:?}"))
        }
        ("dungeons-completed", [Arg::Seat(s), Arg::Int(n)]) => {
            let got = g.g.regions().seat_facts.get(usize::from(s.0)).map(|f| i64::from(f.dungeons_done));
            check(got == Some(*n), format!("{got:?} completed"))
        }
        ("dungeon-cards", [Arg::Seat(s), Arg::Int(n)]) => {
            let (cmd, prog) = (zone::command(g.n()), &g.prog);
            let got = g
                .g
                .regions()
                .slots
                .iter()
                .filter(|x| {
                    x.zone == cmd && x.owner() == s.0 && prog.face(x.card, 0).types & ty::DUNGEON != 0
                })
                .count();
            check(got as i64 == *n, format!("{got} dungeon cards"))
        }
        _ => Observed::Unknown,
    }
}
