//! `gx-scenario::dsl::words::ability::legs`: the cost words of an activated
//! ability (`cost sacrifice | discard | discard-random | pay life | tap | tap-x |
//! tap-power | add-counter | remove-counter | move-to-hand | move-to-exile |
//! move-this-to-hand | move-this-to-exile`), parsed into [`LegWord`]s.

use super::{FilterWords, LegWord, MAX_COST, filter_words};
use crate::dsl::{Cur, Problem, Tok, err};

pub(super) fn count(c: &mut Cur<'_>, what: &str) -> Result<u16, Problem> {
    let line = c.line;
    u16::try_from(c.uint(what)?)
        .ok()
        .filter(|&n| (1..=MAX_COST as u16).contains(&n))
        .ok_or_else(|| Problem {
            line,
            msg: format!("{what}: 1 to {MAX_COST}"),
        })
}

/// `sacrifice-as-x WHAT "F"` (CR 400.7j): the sacrificed object's number, the
/// source allowed.
fn sacrifice_as_x(c: &mut Cur<'_>, line: u32) -> Result<LegWord, Problem> {
    use gx_prog::spell_legs as leg;
    let k = match c.word("power, toughness, mana-value, another-toughness or another-mana-value")? {
        "power" => leg::SACRIFICE_POWER,
        "toughness" => leg::SACRIFICE_TOUGHNESS,
        "mana-value" => leg::SACRIFICE_MANA_VALUE,
        "another-toughness" => leg::SACRIFICE_OTHER_TOUGHNESS,
        "another-mana-value" => leg::SACRIFICE_OTHER_MANA_VALUE,
        w => return err(line, format!("sacrifice-as-x {w:?}")),
    };
    Ok(LegWord::SacrificeAsX(
        k,
        filter_words(line, &c.string("a filter")?)?,
    ))
}

/// `cost sacrifice this | sacrifice N "F" | sacrifice-another-as-x "F" |
/// sacrifice-as-x WHAT "F" |
/// discard N ["F"] | discard-random N | pay life N | tap N "F" | tap-x "F" | tap-power N "F" |
/// move-to-hand N "F" | move-to-exile N "F" | move-this-to-hand |
/// move-this-to-exile | untap-this | discard-hand | add-counter
/// KIND N | remove-counter KIND N|all`.
pub(super) fn leg(c: &mut Cur<'_>) -> Result<LegWord, Problem> {
    let line = c.line;
    Ok(match c.word("sacrifice, discard or pay")? {
        "sacrifice" if c.peek_word() == Some("this") => {
            c.i += 1;
            LegWord::SacrificeThis
        }
        // CR 107.3a, 602.2b: as many permanents as the announced X.
        "sacrifice-x" => LegWord::SacrificeX(filter_words(line, &c.string("a filter")?)?),
        "sacrifice-another-as-x" => {
            LegWord::SacrificeAnotherAsX(filter_words(line, &c.string("a filter")?)?)
        }
        // CR 400.7j: the sacrificed object's number, the source allowed.
        "sacrifice-as-x" => sacrifice_as_x(c, line)?,
        // CR 400.7j: the number of the object the named leg pays, as X.
        "record-paid" => record_paid(c)?,
        "sacrifice" => {
            let n = count(c, "a sacrifice count")?;
            LegWord::Sacrifice(n, filter_words(line, &c.string("a filter")?)?)
        }
        w @ ("discard" | "discard-random") => {
            let random = w == "discard-random";
            let n = count(c, "a discard count")?;
            let f = match c.toks.get(c.i) {
                Some(Tok::Str(_)) => filter_words(line, &c.string("a filter")?)?,
                _ => FilterWords::default(),
            };
            if random {
                LegWord::DiscardRandom(n, f)
            } else {
                LegWord::Discard(n, f)
            }
        }
        // CR 602.2b: N untapped permanents, one `Choose` decision each.
        "tap" => {
            let n = count(c, "a tap count")?;
            LegWord::Tap(n, filter_words(line, &c.string("a filter")?)?)
        }
        // CR 107.3a, 602.2b: as many untapped permanents as the announced X.
        "tap-x" => LegWord::TapX(filter_words(line, &c.string("a filter")?)?),
        // CR 702.122a: any number of creatures, their total power at least N
        // (up to any power a creature can have).
        "tap-power" => {
            let n = u16::try_from(c.uint("a total power")?).map_err(|_| Problem {
                line,
                msg: "cost tap-power: 0 to 65535".into(),
            })?;
            LegWord::TapPower(n, filter_words(line, &c.string("a filter")?)?)
        }
        // CR 118.3, 602.2b: N permanents returned to hand or exiled.
        "move-to-hand" => {
            let n = count(c, "a move count")?;
            LegWord::MoveToHand(n, filter_words(line, &c.string("a filter")?)?)
        }
        "move-to-exile" => {
            let n = count(c, "a move count")?;
            LegWord::MoveToExile(n, filter_words(line, &c.string("a filter")?)?)
        }
        // CR 118.3, 602.2b, 406.2: N cards of the controller's graveyard exiled.
        "exile-from-graveyard" => {
            let n = count(c, "an exile count")?;
            LegWord::ExileFromGraveyard(n, filter_words(line, &c.string("a filter")?)?)
        }
        // CR 118.3, 602.2b, 400.3: N cards of the controller's graveyard returned to hand.
        "return-from-graveyard" => {
            let n = count(c, "a return count")?;
            LegWord::ReturnFromGraveyard(n, filter_words(line, &c.string("a filter")?)?)
        }
        // CR 118.3, 602.2b: the source itself leaves, so no count and no
        // filter (CR 400.3, 406.2).
        "move-this-to-hand" => LegWord::MoveThisToHand,
        "move-this-to-exile" => LegWord::MoveThisToExile,
        "untap-this" => LegWord::UntapThis,
        "discard-hand" => LegWord::DiscardHand,
        "add-counter" => super::cost_counters::leg(c, true)?,
        "remove-counter" => super::cost_counters::leg(c, false)?,
        "pay" => {
            match c.word("life or energy")? {
                "life" => {}
                "energy" => {
                    let n = u8::try_from(c.uint("energy to pay")?)
                        .ok()
                        .filter(|n| *n > 0);
                    return n.map(LegWord::Energy).ok_or_else(|| Problem {
                        line,
                        msg: "cost pay energy: 1 to 255".into(),
                    });
                }
                _ => return err(line, "cost pay life N or pay energy N"),
            }
            if c.peek_word() == Some("identity") {
                c.i += 1;
                return Ok(LegWord::LifeIdentity);
            }
            if c.peek_word() == Some("half") {
                c.i += 1;
                return Ok(LegWord::LifeHalf);
            }
            let n = u16::try_from(c.uint("life to pay")?).map_err(|_| Problem {
                line,
                msg: "cost pay life: 0 to 65535".into(),
            })?;
            LegWord::Life(n)
        }
        w => {
            return err(
                line,
                format!(
                    "cost {w:?}: sacrifice, discard, pay life, tap, tap-x, tap-power, move-to-hand, move-to-exile, exile-from-graveyard, move-this-to-hand, move-this-to-exile or a counter"
                ),
            );
        }
    })
}

/// `record-paid discard|discard-random|tap|exile-from-graveyard power|mana-value`,
/// or `tap power-object` (the creature itself, read as the ability resolves).
fn record_paid(c: &mut Cur<'_>) -> Result<LegWord, Problem> {
    use gx_prog::{filter::prop, spell::leg, spell_legs};
    let line = c.line;
    let k = match c.word("discard, discard-random, tap or exile-from-graveyard")? {
        "discard" => leg::DISCARD,
        "discard-random" => leg::DISCARD_RANDOM,
        "tap" => leg::TAP_UNTAPPED,
        "exile-from-graveyard" => spell_legs::EXILE_FROM_GRAVEYARD,
        w => return err(line, format!("record-paid {w:?}")),
    };
    let p = match c.word("power, mana-value or power-object")? {
        "power" => prop::POWER,
        "mana-value" => prop::MANA_VALUE,
        "power-object" => prop::POWER | spell_legs::OBJECT,
        w => return err(line, format!("record-paid {w:?}")),
    };
    Ok(LegWord::RecordPaid(k, p))
}
