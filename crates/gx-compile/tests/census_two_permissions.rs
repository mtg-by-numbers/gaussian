//! When two permissions let a player cast one card and only one of them exiles the spell afterwards, the
//! player says which one they use (CR 601.2, 601.3, 614.1a). The engine asks where both are at the card's
//! own cost, or only one is free. It takes the exiling one unasked where one has another price, and for a
//! cast face down or as an Adventure or an Omen (#7831, `gx-core`'s `control::cast::origin::permit`).
//!
//! No compiled card can lead there, and over every card of the pinned release this fails for the first
//! that can. It must be built first, or that card refused by name.
//!
//! Two builders make a permission of their own (the exile-and-play line and airbend). Neither exiles the
//! spell, and their cards lie in exile, where an exiling permission would already fail beside those read here.
//!
//! It reads each body as its `Debug` text. A permission whose cards it can't place meets every other
//! one, so what it doesn't know fails. Without the release it skips.

gx_alloc::install!();
use gx_front::{lower, ogram};

/// Where the cards of a permission lie as it is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// In a graveyard.
    Yard,
    /// In exile, whatever put them there.
    Exile,
    /// In exile, put there by the source itself: a permission of another card for them has to come
    /// later, and name cards in exile.
    Own,
    /// As [`Place::Own`], out of a graveyard: another card's permission for what came from a library is not
    /// for them, a card that moves being a new object (CR 400.7).
    OwnYard,
    /// In exile, put there from a library by any source: the cards of the event that the permission's
    /// trigger answers.
    Library,
    /// In exile with a counter of this kind, which only the source's own replacement gives ([`marked`]).
    Marked(u8),
    /// Not known.
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Permission {
    place: Place,
    /// `Own`, `Free` or another.
    price: String,
    /// The spell is exiled afterwards.
    exiles: bool,
    /// All its cards are instant or sorcery cards, which nobody casts face down, as an Adventure or as
    /// an Omen.
    spells_only: bool,
}

/// The text of the bracket that opens at `text[at]`, without the brackets.
fn inside(text: &str, at: usize) -> &str {
    let mut depth = 0usize;
    for (i, c) in text[at..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return &text[at + 1..at + i];
        }
    }
    panic!("an open bracket in {text}");
}

/// Where each `mark`, which ends with an opening bracket, opens.
fn opens(text: &str, mark: &str) -> Vec<usize> {
    let ends = text.match_indices(mark);
    ends.map(|(i, m)| i + m.len() - 1).collect()
}

/// The number that `text` begins with.
fn number(text: &str) -> &str {
    let end = text.find(|c: char| !c.is_ascii_digit());
    &text[..end.unwrap_or(text.len())]
}

/// A zone of cards, by the text that describes them.
fn zone_of(text: &str) -> Place {
    match (text.contains("Graveyard"), text.contains("Exile")) {
        (true, false) => Place::Yard,
        (false, true) if text.contains("ExiledWith") => Place::Own,
        (false, true) => Place::Exile,
        _ => Place::Any,
    }
}

/// Where the cards `set` of a permission lie, and the text that says which cards they are. `body` is the
/// body around it and `before` the part of it that comes first.
fn cards<'a>(set: &'a str, body: &'a str, before: &'a str) -> (Place, &'a str) {
    if let Some(at) = set.strip_prefix("One(Target(") {
        let list = opens(body, "targets: [")
            .first()
            .copied()
            .map(|i| inside(body, i));
        let list = list.unwrap_or("");
        let target = opens(list, "Target {")
            .into_iter()
            .nth(number(at).parse().unwrap_or(usize::MAX));
        let target = target.map_or("", |i| inside(list, i));
        return (zone_of(target), target);
    }
    if set.starts_with("One(SourceBecame)") {
        return (Place::Own, "");
    }
    if set.starts_with("One(Source)") {
        return (Place::Yard, "");
    }
    // The cards exiled with the source, also those exiled after the permission began (CR 607.2a, 611.2c).
    if set.starts_with("Zone {") {
        let zone = inside(set, "Zone ".len());
        return (zone_of(zone), zone);
    }
    let Some(at) = ["MovedWhere(", "Moved("]
        .iter()
        .find_map(|m| set.strip_prefix(m))
    else {
        return (Place::Any, "");
    };
    let k = number(at);
    // A pick keeps the cards it was made from where they lie.
    let kept = format!("keep: {k},");
    let mut pick = opens(before, "Pick(Pick {")
        .into_iter()
        .rev()
        .map(|i| inside(before, i));
    if let Some(pick) = pick.find(|p| p.contains(&kept)) {
        let from = pick.split("also: ").next().unwrap_or(pick);
        let place = if from.contains("from: Zone {") {
            zone_of(from)
        } else {
            Place::Own
        };
        return (place, from);
    }
    let moved = [format!("found: Some({k})"), format!("Kept({k}, Move(")];
    if set.contains("Zone(Exile)") || before.contains(&moved[0]) {
        return (Place::Own, "");
    }
    // Cards an instruction milled are named without a zone: they lie where it put them (CR 701.17a).
    if set.starts_with("Moved(") && before.contains("Mill(") && !before.contains("Exile") {
        return (Place::Yard, "");
    }
    // A step that exiles from the top of a library keeps the cards in exile.
    if before.contains(&format!("Kept({k}, Library(ExileTop {{")) {
        return (Place::Own, "");
    }
    if let Some(i) = before.rfind(&moved[1])
        && inside(before, i + "Kept".len()).ends_with("Exile)")
    {
        return (Place::Own, "");
    }
    (Place::Any, "")
}

/// The kind of counter that the exiled cards `which` have, if the source `card` puts it on a card as that card goes
/// to exile in place of a graveyard. A card has it from that move alone: the next one makes it a new object without
/// it (CR 122.2, 400.7), and a permission of another card for what it exiled itself began at another move. That holds
/// while no other card names the kind ([`shared`]).
fn marked(card: &str, which: &str) -> Option<u8> {
    let filter = opens(which, "Counters {").into_iter().next()?;
    let filter = inside(which, filter);
    let id = plain(filter.trim_start().strip_prefix("kind: ")?, "Plain(", ")");
    let id = *id.first()?;
    let some = filter.contains("cmp: Gt, value: Fixed(0)");
    let sure = !which.contains("AnyOf(") && !which.contains("Not(");
    (some && sure && puts(card).contains(&id)).then_some(id)
}

/// The kinds without a meaning of their own that the replacements of `card` put on what they move.
fn puts(card: &str) -> Vec<u8> {
    let steps = opens(card, "MovedThen {").into_iter();
    steps
        .flat_map(|i| plain(inside(card, i), "act: Put(Plain(", "), Affected)"))
        .collect()
}

/// The kinds that `text` names between `before` and `after`.
fn plain(text: &str, before: &str, after: &str) -> Vec<u8> {
    let found = text.match_indices(before).filter_map(|(i, m)| {
        let rest = &text[i + m.len()..];
        let n = number(rest);
        rest[n.len()..].starts_with(after).then(|| n.parse().ok())?
    });
    found.filter_map(gx_ir::effect::plain_counter_id).collect()
}

/// The kinds `card` names other than for itself on the battlefield: those it enters with there and the number of
/// its own are on no card in exile.
fn elsewhere(card: &str) -> Vec<u8> {
    let own = card
        .replace("tapped_if: None, counters: [(Plain(", "")
        .replace("CountersOn(Some(Plain(", "CountersOn(Some(Own Plain(");
    let read: Vec<&str> = own.split("Own Plain(").collect();
    let mut left = String::new();
    for (i, part) in read.iter().enumerate() {
        let n = number(part).len();
        if i > 0 && !part[n..].starts_with(")), Source)") {
            left += "Plain(";
        }
        left += part;
    }
    plain(&left, "Plain(", ")")
}

/// Reads each [`Place::Marked`] of a kind that `named`, the kinds each card names, has for another card too as any
/// place in exile.
fn shared(all: &mut [(&str, Permission)], named: &[(&str, Vec<u8>)]) {
    for (id, p) in all {
        if let Place::Marked(k) = p.place
            && named
                .iter()
                .any(|(other, ks)| other != id && ks.contains(&k))
        {
            p.place = Place::Exile;
        }
    }
}

/// The permissions that `card`, the `Debug` text of its abilities, gives for cards it names.
fn permissions(card: &str) -> Vec<Permission> {
    opens(card, "PlayGrant(PlayGrant {")
        .into_iter()
        .map(|at| {
            let terms = inside(card, at);
            let around = opens(card, "Body {")
                .into_iter()
                .rev()
                .map(|i| (i, inside(card, i)));
            let mut around = around.filter(|(i, b)| *i < at && at < i + b.len());
            let (start, body) = around.next().unwrap_or((0, card));
            let set = terms.trim_start().strip_prefix("cards: ").unwrap_or("");
            let (place, which) = cards(set, body, &card[start..at]);
            let mark = marked(card, which).filter(|_| place == Place::Exile);
            let place = mark.map_or(place, Place::Marked);
            let place = match place {
                Place::Own if from_yard(&card[start..at]) => Place::OwnYard,
                Place::Any if set.starts_with("EventGroup,") && of_library(&card[..start]) => {
                    Place::Library
                }
                Place::Any if set.starts_with("One(Paid(") && exiled_to_pay(&card[..start]) => {
                    Place::Own
                }
                place => place,
            };
            let after = |mark: &str| terms.split(mark).nth(1).unwrap_or("");
            let spells = [
                "AnyOf([Type(Instant), Type(Sorcery)])",
                "Type(Instant)",
                "Type(Sorcery)",
            ];
            // Beside another choice of types ("or") the pair is no bound, nor under a "not".
            let bound = !which.contains("Not(")
                && spells.iter().any(|s| which.contains(s))
                && !which.replace(spells[0], "").contains("AnyOf(");
            Permission {
                place,
                price: after("price: ").split(',').next().unwrap_or("").into(),
                exiles: after("into_exile: ").starts_with("true"),
                spells_only: bound,
            }
        })
        .collect()
}

/// Whether the part `before` of a body that comes before a permission names cards of a graveyard and of no
/// other zone, so that what it exiled came from there.
fn from_yard(before: &str) -> bool {
    let others = ["Library", "Hand", "Battlefield", "Stack"];
    before.contains("Graveyard") && !others.iter().any(|z| before.contains(z))
}

/// Whether the cost of the activated ability whose body follows `text` exiles something: the card paid is then
/// in exile, put there by the source's own ability (CR 400.7j).
fn exiled_to_pay(text: &str) -> bool {
    let ability = text.rsplit("Activated {").next().unwrap_or("");
    let cost = ability.split("limits: ").next().unwrap_or("");
    let moves = opens(cost, "Move {");
    moves.into_iter().any(|i| inside(cost, i).contains("to: Exile"))
}

/// Whether the event of the trigger whose body follows `text` is cards going from a library to exile.
fn of_library(text: &str) -> bool {
    let event = text.rsplit("event: ").next().unwrap_or("");
    event.starts_with("Batch(ZoneChange { from: Some(Library), to: Exile,")
}

/// Whether both permissions can be for one card at one time.
fn meet(a: Place, b: Place) -> bool {
    use Place::{Any, Exile, Library, Marked, Own, OwnYard, Yard};
    match (a, b) {
        (Any, _) | (_, Any) | (Yard, Yard) => true,
        (Yard, _) | (_, Yard) | (Own | OwnYard, Own | OwnYard) => false,
        (Marked(_), Own | OwnYard) | (Own | OwnYard, Marked(_)) => false,
        (Library, OwnYard) | (OwnYard, Library) => false,
        (Exile | Own | OwnYard | Library | Marked(_), Exile | Own | OwnYard | Library | Marked(_)) => {
            true
        }
    }
}

/// Whether the engine would use the exiling permission `e` unasked where the player also has `other`.
fn unasked(e: &Permission, other: &Permission) -> bool {
    let price = match (e.price.as_str(), other.price.as_str()) {
        ("Own", "Own") => false,
        (a, b) => (a == "Free") == (b == "Free"),
    };
    e.exiles && !other.exiles && meet(e.place, other.place) && (price || !e.spells_only)
}

/// The pairs of cards that lead there: the exiling one and the first other.
fn pairs<'a>(all: &'a [(&'a str, Permission)]) -> Vec<(&'a str, &'a str)> {
    all.iter()
        .filter_map(|(id, e)| {
            let other = all.iter().find(|(_, other)| unasked(e, other))?;
            Some((*id, other.0))
        })
        .collect()
}

#[test]
fn no_compiled_card_is_cast_by_the_exiling_permission_unasked() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = gx_compile::filter::Subtypes::default();
    st.set_card_names(
        cards
            .iter()
            .enumerate()
            .map(|(i, l)| (l.name.as_str(), i as u16 + 1)),
    );
    // "You may cast spells from your graveyard this turn", and "you may play that card" after a mill,
    // are permissions of their own form, at the card's own cost.
    let rule = Permission {
        place: Place::Yard,
        price: "Own".into(),
        exiles: false,
        spells_only: false,
    };
    let mut all = vec![("a rule of the turn", rule)];
    let mut named = Vec::new();
    for l in cards.iter() {
        st.next_judged();
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let text = format!(
            "{:?}",
            faces.iter().map(|f| &f.abilities).collect::<Vec<_>>()
        );
        let kinds = elsewhere(&text);
        if !kinds.is_empty() {
            named.push((l.oracle_id.as_str(), kinds));
        }
        let mut here = permissions(&text);
        if here.is_empty()
            || gx_compile::layout::compile_lowered(&faces, l.layout, &[], None, &st).is_err()
        {
            continue;
        }
        all.extend(here.drain(..).map(|p| (l.oracle_id.as_str(), p)));
    }
    shared(&mut all, &named);
    let exiling = all.iter().filter(|(_, p)| p.exiles).count();
    let unknown: Vec<_> = (all.iter().filter(|(_, p)| p.place == Place::Any)).collect();
    println!(
        "census: permissions {}, exiling {exiling}, not placed {unknown:?}",
        all.len()
    );
    assert!(
        all.len() > 70 && exiling >= 7,
        "the texts are read: {}, {exiling}",
        all.len()
    );
    let found = pairs(&all);
    assert!(
        found.is_empty(),
        "{found:?}: the first exiles the spell, and the engine would use it unasked where the player also has \
         the permission of the second: build #7831 first, or refuse the card by name"
    );
}

/// The check sees each corner, and passes what the engine asks about.
#[test]
fn a_permission_that_would_be_used_unasked_is_seen() {
    let grant = |cards: &str, price: &str, exiles: bool| {
        format!(
            "PlayGrant(PlayGrant {{ cards: {cards}, player: You, until: EndOfTurn, cast_only: true, price: {price}, \
             spells: Any, cond: None, into_exile: {exiles} }})"
        )
    };
    let target = |zone: &str, filter: &str, price: &str, exiles: bool| {
        let to = format!("Target {{ kind: Object({zone}), filter: {filter}, players: All }}");
        let text = grant("One(Target(0))", price, exiles);
        format!("Spell(Body {{ targets: [{to}], effects: [{text}], read: None }})")
    };
    let spell = "AnyOf([Type(Instant), Type(Sorcery)])";
    let one = |text: String| permissions(&text).remove(0);
    let plain = one(target("Graveyard", "Type(Artifact)", "Own", false));
    let e = |filter: &str, price: &str| one(target("Graveyard", filter, price, true));
    assert!(!unasked(&e(spell, "Own"), &plain) && !unasked(&e(spell, "Free"), &plain));
    // The price: of the exiling one, of the other, free on both sides.
    assert!(unasked(&e(spell, "AnyType"), &plain));
    let other = one(target("Graveyard", "Any", "AnyColour", false));
    assert!(unasked(&e(spell, "Own"), &other) && !unasked(&e(spell, "Free"), &other));
    let free = one(target("Graveyard", "Any", "Free", false));
    assert!(unasked(&e(spell, "Free"), &free));
    // A card that may be cast face down, as an Adventure or as an Omen.
    assert!(unasked(&e("Type(Creature)", "Own"), &plain) && unasked(&e("Any", "Free"), &plain));
    let mixed = "AnyOf([Type(Artifact), AnyOf([Type(Instant), Type(Sorcery)])])";
    assert!(unasked(&e(mixed, "Own"), &plain));
    for none in [
        "Not(AnyOf([Type(Instant), Type(Sorcery)]))",
        "AllOf([Type(Creature), Not(Type(Instant))])",
    ] {
        assert!(unasked(&e(none, "Own"), &plain), "{none}");
    }
    // In exile: cards the source exiled itself, and any card there.
    let own = |price: &str, exiles: bool| {
        let text = grant("MovedWhere(0, Zone(Exile))", price, exiles);
        one(format!(
            "Spell(Body {{ targets: [], effects: [Exile, {text}], read: None }})"
        ))
    };
    assert!(!unasked(&own("AnyType", true), &own("AnyType", false)));
    assert!(!unasked(&own("AnyType", true), &plain));
    let there = one(target("Exile", "Any", "Own", false));
    assert_eq!(there.place, Place::Exile);
    assert!(unasked(&own("AnyType", true), &there));
    // What any source exiles from a library is not what a card exiled from a graveyard, and may be what it
    // exiled from elsewhere; cards of another event are not placed.
    let group = |from: &str| {
        let text = grant("EventGroup", "AnyType", false);
        one(format!(
            "Triggered {{ event: Batch(ZoneChange {{ from: Some({from}), to: Exile, objects: Card }}), \
             body: Body {{ targets: [], effects: [{text}], read: None }} }}"
        ))
    };
    let from_yard = {
        let text = grant("MovedWhere(0, Zone(Exile))", "Own", true);
        let to = "Target { kind: Object(Graveyard), filter: Card, players: All }";
        one(format!(
            "Spell(Body {{ targets: [{to}], effects: [Move(One(Target(0)), Exile), {text}], read: None }})"
        ))
    };
    assert_eq!((from_yard.place, group("Library").place), (Place::OwnYard, Place::Library));
    assert!(!unasked(&from_yard, &group("Library")) && unasked(&from_yard, &there));
    assert!(unasked(&own("Own", true), &group("Library")));
    assert!(unasked(&from_yard, &group("Hand")));
    // A pick from a graveyard leaves the card there; one it can't place meets all.
    let pick = format!(
        "Triggered {{ body: Body {{ targets: [], effects: [Pick(Pick {{ by: You, from: Zone {{ zone: Graveyard, players: \
         Some(One(You)), filter: {spell} }}, also: [], keep: 128, rest: None }}), {}] }} }}",
        grant("Moved(128)", "AnyType", true)
    );
    let pick = one(pick);
    assert!(pick.place == Place::Yard && pick.spells_only && unasked(&pick, &plain));
    assert_eq!(one(grant("Moved(7)", "Own", false)).place, Place::Any);
}

/// Cards in exile with a counter that the source's own replacement gave them are none that another source exiled
/// itself, and any other cards in exile are still seen.
#[test]
fn a_permission_for_its_own_marked_cards_meets_no_other_sources_cards() {
    let (kind, other) = (
        gx_ir::effect::plain_counter_id(3).expect("a kind"),
        gx_ir::effect::plain_counter_id(4).expect("a kind"),
    );
    let grant = |cards: &str, exiles: bool| {
        format!(
            "PlayGrant(PlayGrant {{ cards: {cards}, player: You, until: EndOfTurn, cast_only: true, price: Free, \
             spells: Any, cond: None, into_exile: {exiles} }})"
        )
    };
    let has = |k: u8| format!("Counters {{ kind: Plain({k}), cmp: Gt, value: Fixed(0) }}");
    let source = |put: &str, filter: &str| {
        let text = format!(
            "MovedThen {{ moved: X, then: [BodyStep {{ {put} }}] }}, Body {{ targets: [], effects: [Pick(Pick {{ by: You, \
             from: Zone {{ zone: Exile, players: None, filter: {filter} }}, also: [], keep: 128, rest: None }}), {}] }}",
            grant("Moved(128)", false)
        );
        permissions(&text).remove(0)
    };
    let put = "act: Put(Plain(3), Affected), times: 0";
    let marked = source(put, &has(3));
    assert_eq!(marked.place, Place::Marked(kind));
    let exiling = permissions(&format!(
        "Body {{ targets: [], effects: [Exile, {}] }}",
        grant("MovedWhere(0, Zone(Exile))", true)
    ))
    .remove(0);
    assert!(exiling.place == Place::Own && !unasked(&exiling, &marked));
    // Another kind, one put on the source, "or" and "not" beside it, no such line at all, no counter asked.
    let seen = [
        source(put, &has(4)),
        source("act: Put(Plain(3), Source), times: 0", &has(3)),
        source(put, &format!("AnyOf([{}, Any])", has(3))),
        source(put, &format!("Not({})", has(3))),
        source("", &has(3)),
        source(put, "Any"),
    ];
    for p in seen {
        assert!(p.place == Place::Exile && unasked(&exiling, &p), "{p:?}");
    }
    // Another card that names the kind may put it on a card in exile, unless it means itself.
    let own = "tapped_if: None, counters: [(Plain(3), X)], CountersOn(Some(Plain(3)), Source)";
    assert_eq!(elsewhere(own), []);
    let moved =
        "AddCounters { on: Moved(0), counter: Plain(3) }, CountersOn(Some(Plain(4)), Target(0))";
    assert_eq!(elsewhere(moved), [kind, other]);
    let mut all = [("a", marked)];
    shared(&mut all, &[("a", vec![kind]), ("b", vec![other])]);
    assert_eq!(all[0].1.place, Place::Marked(kind));
    shared(&mut all, &[("b", vec![kind])]);
    assert_eq!(all[0].1.place, Place::Exile);
}
