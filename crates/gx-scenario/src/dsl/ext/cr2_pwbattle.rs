//! `gx-scenario::dsl::ext::cr2_pwbattle`: the `pwbattle` lane's expectation and
//! setup words. `defense @b N` (setup) puts N defense counters on a
//! battle and (expectation) reads them back (CR 310.4c). The engine reads
//! the parsed word in `run::engine::ext::cr2_pwbattle`.

use super::{Arg, Cur, ExtWord, Problem};

/// Expectation words of the `pwbattle` lane.
pub(super) const EXPECTS: &[ExtWord] = &[ExtWord {
    name: "defense",
    parse: handle_and_number,
    help: "defense @b N: the battle has N defense counters (CR 310.4c)",
}];

/// Setup words of the `pwbattle` lane.
pub(super) const SETUPS: &[ExtWord] = &[ExtWord {
    name: "defense",
    parse: handle_and_number,
    help: "defense @b N: put N defense counters on the battle (CR 310.4b)",
}];

/// `@handle N`.
fn handle_and_number(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    let n = c.uint("a defense number")?;
    Ok(vec![Arg::Handle(h), Arg::Int(i64::from(n))])
}
