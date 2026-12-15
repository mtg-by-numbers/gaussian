//! What answers a decision in a paired game.
//!
//! [`Arm`] is the whole contract: a name, a `reset` for a game, and one
//! answer per posed decision. The harness knows nothing else about how an
//! answer is made, so a search arm joins a run later with no new
//! dependency: it implements [`Arm`] and the schedule is the same one.
//!
//! An arm's seat `s` is asked with `Ctx::seed = decision_seed(game_seed, s,
//! ordinal)`, which depends on the game seed, the seat and that seat's
//! ordinal only, never on which arm sits there ([`gx_policy::seed`]).

use gx_core::control::Decision;
use gx_encode::facts::CardFacts;
use gx_policy::Ctx as PolCtx;
use gx_policy::Policies;
use gx_policy::{Attach, Policy, answer_with_facts};
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use crate::pair::game::{Dv, St};
use crate::pair::{clair_arm, search_arm};

/// The position an arm answers from: the store, the `derived` buffer, the
/// `Scratch` the decision's legal list was posed in, and the program the game
/// plays.
pub struct Pos<'a, 'p> {
    /// The game's store.
    pub g: &'a mut St,
    /// Its `derived` buffer.
    pub d: &'a mut Dv,
    /// The caller's `Scratch`.
    pub x: &'a mut Scratch,
    /// The program the four decks are built from.
    pub program: &'p dyn Program,
    /// The run's printed card facts, attached to every decision a seat is
    /// asked (SRCH-WALK1); a policy that reads none answers as before.
    pub facts: Option<&'p CardFacts>,
}

impl Pos<'_, '_> {
    /// Asks `pol` for one decision, pulling the derived `chars` view first
    /// when `needs_chars` (`Info::needs_chars`).
    pub fn ask<P: Policy + ?Sized>(
        &mut self,
        pol: &mut P,
        needs_chars: bool,
        dec: &Decision,
        codes: &[u32],
        cx: &PolCtx,
    ) -> u16 {
        let chars = if needs_chars {
            match gx_view::chars::pull(&*self.g, &mut *self.d, &self.program, &mut *self.x) {
                Ok(_) => Some(self.d.view()),
                Err(_) => None,
            }
        } else {
            None
        };
        let attach = Attach {
            names: self.program.choosable_names(),
            facts: self.facts,
        };
        answer_with_facts(pol, &mut *self.g, chars, dec, codes, cx, attach)
    }
}

/// A bot a paired game can seat: a baseline now, a search arm later.
pub trait Arm {
    /// The name this arm reports itself under.
    fn name(&self) -> &str;
    /// Starts a game: `seed` is the game seed, `seat` the seat it answers for.
    fn reset(&mut self, seed: u64, seat: u8);
    /// The index in `codes` of the action to take for `dec`.
    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16;
    /// The tree search the last [`Arm::answer`] ran, taken (`pair
    /// --train-record`); `None` when it ran none, and for any arm that never
    /// searches a tree.
    fn take_root(&mut self) -> Option<gx_search::tree::Outcome> {
        None
    }
    /// The game answered `dec` with `codes[i]`, before it is applied (read
    /// only; `pair --report reuse`). Called for every seat's decision.
    fn saw(&mut self, _g: &St, _dec: &Decision, _codes: &[u32], _i: u16) {}
}

/// Any registered policy, as an [`Arm`].
pub struct Bot {
    pol: Box<dyn Policy + Send>,
    needs_chars: bool,
}

impl Bot {
    /// The policy called `name`, or `None` when `policies` has none.
    pub fn of(policies: &Policies, name: &str) -> Option<Bot> {
        let pol = policies.make(name)?;
        let needs_chars = pol.info().needs_chars;
        Some(Bot { pol, needs_chars })
    }
}

impl Arm for Bot {
    fn name(&self) -> &str {
        self.pol.info().name
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.pol.reset(seed, seat);
    }

    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        pos.ask(&mut *self.pol, self.needs_chars, dec, codes, cx)
    }
}

/// The salt `NAME@twin` puts on every seed its arm is given.
pub const TWIN_SALT: u64 = 0x7477_696e_7477_696e;

/// `NAME@twin`: the arm `NAME` with its seeds salted, so it decides as
/// `NAME` would on other seeds of its own. Two arms that are one policy then
/// differ only by luck: an A/A run (the rule design's R1b).
struct Twin<'p> {
    inner: Box<dyn Arm + 'p>,
    name: String,
}

impl Arm for Twin<'_> {
    fn name(&self) -> &str {
        &self.name
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.inner.reset(seed ^ TWIN_SALT, seat);
    }

    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        let salted = PolCtx {
            seed: cx.seed ^ TWIN_SALT,
            ..*cx
        };
        self.inner.answer(pos, dec, codes, &salted)
    }

    fn take_root(&mut self) -> Option<gx_search::tree::Outcome> {
        self.inner.take_root()
    }

    fn saw(&mut self, g: &St, dec: &Decision, codes: &[u32], i: u16) {
        self.inner.saw(g, dec, codes, i);
    }
}

/// `name` with `--defaults` for a search arm (`search_arm::with_defaults`),
/// `@twin` kept last.
pub fn keyed(name: &str, defaults: Option<&str>) -> String {
    match name.strip_suffix("@twin") {
        Some(base) => format!("{}@twin", search_arm::with_defaults(base, defaults)),
        None => search_arm::with_defaults(name, defaults),
    }
}

/// A fresh arm called `name`, or the registry's reason there is none.
///
/// A `search-` name builds a search arm over `program`; `NAME@twin` is
/// `NAME` with salted seeds ([`TWIN_SALT`]); anything else is a policy of
/// `policies`.
pub fn arm<'p>(
    policies: &Policies,
    name: &str,
    program: &'p dyn Program,
    facts: &'p CardFacts,
) -> Result<Box<dyn Arm + 'p>, String> {
    if let Some(base) = name.strip_suffix("@twin") {
        let inner = arm(policies, base, program, facts)?;
        let name = format!("{}@twin", inner.name());
        return Ok(Box::new(Twin { inner, name }));
    }
    if let Some(r) = search_arm::of(policies, name, program, facts) {
        return r;
    }
    if let Some(r) = clair_arm::of(policies, name, program, facts) {
        return r;
    }
    match Bot::of(policies, name) {
        Some(b) => Ok(Box::new(b)),
        None => Err(format!(
            "no arm called {name:?}; the accepted arms are {}, {}",
            search_arm::FORMS,
            policies.names().collect::<Vec<_>>().join(", ")
        )),
    }
}

/// Refuses, before the first decision, an arm whose net has fewer value seats
/// than the game's `seats` (`Spec::check_seats`); other arms pass.
pub fn check_seats(name: &str, seats: usize) -> Result<(), String> {
    let name = name.strip_suffix("@twin").unwrap_or(name);
    match search_arm::named(name) {
        Some(Ok(n)) => n
            .eval
            .check_seats(seats)
            .map_err(|e| format!("{name}: {e}")),
        _ => Ok(()),
    }
}

/// Four fresh arms, one per seat: `candidate` at seat `seat`, `field` at the
/// other three.
///
/// Each is its own instance, so each is reset for its own seat and no arm
/// carries another seat's memory.
pub fn table<'p>(
    policies: &Policies,
    candidate: &str,
    field: &str,
    seat: usize,
    program: &'p dyn Program,
    facts: &'p CardFacts,
) -> Result<[Box<dyn Arm + 'p>; 4], String> {
    let names: [&str; 4] = core::array::from_fn(|s| if s == seat { candidate } else { field });
    seated(policies, names, program, facts)
}

/// Fresh arms, one per seat: `names[s]` at seat `s`, built in seat order, each
/// its own instance as in [`table`].
pub fn seated_for<'p>(
    policies: &Policies,
    names: &[&str],
    program: &'p dyn Program,
    facts: &'p CardFacts,
) -> Result<Vec<Box<dyn Arm + 'p>>, String> {
    names
        .iter()
        .map(|&name| arm(policies, name, program, facts))
        .collect()
}

/// Four fresh arms, one per seat: `names[s]` at seat `s`, built in seat
/// order, each its own instance as in [`table`].
pub fn seated<'p>(
    policies: &Policies,
    names: [&str; 4],
    program: &'p dyn Program,
    facts: &'p CardFacts,
) -> Result<[Box<dyn Arm + 'p>; 4], String> {
    seated_for(policies, &names, program, facts)?
        .try_into()
        .map_err(|_| "four arms".to_owned())
}
