//! `gx-web::table::make`: how a table's session is made: its seeds,
//! the Commander session over a card release, and the lobby's and the
//! maker's tables.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use std::sync::Arc;

use crate::book::Book;
use crate::table::{Config, Table};
use gx_front::json::Value;
use gx_server::real::RealCmdr;
use gx_server::session::{N, Session};

/// A table's seeds (W6-4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seeds {
    /// The session's seed: orders every library.
    pub game: u64,
    /// The bot seats' generators' seed.
    pub bots: u64,
    /// The session's `Setup::mask`: what the numbers of hidden objects are drawn from beside `game`.
    pub mask: u64,
}

impl Seeds {
    /// `seed` for the game and the bots, and no mask: the same game each time.
    pub const fn named(seed: u64) -> Self {
        Self {
            game: seed,
            bots: seed,
            mask: 0,
        }
    }

    /// The game seed the host named, else a draw from `fresh` (the
    /// system's random source); the bots' seed is always a draw of its
    /// own, so neither a constant nor the game's seed can be read back
    /// from the bots' play. The mask is drawn with the game's seed; a game
    /// whose seed is named can be played again, so it has none.
    pub fn draw(
        named: Option<u64>,
        mut fresh: impl FnMut() -> Result<u64, String>,
    ) -> Result<Self, String> {
        let game = match named {
            Some(s) => s,
            None => fresh()?,
        };
        let bots = fresh()?;
        let mask = if named.is_some() { 0 } else { fresh()? };
        Ok(Self { game, bots, mask })
    }
}

/// A Commander session over `r` (`gx_server::real::commander_setup`):
/// the four decks, one commander each, 40 life; with `deck`, the person's
/// deck request for seat 0 instead, read by `gx_server::table::read_deck`
/// against format row 0 and checked by `format::deck::check` (CR 903.5),
/// card names from the request only. `Err` is the refusal's text.
pub fn commander_session(
    r: &'static RealCmdr,
    seeds: Seeds,
    autopay: bool,
    deck: Option<&Value>,
) -> Result<Session<Book>, String> {
    let mut setup = gx_server::real::commander_setup(r, seeds.game);
    setup.mask = seeds.mask;
    setup.autopay = autopay;
    setup.start_choice = true;
    if let Some(d) = deck {
        let lobby = gx_server::real::commander_lobby(r, None, false);
        let c = gx_server::table::read_deck(&lobby, setup.format, d)?;
        if let Some(x) = setup.decks.first_mut() {
            *x = c.cards;
        }
        if let Some(x) = setup.commanders.first_mut() {
            *x = c.commanders;
        }
    }
    Session::new(Book::Shared(&r.book), r.names.clone(), setup)
}

/// The maker of the lobby's tables (`serve::Creator`): links one program
/// for the four checked lists ([`crate::pool::Pool::link`]: the person's in
/// seat 0, the bots' after), seats them at 40 life with one commander each
/// (CR 903.6, 903.7), and gives the table a fresh id, seat token and seeds
/// drawn from `fresh` (W6-4). `cfg` gives the policy and payment option.
pub fn lobby_creator(
    pool: &'static crate::pool::Pool,
    cfg: Config,
    mut fresh: impl FnMut() -> Result<u64, String> + Send + 'static,
    mut hex: impl FnMut() -> Result<String, String> + Send + 'static,
) -> crate::serve::Creator<Book> {
    Box::new(move |lists| {
        let e500 = |e: String| (500, "server", e);
        let refs: Vec<&crate::pool::List> = lists.iter().collect();
        let l = pool.link(&refs).map_err(|e| (400, "unplayable", e))?;
        let seeds = Seeds::draw(None, &mut fresh).map_err(e500)?;
        let setup = gx_server::session::Setup {
            decks: l.decks,
            commanders: l.commanders,
            life: gx_core::control::commander::starting_life(0, N).unwrap_or(40),
            format: 0,
            seed: seeds.game,
            mask: seeds.mask,
            autopay: cfg.autopay,
            start_choice: true,
            ..Default::default()
        };
        let session = Session::new(Book::Own(Arc::new(l.book)), l.names, setup).map_err(e500)?;
        let id = hex().map_err(e500)?;
        Table::new(
            session,
            Config {
                id: format!("t{}", id.get(..10).unwrap_or("0")),
                human: 0,
                token: hex().map_err(e500)?,
                policy: cfg.policy.clone(),
                seed: seeds.game,
                bot_seed: seeds.bots,
                autopay: cfg.autopay,
            },
        )
        .map_err(e500)
    })
}

/// The maker of `gx-web`'s Commander tables (`serve::Maker`): each new
/// table is [`commander_session`] under `cfg`'s id, seat and token, with
/// its own [`Seeds`] drawn from `fresh` (W6-4: never a constant; the game
/// seed is shown only after the game, 17 "Export").
pub fn commander_maker(
    r: &'static RealCmdr,
    cfg: Config,
    mut fresh: impl FnMut() -> Result<u64, String> + Send + 'static,
) -> crate::serve::Maker<Book> {
    Box::new(move |deck| {
        let seeds = Seeds::draw(None, &mut fresh)?;
        let s = commander_session(r, seeds, cfg.autopay, deck)?;
        Table::new(
            s,
            Config {
                id: cfg.id.clone(),
                human: cfg.human,
                token: cfg.token.clone(),
                policy: cfg.policy.clone(),
                seed: seeds.game,
                bot_seed: seeds.bots,
                autopay: cfg.autopay,
            },
        )
    })
}
