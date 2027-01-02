//! `gx-scenario::run::engine::reload`: the game saved and loaded after each action
//! ([`crate::run::reloads`]), and held against the game played on: the saved bytes, every view, the
//! open question with its list, and the board that follows some of its answers. Those answers show a
//! reader that does not have a view made first: after a load `derived` is empty, and a view is right
//! again as soon as it is pulled. The scenario goes on in the loaded game.

use super::lists::{self, Board, by_answers, goes_on};
use super::views::{Snapshot, pull_all};
use super::{Game, Layout, Mutation};
use crate::run::reloads::{self, Spoil};
use gx_view::derive::Buffer;
use gx_view::trig_index::state_seen;

/// Saves and loads `g`, which goes on as the loaded game.
pub(super) fn check<G: Layout>(g: &mut Game<G>) {
    if reloads::on() && g.mutation == Mutation::None {
        let r = loaded(g);
        reloads::note(r);
    }
}

/// How many answers were compared, and what differs.
fn loaded<G: Layout>(g: &mut Game<G>) -> (u64, Vec<String>) {
    let saved = lists::blob(g);
    let mut store = G::fresh();
    if let Err(e) = store.decode(&saved) {
        return (0, vec![format!("the save cannot be loaded: {e:?}")]);
    }
    if reloads::spoils() == Some(Spoil::Store)
        && let Some(s) = store.regions().seats.first_mut()
    {
        s.life += 1;
    }
    let played = Seen::of(g);
    let kept = super::places::copy(g);
    g.g = store;
    g.d = G::fresh_derived();
    g.walk = G::fresh_walk();
    if reloads::spoils() == Some(Spoil::Views) {
        // Empty views that count as made.
        let mut kept = kept;
        let made = kept.parts().dr.generations.to_vec();
        g.d.parts().dr.generations.copy_from_slice(&made);
    }
    let now = Seen::of(g);
    let mut wrong = played.apart(&now);
    // A listed answer is one that the player can give. Other errors come from what follows it: a
    // random result that the scenario does not give, say.
    for (code, r) in &played.boards {
        if r.as_ref().is_err_and(|e| e == "OutOfRange") {
            wrong.push(format!("answer {code:#x} is listed and refused"));
        }
    }
    if lists::blob(g) != saved {
        wrong.push("saved again it is another game".into());
    }
    (now.boards.len() as u64, wrong)
}

/// What a game shows: its views, its open question and what follows from answering it.
struct Seen {
    views: Result<Snapshot, String>,
    /// Who is asked what, and the list.
    asks: Option<(u8, String, Vec<u32>)>,
    /// The board after the first, the middle and the last answer.
    boards: Vec<(u32, Result<Board, String>)>,
}

impl Seen {
    /// What `g` shows; `derived` is left as it was, so that the next reader finds it so.
    fn of<G: Layout>(g: &mut Game<G>) -> Self {
        let was = super::places::copy(g);
        let mut boards = Vec::new();
        let dec = lists::pending(g);
        G::copy_derived(&was, &mut g.d);
        let asks = dec.map(|dec| {
            let codes = lists::list(g, &dec, false).0;
            G::copy_derived(&was, &mut g.d);
            let mut at = vec![0, codes.len() / 2, codes.len().saturating_sub(1)];
            at.dedup();
            for i in at {
                let Some(&code) = codes.get(i) else { continue };
                boards.push((code, goes_on(g, |c| by_answers(c, &dec, i, &[]))));
            }
            (dec.answerer, format!("{:?}", dec.kind), codes)
        });
        // A stamp of the last state check, which a load leaves empty.
        state_seen::set(&mut *g.d, 0);
        let views = pull_all(g).map(|()| Snapshot::of(&g.d.view()));
        g.d = was;
        Self {
            views,
            asks,
            boards,
        }
    }

    /// What the loaded game `now` shows otherwise.
    fn apart(&self, now: &Self) -> Vec<String> {
        let mut wrong = Vec::new();
        match (&self.views, &now.views) {
            (Ok(a), Ok(b)) if a == b => {}
            (Ok(a), Ok(b)) => wrong.push(format!("the views differ in {}", a.apart(b).join(", "))),
            (a, b) => wrong.push(format!(
                "views: {:?} against {:?}",
                a.as_ref().err(),
                b.as_ref().err()
            )),
        }
        if self.asks != now.asks {
            wrong.push(format!("asked {:x?}, loaded {:x?}", self.asks, now.asks));
        }
        for ((code, a), (_, b)) in self.boards.iter().zip(&now.boards) {
            let what = match (a, b) {
                (Ok(a), Ok(b)) if a == b => continue,
                (Ok(a), Ok(b)) => a.apart(b),
                (Err(a), Err(b)) if a == b => continue,
                (a, b) => format!("{:?} against {:?}", a.as_ref().err(), b.as_ref().err()),
            };
            wrong.push(format!("answered {code:#x}: {what}"));
        }
        wrong
    }
}
