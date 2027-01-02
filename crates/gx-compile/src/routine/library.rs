//! `gx-compile::routine::library`: library instructions (CR 701.23, 701.24, 400.6) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Search { max, exact, filter }` | `LOAD rK, #max \| min << 8`; `SEARCH rK, #filter, ctx.controller` | 701.23 |
//! | `SearchUpTo { max, .. }` | the amount of `max` (read now, before the search); `MAX rK, <amount>, #0` where the number can be below 0; `MIN rK, <amount>, #254`; `SEARCH rK, #filter, ctx.controller` (the minimum is 0; an X of 0 poses no choice, and a `Shuffle` after it still runs) | 107.3, 701.23a, 701.24a |
//! | `SearchPair { pair, .. }` | [`pair`]: `LOAD rK, #n`; `SET_OP s<n>, s<n>, #0`; `SEARCH rK, #head, ctx.controller` (header word, `n` filter rows) | 701.23b |
//! | `SearchZones` | [`zones`]: `CHOOSE_MAY` about the library when the text says "and/or", then `SEARCH` with a header word that names the zones | 701.23a, 701.23b |
//! | `Shuffle(players)` | `SHUFFLE p` per player | 701.24a |
//! | `Put { Selected, Battlefield, tapped }` | `BATCH_OPEN`; `FOR_EACH_IN r, s0, #end`; `PUT_ONTO_BATTLEFIELD r, ctx.controller, #tapped`; `NEXT`; `BATCH_CLOSE` | 400.6, 614.1d |
//! | `Put { Selected, .. }` of a one-card search that a later `Moved(k)` reads | the put as below, then `LOAD rN, #0` (before it) and, after it, `TEST rY, #zone, rN`; `JUMP_IF rY`; `LOAD rN, #0`: `rN` holds the card as the object it became, or 0 when none was found or it did not reach the zone the put names (`put_read`; the register a draw's drawn card uses). For the graveyard the put is `MOVE rN, #3, #0` in a loop over `s0`, and the test takes a card in exile too | 400.7, 400.7j, 608.2c, 614.1 |
//! | `Put { Selected, Hand \| Graveyard }` | `MOVE_SET s0, #zone, #0` | 400.6 |
//! | `Scry(You, n)` | `SCRY ctx.controller, #n, ctx.controller`; `SET_OP s0, s0, #0` | 701.22 |
//! | `Surveil(You, n)` | `SURVEIL ctx.controller, #n`; `SET_OP s0, s0, #0` | 701.25 |
//! | `LookTake`, `RevealUntil`, `RevealFound` | [`look`]'s | 701.20, 401.4 |
//! | `Hideaway` | [`hidden`]'s (brief M1T-10) | 702.75a |
//! | `SplitFound { take, to, rest }` | [`split_found`]'s: a look's choice of `take` among the found cards, then two puts | 701.23a, 400.6 |
//! | `ExileTop { player, n }` | `TAKE_TOP sN, seat, n`; `MOVE_SET sN, #(exile, in library order), #3` | 401.1, 406.1, 406.2, 608.2c |
//!
//! `SEARCH`'s counts ride in its result register (`max | min << 8`, loaded
//! just before): the filter operand is a constant offset and the op has no
//! third value slot. `min` is `max` for an exact search with no stated
//! quality (CR 701.23d), else 0: a search for a quality may find fewer (CR
//! 701.23b). The found cards land in set register `s0`. A second search while
//! the found set is still live refuses `engine:two searches`; a `Put` before
//! any search refuses
//! `compile:selected without search`; a search in a mana ability refuses
//! `engine:search in a mana ability` (a mana ability resolves in its
//! activation, where no choice is posed).
//!
//! `SCRY` and `SURVEIL` answer in set register `s0` (the cards picked, then
//! each position of an order), so the routine asks for one set register
//! through the `SET_OP s0, s0, #0` that clears it after the op. They take
//! any amount, and follow a search in the same body only once the found cards are
//! put away (else `engine:scry after search`: they would overwrite those in `s0`).

pub(in crate::routine) mod look;
mod pair;
mod zones;

use super::cast_permit::permit;
use super::{Compiled, Text, each_obj_ops, each_seat, filter_ref, hidden, player};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::effect::Destination;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::library::{Chosen, Dest, FaceDown, Library, Turned};
use gx_ir::value::Value;
use look::looked;
pub(super) use zones::library_searched;

/// Whether the routine so far holds a search: a `SEARCH` that is not a
/// look's choice (`look`).
pub(in crate::routine) fn searched(t: &Text<'_>) -> bool {
    look::open_lines(t).iter().any(|l| l.starts_with("SEARCH ")) && !look::looked(t)
}

/// The checks every search makes before it compiles (CR 701.23): one player
/// searching their own library (with `other`, another's too), one result, no other found set live.
fn guards(
    (searcher, owner): (&PlayerRef, &PlayerRef),
    other: bool,
    into: u8,
    c: &Compiled,
    t: &Text<'_>,
) -> Result<(), Refusal> {
    // A player searches their own library, or the controller another's (`search`).
    if owner != searcher && !other {
        return Err("engine:search another library".into());
    }
    if into != 0 {
        return Err("engine:search result".into());
    }
    if look::looked(t) {
        return Err("engine:two library sets".into());
    }
    if t.found_live {
        return Err("engine:two searches".into());
    }
    if c.in_mana_ability() {
        return Err("engine:search in a mana ability".into());
    }
    Ok(())
}

/// `SEARCH`'s seat operand, the library's owner. The engine reads another player's (`other`) again
/// from the op as it poses the choice, so a register keeps it.
fn whose(owner: &PlayerRef, other: bool, t: &mut Text<'_>) -> Result<String, Refusal> {
    let who = player(owner, t)?;
    if !other {
        return Ok(who);
    }
    let r = t.reg()?;
    t.lines.push(format!("ADD r{r}, {who}, #0"));
    Ok(format!("r{r}"))
}

/// Compiles a `Library::Search` or `Library::SearchUpTo` instruction into `t`
/// (CR 701.23, 107.3).
fn search(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let (searcher, owner, filter, into) = match x {
        Library::Search {
            searcher,
            owner,
            filter,
            into,
            ..
        }
        | Library::SearchUpTo {
            searcher,
            owner,
            filter,
            into,
            ..
        } => (searcher, owner, filter, *into),
        _ => return Err("compile:search".into()),
    };
    let other = searcher != owner;
    guards((searcher, owner), *searcher == PlayerRef::You, into, c, t)?;
    let filter = if crate::toggle::on("search-filter-ignored") {
        &Filter::Any
    } else {
        filter
    };
    // CR 702.124j: the name a "partner with" ability carries is read through the
    // source's pair (`Program::meld_pair`); any other name refuses as before.
    let f = if matches!(x, Library::SearchUpTo { distinct: true, .. }) {
        pair::different_names(filter, other, c, t)?
    } else if !other && super::linked::partner::is_partner(filter) {
        super::operand::filter_ref_partner(c, filter, t)?
    } else if other {
        zones::other(filter, c, t)?
    } else {
        filter_ref(c, filter, t)?
    };
    let who = whose(owner, other, t)?;
    // A counted maximum is read now, before the search (CR 107.3, 608.2c).
    let counted = match x {
        Library::SearchUpTo { max, .. } => Some(up_to_count(max, c, t)?),
        _ => None,
    };
    let k = t.reg()?;
    c.library = true;
    if let Some(n) = counted {
        // A number below 0 is 0 (CR 107.1b): `SEARCH` refuses a count word
        // past 0xFFFF, so a negative one must not reach it.
        let n = if may_be_negative(max_of(x)) {
            // Wrong compile (scenario mutant, CR 107.1b): below 0 reads as 1.
            let floor = u8::from(crate::toggle::on("search-up-to-negative-reads-one"));
            t.lines.push(format!("MAX r{k}, {n}, #{floor}"));
            format!("r{k}")
        } else {
            n
        };
        // 255 means any number: a count past 254 is 254. The minimum is 0.
        t.lines.push(format!("MIN r{k}, {n}, #{UP_TO_MOST}"));
    } else if let Library::Search { max, exact, .. } = x {
        let min = if *exact && *filter == Filter::Any {
            *max
        } else {
            0
        };
        t.lines.push(format!(
            "LOAD r{k}, #{}",
            u16::from(*max) | u16::from(min) << 8
        ));
    }
    if crate::toggle::on("search-ignored") {
        t.lines.push("SET_OP s0, s0, #0".into());
    } else {
        t.lines.push(format!("SEARCH r{k}, {f}, {who}"));
    }
    let most = match x {
        Library::Search { max, .. } => *max,
        Library::SearchUpTo {
            max: Value::Fixed(1),
            ..
        } => 1,
        _ => UP_TO_MOST,
    };
    t.found_live = true;
    t.last_search = Some((most, *searcher));
    t.found_shown = false;
    super::results::found(t);
    t.library_asked = Some(None);
    Ok(())
}

/// The most cards a counted search asks for: `SEARCH`'s count word 255 is
/// "any number" (CR 701.23a).
const UP_TO_MOST: u8 = 254;

/// The maximum of a counted search.
fn max_of(x: &Library) -> &Value {
    match x {
        Library::SearchUpTo { max, .. } => max,
        _ => &Value::X,
    }
}

/// Whether the number can be below 0 (a creature's power, a constant): a
/// subtraction is already held at 0 (`routine::arith::amount`), a count and
/// the greatest of a property start at 0.
fn may_be_negative(v: &Value) -> bool {
    match v {
        Value::Fixed(n) => *n < 0,
        Value::Bound(_) => true,
        Value::When(_, v) => may_be_negative(v),
        Value::Expr(e) => match &**e {
            Expr::Of(p, _) | Expr::Sum(p, _) => matches!(p, Prop::Power | Prop::Toughness),
            Expr::Add(a, b) | Expr::Mul(a, b) | Expr::Div(a, b, _) => {
                may_be_negative(a) || may_be_negative(b)
            }
            _ => false,
        },
        _ => false,
    }
}

/// The operand holding a counted search's maximum (`routine::amount`).
fn up_to_count(max: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    // Wrong compile (scenario mutant, CR 107.3): the count is read as 1.
    if crate::toggle::on("search-up-to-reads-one") {
        return Ok("#1".into());
    }
    // Wrong compile (scenario mutant, CR 107.3): the count is any number.
    if crate::toggle::on("search-up-to-reads-any") {
        return Ok(format!("#{UP_TO_MOST}"));
    }
    super::amount(max, c, t)
}

/// Compiles `x` into `t`, noting a library set it used (`s1`, `SEARCH`, `SCRY`, `SURVEIL`).
pub(super) fn line(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let start = t.lines.len();
    dispatch(x, c, t)?;
    look::note_lines(start, t);
    Ok(())
}

/// Compiles `Library::Shuffle(p)` (CR 701.24a), after a batched move when one is open.
fn shuffle(p: &PlayerSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    c.library = true;
    if t.batched {
        super::dest::defer_player_shuffle(p, t)
    } else {
        each_seat(p, true, t, |s| format!("SHUFFLE {s}"))
    }
}

/// Compiles `Library::ShuffleIfSearched(p)` (CR 101.2, 701.23a, 701.24a): sets bit 8 on the seat
/// operand so `shuffle_op` skips seats currently barred from searching.
fn shuffle_if_searched(p: &PlayerSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    c.library = true;
    let PlayerSet::One(r) = p else {
        return shuffle(p, c, t);
    };
    let mark = t.next;
    let tmp = t.reg()?;
    let s = player(r, t)?;
    t.lines.push(format!("ADD r{tmp}, {s}, #256"));
    t.lines.push(format!("SHUFFLE r{tmp}"));
    t.release(mark, c);
    Ok(())
}

fn dispatch(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match x {
        Library::Search { .. } | Library::SearchUpTo { .. } => search(x, c, t)?,
        Library::SearchPair { .. } => pair::search(x, c, t)?,
        Library::SearchZones(z) => zones::search(z, c, t)?,
        Library::Shuffle(p) => shuffle(p, c, t)?,
        Library::ShuffleIfSearched(p) => shuffle_if_searched(p, c, t)?,
        Library::Put {
            from: Chosen::Selected(0),
            to,
            tapped,
            controller,
        } => {
            if !searched(t) && !crate::toggle::on("search-ignored") {
                return Err("compile:selected without search".into());
            }
            c.library = true;
            let who = match to {
                Dest::Battlefield => player(controller, t)?,
                Dest::BattlefieldTurned(_) if *controller != super::put_counter::OWNER_EACH => {
                    player(controller, t)?
                }
                Dest::BattlefieldUnderOwner
                | Dest::BattlefieldTurned(_)
                | Dest::BattlefieldAttacking
                | Dest::Zone(_) => String::new(),
            };
            if t.this_way.read() {
                return put_read(*to, *tapped, &who, c, t);
            }
            put_found(*to, *tapped, &who, None, t)?;
        }
        Library::Put {
            from: Chosen::Set(set),
            to: to @ (Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTurned(_)),
            tapped,
            controller,
        } => put_set(set, (*to, *tapped, controller), c, t)?,
        Library::Put { .. } => return Err("engine:put of a set".into()),
        Library::Scry(who, n) => look(who, n, "SCRY", c, t)?,
        Library::Surveil(who, n) => look(who, n, "SURVEIL", c, t)?,
        Library::LookTake { .. } => look::take(x, c, t)?,
        Library::RevealUntil { .. } => look::until(x, c, t)?,
        Library::RevealFound(into) => look::found(*into, c, t)?,
        Library::Hideaway { n, link } => hidden::hideaway(*n, *link, c, t)?,
        Library::ExilePlayable {
            owner,
            n,
            choose_one,
            play,
        } => super::m1p::impulse::line((owner, n), *choose_one, play, c, t)?,
        Library::LookArrange { .. }
        | Library::RevealArrange { .. }
        | Library::LookOther { .. }
        | Library::RevealArrangeCounters { .. } => super::m1p::look::arrange(x, c, t)?,
        Library::PutFoundOnTop(n) => super::m1p::look::found_on_top(*n, c, t)?,
        Library::RevealUntilRest { .. } => super::m1p::reveal::until_rest(x, c, t)?,
        Library::ExileUntil { .. } => super::m1p::reveal::exile_until(x, c, t)?,
        Library::SplitFound {
            take,
            to,
            tapped,
            controller,
            rest,
        } => split_found(*take, (*to, *tapped, controller), *rest, c, t)?,
        Library::ExileTop { player, n } => exile_top(player, n, EXILE_IN_ORDER, c, t)?,
        Library::ExileTopFaceDown { player, n } => {
            exile_top(player, n, EXILE_IN_ORDER | EXILE_FACE_DOWN, c, t)?;
        }
        Library::PutAttacking { .. } => put_attacking(x, c, t)?,
        Library::MayPlayUntil { .. } | Library::MayPlayLinked { .. } => permit(x, c, t)?,
        Library::RevealMatching { .. }
        | Library::RevealTops { .. }
        | Library::RevealAtRandom { .. } => super::reveal_set::line(x, c, t)?,
    }
    Ok(())
}

/// [`put_set_battlefield`], the permanents it makes kept when a later instruction reads them (CR 400.7j).
fn put_set(
    set: &ObjSet,
    (to, tapped, controller): (Dest, bool, &PlayerRef),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let made = super::results::arriving(t)?;
    put_set_battlefield(set, to, tapped, controller, c, t)?;
    super::results::arrived(made, c, t)
}

/// `PUT_ONTO_BATTLEFIELD`'s transformed flag bit (`gx-core::exec::library::put_flag::TRANSFORMED`, CR 712.11a).
const PUT_TRANSFORMED: u8 = 2;
/// `PUT_ONTO_BATTLEFIELD`'s flipped flag bit (`gx-core::exec::library::put_flag::FLIPPED`, CR 710.2).
const PUT_FLIPPED: u8 = 64;
/// `PUT_ONTO_BATTLEFIELD`'s owner-control flag bit (`gx-core::exec::library::put_flag::OWNER`, CR 110.2a).
const PUT_OWNER: u8 = 32;

/// `PUT_ONTO_BATTLEFIELD`'s face-down flag bit (`gx-core::exec::library::put_flag::FACE_DOWN`, CR 708.3); the
/// profile (gx-view `ce::part::face_down`) is in the bits from 8.
const PUT_FACE_DOWN: u16 = 128;

/// The flag bits of a put with another face up or face down, else 0. The subtype a face-down
/// profile has is named in the program's list `st`.
fn turned_flag(to: Dest, st: &crate::filter::Subtypes) -> Result<u16, Refusal> {
    let Dest::BattlefieldTurned(turned) = to else {
        return Ok(0);
    };
    let down = |profile: u16| PUT_FACE_DOWN | profile << 8;
    Ok(match turned {
        Turned::Transformed => PUT_TRANSFORMED.into(),
        Turned::Flipped => PUT_FLIPPED.into(),
        Turned::FaceDown(FaceDown::Plain) => down(0),
        Turned::FaceDown(FaceDown::Cyberman) => {
            st.id("Cyberman")?;
            down(4)
        }
        Turned::FaceDown(FaceDown::Artifact5) => down(5),
        Turned::FaceDown(FaceDown::Forest) => {
            st.id("Forest")?;
            down(6)
        }
        // CR 701.40a, 701.58a: the profiles `MANIFEST` gives (gx-view `ce::part::face_down`).
        // Wrong compile (scenario mutant): it is a plain face-down creature, which no cost turns up.
        Turned::FaceDown(FaceDown::Manifested | FaceDown::Cloaked)
            if crate::toggle::on("chosen-manifest-is-plain") =>
        {
            down(0)
        }
        Turned::FaceDown(FaceDown::Manifested) => down(3),
        Turned::FaceDown(FaceDown::Cloaked) => down(1),
    })
}

/// Whether the cards a search or a look found go to `to` one after the other: those of a library that are
/// manifested or cloaked (CR 701.40e, 701.58e). A set named in any other way ([`put_set_battlefield`])
/// enters together.
fn one_at_a_time(to: Dest) -> bool {
    use FaceDown::{Cloaked, Manifested};
    matches!(
        to,
        Dest::BattlefieldTurned(Turned::FaceDown(Manifested | Cloaked))
    )
}

/// `PUT_ONTO_BATTLEFIELD` flag bits and whether the card enters under its own
/// owner (`PUT_OWNER`, CR 110.2a, 614.1d, 712.11a).
fn put_flags(
    to: Dest,
    tapped: bool,
    controller: &PlayerRef,
    t: &Text<'_>,
) -> Result<(u16, bool), Refusal> {
    let turned = turned_flag(to, t.st)?;
    let under_owner = to == Dest::BattlefieldUnderOwner
        || (turned != 0 && *controller == super::put_counter::OWNER_EACH);
    // Wrong compile (scenario mutant): drops tapped bit when setting PUT_OWNER.
    let drop_tap = under_owner && crate::toggle::on("put-under-owner-drops-tapped");
    let owner = if under_owner { PUT_OWNER } else { 0 };
    let flags = u16::from(tapped && !drop_tap) | turned | u16::from(owner);
    Ok((flags, under_owner))
}

/// Compiles `Library::Put { from: Chosen::Set(set), to: Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTurned(_), .. }`
/// (CR 400.6, 614.1d, 110.2a, 400.7, 712.11a), iterating `Moved`/`MovedWhere` sets
/// through `mill_this_way::each_moved`.
fn put_set_battlefield(
    set: &ObjSet,
    to: Dest,
    tapped: bool,
    controller: &PlayerRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (flags, under_owner) = put_flags(to, tapped, controller, t)?;
    c.library = true;
    let enter = super::entering::take(t);
    if let Some((k, f)) = super::results::as_set(set, t) {
        let mark = t.next;
        let who = if under_owner {
            "ctx.controller".to_owned()
        } else {
            player(controller, t)?
        };
        // CR 400.7, 400.7j: the one target an earlier move of this routine
        // took names the object it is now, as the put leaves it.
        let follow = super::results::target_at(usize::from(k), t)
            .filter(|_| !crate::toggle::on("put-return-leaves-target-register"));
        let pin = t.pin_returned(set)?; // CR 400.7, 608.2c: a reveal's put is read later
        if let Some((i, held)) = follow.and_then(|i| Some((i, t.this_way.comes_back(i)?)))
            && !t.batched
        {
            // CR 713.8c: the delayed trigger holds both cards of a melded permanent.
            t.lines.push(format!("COLLECT_NEXT s{held}"));
            // Wrong compile (CR 603.7c): the trigger holds the cards as the exile left them, so one
            // that nothing returned is acted on again.
            let held = if crate::toggle::on("delayed-holds-card-left-in-exile") {
                super::results::moved_reg(k, t)?
            } else {
                held
            };
            t.this_way.note_became(i, held);
        }
        // CR 701.24a, 708.6: the cards of a shuffled pile arrive in a random order.
        t.this_way.random = t.this_way.piles.contains(&usize::from(k));
        c.unordered = c.unordered.saturating_sub(u8::from(t.this_way.random));
        super::mill_this_way::each_moved_ops(k, f, !t.batched, c, t, |o, lines| {
            if let Some(r) = pin {
                lines.push(format!("LOAD r{r}, {o}"));
                lines.push(format!("PUT_ONTO_BATTLEFIELD r{r}, {who}, #{flags}"));
                super::entering::with(&enter, &format!("r{r}"), lines);
                return;
            }
            lines.push(format!("PUT_ONTO_BATTLEFIELD {o}, {who}, #{flags}"));
            super::entering::with(&enter, o, lines);
            if let Some(i) = follow {
                lines.push(format!("LOAD r{i}, {o}"));
            }
        })?;
        if core::mem::take(&mut t.this_way.random) {
            return Err("compile:shuffled pile".into());
        }
        c.regs = c.regs.max(t.next);
        t.next = mark;
        return Ok(());
    }
    let who = if under_owner {
        "ctx.controller".to_owned()
    } else {
        player(controller, t)?
    };
    // CR 400.7, 608.2c: a later instruction reads the object this made.
    if let Some(r) = t.pin_returned(set)? {
        if let Some(cards) = super::follow::both_cards(set, t)? {
            let s = super::sacrifice::free_set(t, "returned")?;
            t.note_returned_set(s);
            t.lines.push(format!("COLLECT_NEXT s{s}"));
            t.lines.push("BATCH_OPEN".into());
            super::follow::each_card(&cards, t, |o, lines| {
                lines.push(format!("PUT_ONTO_BATTLEFIELD {o}, {who}, #{flags}"));
                super::entering::with(&enter, o, lines);
            });
            t.lines.push("BATCH_CLOSE".into());
            return Ok(());
        }
        return each_obj_ops(set, (false, true, !enter.is_empty()), t, c, |o, lines| {
            lines.push(format!("LOAD r{r}, {o}"));
            lines.push(format!("PUT_ONTO_BATTLEFIELD r{r}, {who}, #{flags}"));
            super::entering::with(&enter, &format!("r{r}"), lines);
        });
    }
    each_obj_ops(
        set,
        (t.batched, true, !enter.is_empty()),
        t,
        c,
        |o, lines| {
            lines.push(format!("PUT_ONTO_BATTLEFIELD {o}, {who}, #{flags}"));
            super::entering::with(&enter, o, lines);
        },
    )
}

/// Compiles [`Library::PutAttacking`] (CR 508.4, 506.3, 400.6, 110.2a, 122.6).
fn put_attacking(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::PutAttacking {
        from,
        controller,
        tapped,
        counters,
        at,
        walker,
    } = x
    else {
        return Err("engine:put attacking shape".into());
    };
    let tapped = *tapped;
    if c.in_mana_ability() || t.batched {
        return Err("engine:put attacking in a mana ability or batch".into());
    }
    let set_reg = if t.lines.last().map(String::as_str) == Some("COLLECT_NEXT s0") {
        0
    } else {
        let s = super::sacrifice::free_set(t, "put attacking")?;
        t.lines.push(format!("COLLECT_NEXT s{s}"));
        s
    };
    let attacks = !crate::toggle::on("put-card-attacking-not-attacking");
    if attacks {
        super::tokens::next_attacking(at.as_ref(), c, t)?;
    }
    let (mark, start) = (t.next, t.lines.len());
    let counters = counters
        .as_ref()
        .filter(|_| !crate::toggle::on("put-attacking-drops-counters"));
    match (from, counters) {
        (Chosen::Set(set), None) => {
            put_set_battlefield(set, Dest::Battlefield, tapped, controller, c, t)?;
        }
        (Chosen::Set(set), Some((k, n))) => {
            super::put_counter::line_with(set, (*controller, tapped), (*k, n), c, t)?;
        }
        _ => return Err("engine:put attacking shape".into()),
    }
    t.release(mark, c);
    if t.this_way.read() {
        super::results::arrived(Some((set_reg, start)), c, t)?;
    }
    if attacks {
        t.lines.push(super::tokens::NEXT_ATTACK_OFF.into());
        super::tokens::enter_attacking_in(set_reg, at.as_ref(), *walker, c, t)?;
    }
    Ok(())
}

/// `MOVE_SET`'s zone operand: exile (`zone_code::EXILE`, 5), cards moved in
/// library order (`gx-core::exec::position::IN_LIBRARY_ORDER`, bit 4 of the
/// position byte; CR 401.1, 406.1, 406.2).
pub(super) const EXILE_IN_ORDER: u16 = 0x10 << 8 | 5;
/// `MOVE_SET`'s zone operand for exile.
pub(super) const EXILED: u16 = 5;
/// The bit of the same operand for cards exiled face down
/// (`gx-core::exec::position::FACE_DOWN`; CR 406.3).
pub(crate) const EXILE_FACE_DOWN: u16 = 0x20 << 8;
/// `MOVE_SET`'s cause operand: `Cause::Exile` (`gx-state::zone`).
pub(super) const EXILE: u8 = 3;

/// Compiles [`Library::ExileTop`] and [`Library::ExileTopFaceDown`], which differ in the zone
/// operand `to` (CR 401.1, 406.1, 406.2, 406.3, 608.2c):
/// `TAKE_TOP sN, seat, n`; `MOVE_SET sN, #(exile, in library order), #3`.
/// The top `n` cards of `who`'s library move to face-up exile in one batch
/// with cause `Exile`; `sN` then holds only the cards that arrived in exile
/// (a card a replacement sent elsewhere is dropped, CR 614.1a) and is
/// recorded for a later `Moved(k)` / `MovedWhere(k, f)` / `Sum(_, Moved(k))`
/// read (CR 400.7j).
fn exile_top(
    who: &PlayerRef,
    n: &Value,
    to: u16,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:exile top in a mana ability".into());
    }
    if t.batched {
        return Err("engine:exile top in a batch".into());
    }
    if let Value::Fixed(k) = n
        && (*k < 0 || *k > i16::MAX.into())
    {
        return Err("engine:exile top amount".into());
    }
    let reg = super::sacrifice::free_set(t, "exile top")?;
    // CR 406.1, 608.2c: a later instruction of the body reads the single card
    // this exiled (`ObjRef::Exiled`), pinned in its own scalar register.
    let dst = if matches!(n, Value::Fixed(1)) && format!("{:?}", t.effects).contains("Exiled(") {
        let r = t.reg()?;
        t.exiled.push(r);
        Some(r)
    } else {
        None
    };
    let mark = t.next;
    let seat = player(who, t)?;
    let count = super::amount(n, c, t)?;
    c.library = true;
    t.lines.push(format!("TAKE_TOP s{reg}, {seat}, {count}"));
    c.regs = c.regs.max(t.next);
    t.next = mark;
    t.lines.push(format!("MOVE_SET s{reg}, #{to}, #{EXILE}"));
    if let Some(r) = dst {
        t.lines.push(format!("LOAD r{r}, #0"));
        let next = t.pc() + 1;
        t.lines.push(format!("FOR_EACH_IN r{r}, s{reg}, #{next}"));
    }
    super::results::leave(t, t.this_way.at, super::results::Place::Set(reg));
    super::results::capture(reg, true, t)?;
    super::linked::moved(reg, to, t)
}

/// `SEARCH`'s counts flag for a look's choice among `s1`
/// (`gx-core::exec::library::SEARCH_LOOK`).
const SEARCH_LOOK: u32 = 0x8000;

/// Whether `to` puts cards directly onto the battlefield (the shared test for `search_look::ENTER`).
pub(in crate::routine) const fn enters_battlefield(to: Dest) -> bool {
    matches!(
        to,
        Dest::Battlefield
            | Dest::BattlefieldUnderOwner
            | Dest::BattlefieldTurned(_)
            | Dest::BattlefieldAttacking
    )
}

/// The `SEARCH_LOOK` counts word flag when `to` puts cards onto the battlefield.
pub(in crate::routine) const fn look_enter(to: Dest) -> u32 {
    if enters_battlefield(to) {
        gx_prog::op::search_look::ENTER
    } else {
        0
    }
}

/// Compiles [`Library::SplitFound`] (CR 701.23a, 608.2d, 609.3, 400.6):
/// `SET_OP s1, s0, #1` (the found cards offered); `LOAD rK, #take | take << 8
/// | 0x8000`; `SEARCH rK, #any, ctx.controller` (the searcher chooses `take`
/// of them as the instruction resolves, all when fewer, into `s0`); `SET_OP
/// s1, s0, #3` (the others); the chosen to `to`; `SET_OP s0, s1, #1`; the
/// others to `rest`. `rest` onto the battlefield refuses `engine:split found
/// rest`.
fn split_found(
    take: u8,
    (to, tapped, controller): (Dest, bool, &PlayerRef),
    rest: Dest,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !searched(t) {
        return Err("compile:selected without search".into());
    }
    if enters_battlefield(rest) {
        return Err("engine:split found rest".into());
    }
    let who = player(controller, t)?;
    c.library = true;
    let f = filter_ref(c, &Filter::Any, t)?;
    let k = t.reg()?;
    t.lines.push("SET_OP s1, s0, #1".into());
    // Wrong compile (CR 608.2d): the searcher must take every found card.
    let n = if crate::toggle::on("split-found-takes-all") {
        u32::from(u8::MAX >> 1)
    } else {
        u32::from(take)
    };
    let enter = if enters_battlefield(to) {
        gx_prog::op::search_look::ENTER | gx_prog::op::search_look::KEEP_IF_EMPTY
    } else {
        0
    };
    super::operand::emit_search_look_counts(k, SEARCH_LOOK | enter | n << 8 | n, c, t);
    // Wrong compile (CR 608.2d): the searcher is never asked, every found
    // card is chosen.
    if crate::toggle::on("split-found-choice-skipped") {
        t.lines.push("SET_OP s0, s1, #1".into());
    } else {
        t.lines.push(format!("SEARCH r{k}, {f}, ctx.controller"));
    }
    t.lines.push("SET_OP s1, s0, #3".into());
    // Wrong compile (CR 608.2d): the chosen go where the others
    // should, and the others where the chosen should.
    let (first, second) = if crate::toggle::on("split-found-swapped") {
        ((rest, false), (to, tapped))
    } else {
        ((to, tapped), (rest, false))
    };
    put_found(first.0, first.1, &who, None, t)?;
    t.lines.push("SET_OP s0, s1, #1".into());
    // Wrong compile (CR 608.2d): the others go to the graveyard.
    let second = if crate::toggle::on("split-found-rest-to-graveyard") {
        (Dest::Zone(Destination::Graveyard), false)
    } else {
        second
    };
    put_found(second.0, second.1, &who, None, t)?;
    t.library_done = t.lines.len();
    Ok(())
}

/// The most cards the live search finds, from the `LOAD` its `SEARCH` reads.
pub(in crate::routine) fn found_max(t: &Text<'_>) -> Option<u16> {
    let at = t.lines.iter().rposition(|l| l.starts_with("SEARCH "))?;
    let load = t.lines[..at]
        .iter()
        .rev()
        .find(|l| l.starts_with("LOAD "))?;
    let n: u16 = load.rsplit('#').next()?.trim().parse().ok()?;
    Some(n & 0xFF)
}

/// A put of the one found card that a later instruction reads (CR 400.7,
/// 608.2c): the put as [`put_found`] makes it, then the card as the object it
/// became in register `rN` (`ObjSet::Moved(k)` over a single card, the register
/// a draw's drawn card uses). `rN` holds 0, so a read finds nothing, when the
/// search found no card or a replacement sent it to another zone than `to`
/// (CR 614.1); a card put into a graveyard is found in exile too (CR 400.7j).
fn put_read(
    to: Dest,
    tapped: bool,
    who: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:found read of several cards".into());
    }
    if found_max(t) != Some(1) {
        if matches!(to, Dest::Zone(_)) {
            // CR 608.2c, 400.7: several cards one `MOVE_SET` moved stay in `s0`, those that arrived.
            put_found(to, tapped, who, None, t)?;
            super::results::leave(t, t.this_way.at, super::results::Place::Set(0));
            return Ok(());
        }
        let all = super::sacrifice::free_set_past_library(t, "found cards")?;
        t.lines.push(format!("COLLECT_NEXT s{all}"));
        let since = Some((all, t.lines.len()));
        put_found(to, tapped, who, None, t)?;
        return super::results::arrived(since, c, t);
    }
    let zone = match to {
        Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTurned(_) => {
            Zone::Battlefield
        }
        Dest::Zone(Destination::Hand) => Zone::Hand,
        Dest::Zone(Destination::Graveyard) => Zone::Graveyard,
        Dest::Zone(Destination::Exile | Destination::ExileFaceDown) => Zone::Exile,
        Dest::BattlefieldAttacking | Dest::Zone(_) => return Err("engine:put zone".into()),
    };
    let reg = t.reg()?;
    t.lines.push(format!("LOAD r{reg}, #0"));
    match to {
        Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTurned(_) => {
            put_found(to, tapped, who, Some(reg), t)?;
        }
        Dest::BattlefieldAttacking | Dest::Zone(_) => {
            // Wrong compile (scenario mutant, CR 400.7, 608.2c): the card is
            // read before the move, as the object that left the library.
            let old = crate::toggle::on("found-read-is-the-old-object");
            // CR 400.7j: `MOVE` leaves the card in the register wherever it went; `MOVE_SET` keeps
            // only what arrived.
            let one = zone == Zone::Graveyard && !old;
            if !old && !one {
                put_found(to, tapped, who, None, t)?;
            }
            let head = t.pc();
            t.lines.push(String::new());
            if one {
                t.lines.push(format!("MOVE r{reg}, #3, #0"));
            }
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            t.lines[head] = format!("FOR_EACH_IN r{reg}, s0, #{end}");
            if old {
                put_found(to, tapped, who, None, t)?;
            } else if one {
                t.clear_found();
            }
        }
    }
    read_card(reg, zone, c, t)
}

/// Leaves the card in register `reg`, which a put to `zone` moved, for a later read
/// (`ObjSet::Moved(k)` over a single card): 0 when it is not in `zone`, nor, for a graveyard, in exile.
pub(in crate::routine) fn read_card(
    reg: u8,
    zone: Zone,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // The card is read only where the put sent it: a put a replacement
    // stopped, or sent elsewhere, leaves nothing to read (CR 614.1, 400.7).
    let yes = t.reg()?;
    // CR 400.7j, 614.6: a card exiled instead of being put into the graveyard is found in exile.
    // Wrong compile: only in the graveyard.
    let only = crate::toggle::on("found-read-only-in-the-graveyard");
    let there = match zone {
        Zone::Graveyard if !only => {
            Filter::AnyOf(vec![Filter::Zone(zone), Filter::Zone(Zone::Exile)])
        }
        _ => Filter::Zone(zone),
    };
    let f = filter_ref(c, &there, t)?;
    t.lines.push(format!("TEST r{yes}, {f}, r{reg}"));
    let at = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("LOAD r{reg}, #0"));
    let after = t.pc();
    t.lines[at] = format!("JUMP_IF r{yes}, #{after}");
    // Wrong compile (scenario mutant, CR 400.7, 608.2c): the read finds nothing.
    if crate::toggle::on("found-read-is-empty") {
        t.lines.push(format!("LOAD r{reg}, #0"));
    }
    super::results::leave(t, t.this_way.at, super::results::Place::Card(reg));
    c.regs = c.regs.max(t.next);
    Ok(())
}

/// The found cards of set register `s0` to `to` (CR 400.6): onto the
/// battlefield (`tapped`, CR 614.1d) under `who`'s control, one batch, the
/// loop in register `r` (a new one when `None`); or to your hand,
/// graveyard or exile by one `MOVE_SET`.
pub(in crate::routine) fn put_found(
    to: Dest,
    tapped: bool,
    who: &str,
    r: Option<u8>,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match to {
        Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTurned(_) => {
            let turned = turned_flag(to, t.st)?;
            let under_owner = to == Dest::BattlefieldUnderOwner || (turned != 0 && who.is_empty());
            let owner = if under_owner { PUT_OWNER } else { 0 };
            let flags = u16::from(tapped) | turned | u16::from(owner);
            let seat = if under_owner { "ctx.controller" } else { who };
            let r = match r {
                Some(r) => r,
                None => t.reg()?,
            };
            // CR 701.40e, 701.58e: cards of a library are manifested or cloaked one at a time.
            let at_once = !one_at_a_time(to);
            if at_once {
                t.lines.push("BATCH_OPEN".into());
            }
            let head = t.pc();
            t.lines.push(String::new());
            t.lines
                .push(format!("PUT_ONTO_BATTLEFIELD r{r}, {seat}, #{flags}"));
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if at_once {
                t.lines.push("BATCH_CLOSE".into());
            }
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_IN r{r}, s0, #{end}");
            }
        }
        Dest::Zone(Destination::Hand) => {
            // Every player who saw the card sees it go to the hand (CR 400.2, 701.20a).
            let cause = u16::from(t.found_shown) * gx_prog::op::SHOWN_MOVE;
            t.lines.push(format!("MOVE_SET s0, #1, #{cause}"));
        }
        Dest::Zone(Destination::Graveyard) => t.lines.push("MOVE_SET s0, #3, #0".into()),
        // CR 406.1, 607.2a: the found cards exiled, linked where the face reads a link.
        Dest::Zone(Destination::Exile) => {
            t.lines.push(format!("MOVE_SET s0, #{EXILED}, #{EXILE}"));
            super::linked::moved(0, EXILED, t)?;
        }
        Dest::Zone(Destination::ExileFaceDown) => {
            // Wrong compile (scenario mutant, CR 406.3): exiles face up so all players see it.
            let to = if crate::toggle::on("search-exile-face-down-is-face-up") {
                EXILED
            } else {
                EXILED | EXILE_FACE_DOWN
            };
            t.lines.push(format!("MOVE_SET s0, #{to}, #{EXILE}"));
            super::linked::moved(0, EXILED, t)?;
        }
        Dest::BattlefieldAttacking | Dest::Zone(_) => return Err("engine:put zone".into()),
    }
    t.clear_found();
    Ok(())
}

/// The `SURVEIL` of `k` cards for `who` that a later instruction reads (CR 608.2c, 701.25a): how many
/// cards stayed on top, in a register, and when it asks for them the cards put into the graveyard this way, in a set
/// of their own. A card that something sent elsewhere is no card in the graveyard, which the reader
/// asks (CR 614.6).
fn surveil_read(who: &str, k: &str, t: &mut Text<'_>) -> Result<String, Refusal> {
    let kept = t.reg()?;
    if t.performed.wants(t.this_way.at) {
        t.performed.record(t.this_way.at, kept);
    }
    let mut into = u16::from(kept);
    if t.this_way.read() {
        let s = super::sacrifice::free_set_past_library(t, "surveil")?;
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        super::results::record_this_way_reg(t, s);
        into |= u16::from(s + 1) << 8;
    }
    Ok(format!("SURVEIL {who}, {k}, #{into}"))
}

/// Compiles a `SCRY` or `SURVEIL` of `n` for `who` (CR 701.22, 701.25).
fn look(
    who: &PlayerRef,
    n: &Value,
    op: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let name = op.to_lowercase();
    if c.in_mana_ability() {
        return Err(format!("engine:{name} in a mana ability"));
    }
    if searched(t) {
        if t.found_live {
            return Err(format!("engine:{name} after search"));
        }
        // The found cards are put away, and no later line finds them in `s0` (CR 608.2c).
        t.library_done = t.lines.len();
    }
    if look::looked(t) {
        return Err("engine:two library sets".into());
    }
    c.library = true;
    // Engine point `scry-ignored` (CR 701.22a): the scry is never run.
    if op == "SCRY" && crate::toggle::on("scry-ignored") {
        t.lines.push("SET_OP s0, s0, #0".into());
        return Ok(());
    }
    let (who, k) = (player(who, t)?, super::amount(n, c, t)?);
    let line = if op == "SCRY" {
        format!("SCRY {who}, {k}, {who}")
    } else if t.performed.wants(t.this_way.at) || t.this_way.read() {
        surveil_read(&who, &k, t)?
    } else {
        format!("SURVEIL {who}, {k}")
    };
    t.lines.push(line);
    t.lines.push("SET_OP s0, s0, #0".into());
    Ok(())
}
