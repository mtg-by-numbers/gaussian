//! `gx-compile::routine::counter`: the counter ids the compiler writes, as
//! the state-based checks read them.
//!
//! The object ids are `gx-view::sba_cand::counter`'s (`±1/±1`, loyalty,
//! defense, stun, page) and the seat ids are `gx-state::event::counter`'s
//! (poison, rad, energy). `gx-compile` has no edge to either crate, so they
//! are restated here; `gx-bench`'s family test (`real_families.rs`
//! `counter_ids_agree`) holds the three lists equal.

/// +1/+1 (CR 122.1a).
pub const PLUS_ONE: u8 = 1;
/// -1/-1 (CR 122.1a).
pub const MINUS_ONE: u8 = 2;
/// Loyalty (CR 306.5b).
pub const LOYALTY: u8 = 3;
/// Defense (CR 310.4c).
pub const DEFENSE: u8 = 4;
/// Stun (CR 122.1d).
pub const STUN: u8 = 5;
/// Page (CR 122.1).
pub const PAGE: u8 = 6;
/// Lore (CR 122.1, 715.3). 7 to 9 are `gx-view`'s shield, finality and hone.
pub const LORE: u8 = 10;
/// Level (CR 122.1, 711.2).
pub const LEVEL: u8 = 11;
/// Charge (CR 122.1, 722.2).
pub const CHARGE: u8 = 12;
/// Gold (CR 122.1).
pub const GOLD: u8 = 13;
/// Soul (CR 122.1).
pub const SOUL: u8 = 14;
/// Incubation (CR 122.1).
pub const INCUBATION: u8 = 15;
/// Fellowship (CR 122.1).
pub const FELLOWSHIP: u8 = 16;
/// Divinity (CR 122.1).
pub const DIVINITY: u8 = 17;
/// Revival (CR 122.1).
pub const REVIVAL: u8 = 18;
/// Wish (CR 122.1).
pub const WISH: u8 = 19;
/// Bait (CR 122.1).
pub const BAIT: u8 = 20;
/// Stash (CR 122.1).
pub const STASH: u8 = 21;
/// The object counter id of a counter kind (CR 122.1).
pub fn of(k: gx_ir::effect::Counter) -> Result<u8, crate::filter::Refusal> {
    use gx_ir::effect::Counter;
    Ok(match k {
        Counter::PlusOne => PLUS_ONE,
        Counter::MinusOne => MINUS_ONE,
        Counter::Stun => STUN,
        Counter::Page => PAGE,
        Counter::Lore => LORE,
        Counter::Level => LEVEL,
        Counter::Charge => CHARGE,
        Counter::Gold => GOLD,
        Counter::Soul => SOUL,
        Counter::Incubation => INCUBATION,
        Counter::Fellowship => FELLOWSHIP,
        Counter::Divinity => DIVINITY,
        Counter::Revival => REVIVAL,
        Counter::Wish => WISH,
        Counter::Bait => BAIT,
        Counter::Stash => STASH,
        Counter::Loyalty => LOYALTY,
        // CR 122.1: a kind with no rules meaning of its own.
        Counter::Plain(i) => {
            let i = if crate::toggle::on("plain-counters-share-one-id") {
                0
            } else {
                i
            };
            gx_ir::effect::plain_counter_id(i).ok_or("engine:counter kind id")?
        }
        Counter::Keyword(i) => keyword(i)?,
    })
}

/// The first counter-pool id of a keyword counter (`gx-state::event::counter::KEYWORD_FROM`).
pub const KEYWORD_FROM: u8 = 0x80;

/// The counter-pool id of keyword counter `i` (CR 122.1b, 613.1f):
/// [`KEYWORD_FROM`] plus its keyword's signature bit, which layer 6 reads as
/// that keyword (`gx-view::chars::keyword`). A keyword with no signature bit
/// refuses by name.
fn keyword(i: u8) -> Result<u8, crate::filter::Refusal> {
    let name = gx_ir::effect::KEYWORD_COUNTERS
        .get(usize::from(i))
        .ok_or("engine:counter kind id")?;
    let bit = gx_ir::keyword::Keyword::of(name)
        .map(crate::layout::keyword_bit)
        .filter(|b| b.count_ones() == 1 && b.trailing_zeros() < 48)
        .ok_or_else(|| format!("engine:keyword counter {name}"))?;
    // Mutant: the counter lands below the keyword range, where no layer reads it.
    if crate::toggle::on("keyword-counters-plain") {
        return Ok(KEYWORD_FROM - 1);
    }
    Ok(KEYWORD_FROM + bit.trailing_zeros() as u8)
}

/// Poison (CR 122.1f), a seat counter (`gx-state::event::counter`).
pub const SEAT_POISON: u8 = 1;
/// Rad (CR 122.1i), a seat counter.
pub const SEAT_RAD: u8 = 2;
/// Energy (CR 122.1g), a seat counter.
pub const SEAT_ENERGY: u8 = 3;

/// Counters of kind `k` off each object of `on` (CR 122.1, 122.8): at most
/// the counters there are leave (`REMOVE_COUNTERS`).
pub(super) fn remove_counters(
    on: &gx_ir::filter::ObjSet,
    k: gx_ir::effect::Counter,
    count: &gx_ir::value::Value,
    alone: bool,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), crate::filter::Refusal> {
    let id = of(k)?;
    let n = super::amount(count, c, t)?;
    // Mutant: the counters are put on, not removed.
    let op = if crate::toggle::on("remove-counters-adds") {
        "ADD_COUNTERS"
    } else {
        "REMOVE_COUNTERS"
    };
    super::each_obj(on, alone, false, t, c, |o| format!("{op} {o}, #{id}, {n}"))
}

/// Counters of kind `k` onto each object of `on` (CR 122.1).
pub(super) fn add_counters(
    on: &gx_ir::filter::ObjSet,
    k: gx_ir::effect::Counter,
    count: &gx_ir::value::Value,
    alone: bool,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), crate::filter::Refusal> {
    let id = of(k)?;
    let n = super::amount(count, c, t)?;
    super::each_obj(on, alone, false, t, c, |o| {
        format!("ADD_COUNTERS {o}, #{id}, {n}")
    })
}

/// Move counters of kind `k` from `from` onto `to` (CR 122.5): `count` `None`
/// moves every counter of that kind (`cap = 0`); `Some(Fixed(n))` with `n` in
/// `1..=255` moves up to `n` counters (`cap = n` in operand `c`'s high byte).
/// An `EventSubject` endpoint loops over the trigger's event group (CR 603.2).
pub(super) fn move_counters(
    from: gx_ir::filter::ObjRef,
    to: gx_ir::filter::ObjRef,
    k: gx_ir::effect::Counter,
    count: Option<&gx_ir::value::Value>,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), crate::filter::Refusal> {
    use gx_ir::filter::ObjRef;
    use gx_ir::value::Value;
    let id = of(k)?;
    let cap: u16 = match count {
        None => 0,
        Some(Value::Fixed(n)) if *n <= 0 => return Ok(()),
        Some(Value::Fixed(n)) if *n <= 255 => *n as u16,
        Some(_) => return Err("engine:move counters count".into()),
    };
    let word = (cap << 8) | u16::from(id);
    if from != ObjRef::EventSubject && to != ObjRef::EventSubject {
        let (a, b) = (super::resolve_obj(from, t)?, super::resolve_obj(to, t)?);
        t.lines.push(format!("MOVE_COUNTERS {a}, {b}, #{word}"));
        return Ok(());
    }
    if !t.trigger {
        return Err("engine:event subject outside a trigger".into());
    }
    let group = super::event_group_filter_ref(c);
    let member = t.reg()?;
    let operand = |o: ObjRef, t: &mut super::Text<'_>| match o {
        ObjRef::EventSubject => Ok(format!("r{member}")),
        o => super::resolve_obj(o, t),
    };
    let (a, b) = (operand(from, t)?, operand(to, t)?);
    let head = t.lines.len();
    t.lines.push(String::new());
    t.lines.push(format!("MOVE_COUNTERS {a}, {b}, #{word}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{member}, {group}, #{end}");
    }
    Ok(())
}
