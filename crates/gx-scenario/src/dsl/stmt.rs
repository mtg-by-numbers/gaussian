//! `gx-scenario::dsl::stmt`: the `[setup]`, `[actions]` and `[expect]`
//! statements and the tape (docs/hld/16-scenarios.md, "Grammar").
//! Parsing is tooling: it allocates.

use super::*;

pub(super) fn setup_stmt(c: &mut Cur<'_>) -> Result<Setup, Problem> {
    let line = c.line;
    let kw = c.word("a setup keyword")?;
    Ok(match kw {
        "life" => Setup::Life(c.seat()?, c.int("a life total")?),
        "card" => {
            let owner = c.seat()?;
            let zone = c.zone()?;
            let name = c.string("a card name")?;
            let mut copies = 1;
            let mut handle = None;
            let mut flags = Vec::new();
            while let Some(w) = c.peek_word() {
                c.i += 1;
                match w {
                    // 16 "Grammar": `["x" N]`, two tokens.
                    "x" => {
                        copies = c.uint("a number of copies after x")?;
                        if copies == 0 {
                            return err(line, "copies x 0");
                        }
                    }
                    "as" => handle = Some(c.handle()?),
                    "tapped" => flags.push(Flag::Tapped),
                    "face-down" => flags.push(Flag::FaceDown),
                    "sick" => flags.push(Flag::Sick),
                    "counter" => {
                        let k = c.word("a counter kind")?.to_string();
                        flags.push(Flag::Counter(k, c.uint("a counter number")?));
                    }
                    "controller" => flags.push(Flag::Controller(c.seat()?)),
                    "damage" => flags.push(Flag::Damage(c.uint("damage")?)),
                    "deathtouched" => flags.push(Flag::Deathtouched),
                    "token" => flags.push(Flag::Token),
                    "attached" => flags.push(Flag::Attached(c.handle()?)),
                    "commander" => flags.push(Flag::Commander),
                    "phased-out" => flags.push(Flag::PhasedOut),
                    "back-face" => flags.push(Flag::BackFace),
                    _ => return err(line, format!("unknown card flag {w:?}")),
                }
            }
            if handle.is_some() && copies > 1 {
                return err(line, "a handle names one card: drop xN or the handle");
            }
            Setup::Card {
                owner,
                zone,
                name,
                copies,
                handle,
                flags,
            }
        }
        "commander" => commander(c)?,
        "turn" => {
            let seat = c.seat()?;
            let step = c.word("a step")?;
            if !STEPS.contains(&step) {
                return err(line, format!("not a step: {step:?}"));
            }
            let mut number = 1;
            if c.peek_word() == Some("number") {
                c.i += 1;
                number = c.uint("a turn number")?;
            }
            Setup::Turn {
                seat,
                step: step.to_string(),
                number,
            }
        }
        "priority" | "rad" | "poison" | "energy" | "experience" | "tickets" | "spells-cast"
        | "lands-played" => setup_seat_fact(c, kw, line)?,
        "mana" => {
            let s = c.seat()?;
            let m = c.word("mana")?;
            if !is_mana(m) {
                return err(line, format!("bad mana {m:?}"));
            }
            Setup::Mana(s, m.to_string())
        }
        _ => match ext::find(kw, ext::Kind::Setup) {
            Some((g, w)) => Setup::Ext(ext::fact(c, g, w)?),
            None => return err(line, format!("unknown setup keyword {kw:?}")),
        },
    })
}

fn setup_seat_fact(c: &mut Cur<'_>, kw: &str, line: u32) -> Result<Setup, Problem> {
    let s = c.seat()?;
    Ok(match kw {
        "priority" => {
            let passed = if c.peek_word() == Some("passed") {
                c.i += 1;
                u8::try_from(c.uint("passed count")?).map_err(|_| Problem {
                    line,
                    msg: "passed count past 255".into(),
                })?
            } else {
                0
            };
            Setup::Priority(s, passed)
        }
        "rad" => Setup::Rad(s, c.uint("rad counters")?),
        "poison" => Setup::Poison(s, c.uint("poison counters")?),
        "energy" => Setup::Energy(s, c.uint("energy counters")?),
        "experience" => Setup::Experience(s, c.uint("experience counters")?),
        "tickets" => Setup::Tickets(s, c.uint("ticket counters")?),
        "spells-cast" => {
            let n = u16::try_from(c.uint("spells cast")?).map_err(|_| Problem {
                line,
                msg: "spells-cast past 65535".into(),
            })?;
            Setup::SpellsCast(s, n)
        }
        _ => {
            let n = u8::try_from(c.uint("lands played")?).map_err(|_| Problem {
                line,
                msg: "lands-played past 255".into(),
            })?;
            Setup::LandsPlayed(s, n)
        }
    })
}

/// `commander SEAT "Name" [ZONE] [chooses C...] [as @h]`: the card and where
/// it starts, and the colours it chooses before the game (CR 903.4b).
fn commander(c: &mut Cur<'_>) -> Result<Setup, Problem> {
    let owner = c.seat()?;
    let name = c.string("a card name")?;
    let mut zone = None;
    let mut chosen = 0u8;
    let mut handle = None;
    while let Some(w) = c.peek_word() {
        match w {
            // CR 903.4b: the colour this commander chooses before the game.
            "chooses" => {
                c.i += 1;
                chosen |= super::words::face::colour_words(c, "chooses")?;
            }
            "as" => {
                c.i += 1;
                handle = Some(c.handle()?);
            }
            _ => match Zone::parse(w) {
                Some(z) if zone.is_none() => {
                    c.i += 1;
                    zone = Some(z);
                }
                _ => break,
            },
        }
    }
    Ok(Setup::Commander {
        owner,
        name,
        handle,
        zone: zone.unwrap_or(Zone::Command),
        chosen,
    })
}

pub(super) fn tape(c: &mut Cur<'_>) -> Result<TapeEntry, Problem> {
    let line = c.line;
    let kind = c.word("a tape kind")?;
    Ok(match kind {
        "coin" => match c.word("heads or tails")? {
            "heads" => TapeEntry::Coin(true),
            "tails" => TapeEntry::Coin(false),
            w => return err(line, format!("coin {w:?}: heads or tails")),
        },
        "die" => {
            let sides = c.uint("die sides")?;
            let value = c.uint("a die result")?;
            if sides == 0 || value == 0 || value > sides {
                return err(line, format!("die {sides} {value}: result in 1..={sides}"));
            }
            TapeEntry::Die { sides, value }
        }
        "pick" => {
            let bound = c.uint("a bound")?;
            let value = c.uint("a pick")?;
            if value >= bound {
                return err(line, format!("pick {bound} {value}: pick in 0..{bound}"));
            }
            TapeEntry::Pick { bound, value }
        }
        "shuffle" => {
            let seat = c.seat()?;
            let mut order = Vec::new();
            while !c.done() {
                order.push(c.uint("a library position")?);
            }
            let mut sorted = order.clone();
            sorted.sort_unstable();
            if sorted.is_empty() || sorted.iter().enumerate().any(|(i, &p)| p as usize != i + 1) {
                return err(line, "shuffle order must be a permutation of 1..=n");
            }
            TapeEntry::Shuffle { seat, order }
        }
        "seating" => TapeEntry::Seating(c.seat()?),
        _ => {
            return err(
                line,
                format!("tape {kind:?}: one of coin, die, pick, shuffle, seating"),
            );
        }
    })
}

fn arg(c: &mut Cur<'_>) -> Result<Arg, Problem> {
    let line = c.line;
    if let Some(Tok::Str(_)) = c.toks.get(c.i) {
        return Ok(Arg::Name(c.string("a name")?));
    }
    let w = c.word("an argument")?;
    if let Some(h) = parse_handle(w) {
        return Ok(Arg::Handle(h));
    }
    if let Some(s) = parse_seat(w) {
        return Ok(Arg::Seat(s));
    }
    if let Ok(n) = w.parse::<i64>() {
        return Ok(Arg::Int(n));
    }
    if w.starts_with('{') {
        return if is_mana(w) {
            Ok(Arg::Mana(w.to_string()))
        } else {
            err(line, format!("bad mana {w:?}"))
        };
    }
    let ok = w
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'+' || b == b'/');
    if ok {
        Ok(Arg::Word(w.to_string()))
    } else {
        err(line, format!("bad argument {w:?}"))
    }
}

/// Mana in braces: `{2}{G}{W/U}{C}{X}`.
pub(super) fn is_mana(w: &str) -> bool {
    let mut rest = w;
    if rest.is_empty() {
        return false;
    }
    while !rest.is_empty() {
        let Some(r) = rest.strip_prefix('{') else {
            return false;
        };
        let Some(end) = r.find('}') else {
            return false;
        };
        let sym = &r[..end];
        let ok = !sym.is_empty()
            && sym
                .bytes()
                .all(|b| b.is_ascii_digit() || b"WUBRGCXSP/".contains(&b));
        if !ok {
            return false;
        }
        rest = &r[end + 1..];
    }
    true
}

/// Whether `play`'s arguments have a shape it takes: `play @h`, `play @h face
/// N`, `play @h up`, `play @h up mana` or `play @h suspend` (CR 116.2a,
/// 116.2b, 701.58c, 116.2f).
fn play_shape_ok(args: &[Arg]) -> bool {
    match args {
        [Arg::Handle(_)] => true,
        [Arg::Handle(_), Arg::Word(w), Arg::Int(_)] => w == "face" || w == "use",
        [Arg::Handle(_), Arg::Word(w)] => {
            w == "up"
                || w == "suspend"
                || w == "foretell"
                || w == "plot"
                || w == "given-plot"
                || w == "end-effect"
                || w == "unlock-left"
                || w == "unlock-right"
        }
        [Arg::Handle(_), Arg::Word(w), Arg::Word(m)] => w == "up" && m == "mana",
        _ => false,
    }
}

pub(super) fn action(c: &mut Cur<'_>) -> Result<Action, Problem> {
    let line = c.line;
    let seat = c.seat()?;
    let v = c.word("a verb")?;
    let verb = Verb::parse(v).ok_or_else(|| Problem {
        line,
        msg: format!("unknown verb {v:?}"),
    })?;
    let mut args = Vec::new();
    while !c.done() {
        args.push(arg(c)?);
    }
    let shape_ok = match verb {
        Verb::Pass | Verb::Keep | Verb::Mulligan | Verb::Concede => args.is_empty(),
        Verb::Play => play_shape_ok(&args),
        Verb::Cast | Verb::Activate => matches!(args.first(), Some(Arg::Handle(_))),
        Verb::Choose | Verb::Order | Verb::Unbuilt => !args.is_empty(),
        Verb::Attack => {
            matches!(
                args.as_slice(),
                [Arg::Handle(_), Arg::Seat(_) | Arg::Handle(_)]
            ) || is_done(&args)
                // `attack band @h` joins a band, `attack band done` closes it (CR 508.1e).
                || matches!(args.as_slice(), [Arg::Word(b), Arg::Handle(_) | Arg::Word(_)] if b == "band")
        }
        Verb::Block => {
            matches!(args.as_slice(), [Arg::Handle(_), Arg::Handle(_)]) || is_done(&args)
        }
        Verb::PassTo => {
            matches!(args.as_slice(), [Arg::Seat(_), Arg::Word(s)] if s == "empty" || STEPS.contains(&s.as_str()))
        }
        Verb::Op => matches!(args.first(), Some(Arg::Word(w)) if is_op_name(w)),
        Verb::Convoke | Verb::Delve => args.is_empty(),
    };
    if !shape_ok {
        return err(
            line,
            format!("{v}: wrong arguments (see 16-scenarios, grammar)"),
        );
    }
    Ok(Action { seat, verb, args })
}

/// `attack done`, `block done`: the declaration is finished (16).
fn is_done(args: &[Arg]) -> bool {
    matches!(args, [Arg::Word(w)] if w == "done")
}

/// `chosen-word @h N`: the index of the word the handle's permanent chose as
/// it entered, 0 first (CR 614.12b, 607.2f).
fn chosen_word(c: &mut Cur<'_>) -> Result<Expect, Problem> {
    let h = c.handle()?;
    let n = c.uint("a word index")?;
    match u8::try_from(n) {
        Ok(n) => Ok(Expect::ChosenWord(h, n)),
        Err(_) => crate::dsl::err(c.line, format!("chosen-word {n}: at most 255")),
    }
}

/// An op name of gx-prog's op set (16: `op NAME`, NAME from `gx-prog::op`).
pub fn is_op_name(w: &str) -> bool {
    gx_prog::op::Opcode::from_name(w).is_some()
}

/// An event kind name of 03's catalogue (`ZoneMove`, `LoseLife`).
pub fn is_event_name(w: &str) -> bool {
    (0..128u8)
        .filter_map(gx_state::event::EventKind::from_u8)
        .any(|k| k.name() == w)
}

/// `offered amount LO..HI`: the amounts the pending choice lists are exactly
/// `LO` to `HI`; `offered amount N` and `not-offered amount N`: whether it
/// lists `N` (a combat damage division, CR 510.1c, 702.19b; or another
/// amount, as a divided spell's share, 601.2d). A range is `[amount, LO, HI]`
/// and one amount `[amount, N]` after the `choose` verb.
fn amount(c: &mut Cur<'_>, want: bool) -> Result<Expect, Problem> {
    let line = c.line;
    let w = c.word("an amount N or a range LO..HI")?;
    let num = |s: &str| s.parse::<u32>().ok().map(i64::from);
    let mut args = vec![Arg::Word("amount".into())];
    match w.split_once("..") {
        None => match num(w) {
            Some(n) => args.push(Arg::Int(n)),
            None => return err(line, format!("offered amount {w:?}: N or LO..HI")),
        },
        Some((lo, hi)) => match (num(lo), num(hi)) {
            // The runner reads each amount of the range: keep it short.
            (Some(lo), Some(hi)) if lo <= hi && hi - lo <= 4096 && want => {
                args.extend([Arg::Int(lo), Arg::Int(hi)]);
            }
            (Some(_), Some(_)) if !want => {
                return err(line, "not-offered amount takes one amount, not a range");
            }
            _ => {
                return err(
                    line,
                    format!("offered amount {w:?}: LO..HI with LO <= HI, at most 4096 apart"),
                );
            }
        },
    }
    Ok(Expect::Offered(want, Verb::Choose, args))
}

/// The argument of `offered choose`: a card name, `@h`, `done`, an entry
/// choice's word or a seat.
fn choose_args(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    if matches!(c.toks.get(c.i), Some(Tok::Str(_))) {
        return Ok(vec![Arg::Name(c.string("a card name")?)]);
    }
    Ok(match c.peek_word() {
        Some(w) if w.starts_with('@') => {
            vec![Arg::Word("choose".into()), Arg::Handle(c.handle()?)]
        }
        // `choose done`: the choice may stop here (CR 701.23b).
        Some("done") => vec![Arg::Word(c.word("done")?.to_string())],
        // `choose Goblin` / `choose U`: a subtype or a colour word of
        // an entering permanent's choice (CR 614.1c, 205.3m, 105.1).
        Some(w) if super::parse_seat(w).is_none() => {
            vec![Arg::Word(c.word("a subtype or a colour")?.to_string())]
        }
        _ => vec![Arg::Seat(c.seat()?)],
    })
}

/// The rest of `offered cast @h`: the listed cast's mode, its face in the second byte. Nothing is
/// the printed cast; `as face-down|prototype|flashback` a cast-as mode (CR 708.4, 719.3, 702.34a);
/// `face F cast-as M` that face, in the mode of that number (CR 601.3e).
fn cast_mode(c: &mut Cur<'_>) -> Result<i64, Problem> {
    let line = c.line;
    if c.done() {
        return Ok(0);
    }
    if c.peek_word() == Some("face") {
        c.word("face")?;
        let face = c.uint("a face")?;
        if c.word("cast-as")? != "cast-as" {
            return err(line, "offered cast @h face F cast-as M");
        }
        return Ok(i64::from(face) << 8 | i64::from(c.uint("a cast-as number")?));
    }
    match (c.word("as")?, c.word("face-down, prototype or flashback")?) {
        ("as", "face-down") => Ok(6),
        ("as", "prototype") => Ok(1 << 8 | 4),
        ("as", "flashback") => Ok(8),
        _ => err(
            line,
            "offered cast @h: nothing, as face-down, as prototype or as flashback",
        ),
    }
}

/// `offered VERB ARG...`: `attack @h SEAT|@w`, `block @b @a`, `activate @h [N]`,
/// `cast @h [as face-down]`, `cast @h face F cast-as M`, `choose SEAT|@h|done`, `amount N|LO..HI`, `target @h`.
fn offered(c: &mut Cur<'_>, want: bool) -> Result<Expect, Problem> {
    let line = c.line;
    let verb = c.word("attack, block, activate, cast, choose, mode, amount or target")?;
    if verb == "amount" {
        return amount(c, want);
    }
    if verb == "choose" {
        return Ok(Expect::Offered(want, Verb::Choose, choose_args(c)?));
    }
    // `mode N` or `mode done`: the pending mode decision's entry (CR 601.2b).
    if verb == "mode" {
        let arg = match c.peek_word() {
            Some("done") => Arg::Word(c.word("done")?.into()),
            _ => Arg::Int(i64::from(c.uint("a mode index")?)),
        };
        return Ok(Expect::Offered(want, Verb::Choose, vec![arg]));
    }
    // `gift none` or `gift pN`: the pending gift decision's entry (CR 601.2b, 702.174a).
    if verb == "gift" {
        let arg = match c.peek_word() {
            Some("none") => {
                c.word("none")?;
                Arg::Int(0)
            }
            _ => Arg::Int(i64::from(c.seat()?.0) + 1),
        };
        return Ok(Expect::Offered(want, Verb::Choose, vec![arg]));
    }
    // `convoke` / `delve`: the mana window's single open action (CR 702.51a, 702.126a, 702.66a).
    if verb == "convoke" {
        return Ok(Expect::Offered(want, Verb::Convoke, Vec::new()));
    }
    if verb == "delve" {
        return Ok(Expect::Offered(want, Verb::Delve, Vec::new()));
    }
    // `attack band @h`: the band choice lists that attacker (CR 508.1e).
    if verb == "attack" && c.peek_word() == Some("band") {
        let b = Arg::Word(c.word("band")?.to_string());
        return Ok(Expect::Offered(
            want,
            Verb::Attack,
            vec![b, Arg::Handle(c.handle()?)],
        ));
    }
    let h = c.handle()?;
    let (verb, rest) = match verb {
        "attack" => match c.peek_word() {
            Some(w) if w.starts_with('@') => (Verb::Attack, Arg::Handle(c.handle()?)),
            _ => (Verb::Attack, Arg::Seat(c.seat()?)),
        },
        "block" => (Verb::Block, Arg::Handle(c.handle()?)),
        "cast" => (Verb::Cast, Arg::Int(cast_mode(c)?)),
        "activate" if c.done() => (Verb::Activate, Arg::Int(0)),
        "activate" => (Verb::Activate, Arg::Int(c.int("an ability index")?)),
        // The pending target decision's candidates (CR 115.1, 115.5).
        "target" => return Ok(Expect::Offered(want, Verb::Choose, vec![Arg::Handle(h)])),
        v => {
            return err(
                line,
                format!("offered {v:?}: attack, block, activate, cast, convoke, delve or target"),
            );
        }
    };
    Ok(Expect::Offered(want, verb, vec![Arg::Handle(h), rest]))
}

/// `poison|rad|energy|experience|tickets SEAT N`: a seat's counters of that kind.
fn seat_counters(c: &mut Cur<'_>, kw: &str) -> Result<Expect, Problem> {
    let (s, n) = (c.seat()?, c.uint("counters")?);
    Ok(match kw {
        "poison" => Expect::Poison(s, n),
        "rad" => Expect::Rad(s, n),
        "energy" => Expect::Energy(s, n),
        "tickets" => Expect::Tickets(s, n),
        _ => Expect::Experience(s, n),
    })
}

pub(super) fn expect(c: &mut Cur<'_>) -> Result<Expect, Problem> {
    let line = c.line;
    let kw = c.word("an expectation")?;
    Ok(match kw {
        "life" => Expect::Life(c.seat()?, c.int("a life total")?),
        "count" => Expect::Count(c.seat()?, c.zone()?, c.uint("a count")?),
        "zone" => Expect::Zone(c.handle()?, c.zone()?),
        "stale" => Expect::Stale(c.handle()?),
        "live" => Expect::Live(c.handle()?),
        "events" => {
            let k = c.word("an event kind")?;
            if !is_event_name(k) {
                return err(line, format!("event kind {k:?}: UpperCamel, as in 03"));
            }
            Expect::Events(k.to_string(), c.uint("an event count")?)
        }
        "decision" if c.peek_word() == Some("none") => {
            c.i += 1;
            Expect::NoDecision
        }
        "decision" => {
            let s = c.seat()?;
            let k = c.word("a decision kind")?.to_string();
            let step = match c.peek_word() {
                Some(w) if STEPS.contains(&w) => {
                    c.i += 1;
                    Some(w.to_string())
                }
                _ => None,
            };
            Expect::Decision(s, k, step)
        }
        "pool" => Expect::Pool(c.seat()?, c.uint("mana units")?),
        "lost" => Expect::Lost(c.seat()?),
        "alive" => Expect::Alive(c.seat()?),
        "tapped" => Expect::Tapped(c.handle()?),
        "untapped" => Expect::Untapped(c.handle()?),
        "attacking" | "blocking" | "blocked" | "out-of-combat" | "banded" | "unbanded" => {
            Expect::Combat(c.handle()?, CombatFact::of(kw))
        }
        "offered" | "not-offered" => offered(c, kw == "offered")?,
        "poison" | "rad" | "energy" | "experience" | "tickets" => seat_counters(c, kw)?,
        "cmd-damage" => Expect::CmdDamage(c.seat()?, c.handle()?, c.uint("damage")?),
        "winner" if c.peek_word() == Some("none") => {
            c.i += 1;
            Expect::Winner(None)
        }
        "winner" => Expect::Winner(Some(c.seat()?)),
        "castable" => Expect::Castable(c.handle()?, true),
        "not-castable" => Expect::Castable(c.handle()?, false),
        "counter" => {
            let h = c.handle()?;
            let k = c.word("a counter kind")?.to_string();
            Expect::Counter(h, k, c.uint("a counter number")?)
        }
        "damage" => Expect::Damage(c.handle()?, c.uint("damage")?),
        "power" => Expect::Power(c.handle()?, c.int("power")?),
        "toughness" => Expect::Toughness(c.handle()?, c.int("toughness")?),
        "loyalty" => Expect::Loyalty(c.handle()?, c.int("loyalty")?),
        "defense" => Expect::Defense(c.handle()?, c.int("defense")?),
        "tape-empty" => Expect::TapeEmpty,
        "attached" => Expect::AttachedTo(c.handle()?, c.handle()?),
        "unattached" => Expect::Unattached(c.handle()?),
        "token" => Expect::Token(c.handle()?, c.string("a token's size or subtype")?),
        w @ ("subtype" | "not-subtype") => {
            Expect::Subtype(c.handle()?, c.word("a subtype")?.into(), w == "subtype")
        }
        // `chosen-type @h NAME`: the creature type it chose as it entered
        // (CR 614.1c, 614.12, 205.3m).
        "chosen-type" => Expect::ChosenType(c.handle()?, c.word("a subtype")?.into()),
        // `chosen-colour @h W|U|B|R|G`: the colour it chose (CR 105.1).
        "chosen-colour" => Expect::ChosenColour(c.handle()?, c.word("a colour")?.into()),
        // `chosen-word @h N`: the index of the word it chose (CR 607.2f).
        "chosen-word" => chosen_word(c)?,
        // `chosen-player @h pN`: the player it chose (CR 614.12, 607.2).
        "chosen-player" => Expect::ChosenPlayer(c.handle()?, c.seat()?),
        "deck" => Expect::Deck(c.seat()?, c.word("verdict")?.to_string()),
        "controller" => Expect::Controller(c.handle()?, c.seat()?),
        "mode" => {
            let h = c.handle()?;
            let mut mask = 0u32;
            loop {
                mask |= 1u32.checked_shl(c.uint("a mode index")?).unwrap_or(0);
                if c.done() {
                    break Expect::Mode(h, mask);
                }
            }
        }
        "library" => {
            let s = c.seat()?;
            let mut hs = vec![c.handle()?];
            while !c.done() {
                hs.push(c.handle()?);
            }
            Expect::Library(s, hs)
        }
        "share" => {
            let h = c.handle()?;
            Expect::Share(h, c.uint("a target index")?, c.uint("a share")?)
        }
        // `picked @h... hidden...`: the earlier picks of the open APNAP round
        // as the pending decision's seat sees them (CR 101.4b, 101.4a).
        "picked" => Expect::Picked(picked_list(c)?),
        _ => match ext::find(kw, ext::Kind::Expect) {
            Some((g, w)) => Expect::Ext(ext::fact(c, g, w)?),
            None => return err(line, format!("unknown expectation {kw:?}")),
        },
    })
}

/// The arguments of a `picked` expectation: a handle for each pick the seat
/// knows, with the number of its votes in a vote (CR 701.38a), `hidden` for
/// a card 101.4a leaves face down (CR 101.4b); or the votes for each word.
fn picked_list(c: &mut Cur<'_>) -> Result<Vec<Pick>, Problem> {
    let votes = |c: &Cur<'_>| {
        c.peek_word()
            .is_some_and(|w| w.bytes().all(|b| b.is_ascii_digit()))
    };
    let mut ps = Vec::new();
    while let Some(w) = c.peek_word() {
        if w == "hidden" {
            c.i += 1;
            ps.push(Pick::Hidden);
        } else if w.starts_with('@') {
            let h = c.handle()?;
            let votes = if votes(c) {
                c.uint("a number of votes")?
            } else {
                0
            };
            ps.push(Pick::Card(h, votes));
        } else if votes(c) {
            ps.push(Pick::Word(c.uint("a number of votes")?));
        } else {
            break;
        }
    }
    Ok(ps)
}
