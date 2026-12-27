//! "If you cast it" asks who cast the spell (CR 109.5, 603.4), and the engine keeps only that it was
//! cast and from where (#7769). The two say the same as long as no compiled card gives a player
//! control of a spell another player cast. Over every card of the pinned release this fails for the
//! first one that does: the condition has to ask for the caster before that card is on.
//!
//! It reads each body as its `Debug` text, so an instruction inside a mode, a branch or a later
//! ability is met too. Without the release it skips.

gx_alloc::install!();
use gx_front::{lower, ogram};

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

/// The texts behind each `mark`, which ends with an opening bracket.
fn each<'a>(text: &'a str, mark: &'a str) -> impl Iterator<Item = &'a str> {
    text.match_indices(mark)
        .map(move |(i, m)| inside(text, i + m.len() - 1))
}

/// The objects whose control the instructions of `body` give away (CR 613.1b).
fn given(body: &str) -> Vec<&str> {
    let lasting = each(body, "Continuous(Continuous {").filter_map(|c| {
        let changes = each(c, "changes: [").next()?;
        let control = changes.split(", ").any(|x| x == "Control");
        control.then(|| c.split("on: ").last().unwrap_or(c))
    });
    let at_once = ["GainControlThen(", "ExchangeControl(", "OwnersGainControl("];
    lasting
        .chain(at_once.into_iter().flat_map(|m| each(body, m)))
        .collect()
}

/// Whether a body of `card`, the `Debug` text of its abilities, gives control of a spell: one of its
/// targets on the stack, or the spell a cast trigger is about.
fn takes_a_spell(card: &str) -> bool {
    let of_targets = each(card, "Body {").any(|body| {
        let targets = each(body, "targets: [").next().unwrap_or("");
        let spells: Vec<String> = each(targets, "Target {")
            .enumerate()
            .filter(|(_, t)| t.contains("Stack"))
            .flat_map(|(i, _)| [format!("Target({i})"), format!("TargetBecame({i})")])
            .collect();
        given(body)
            .iter()
            .any(|g| g.contains("Stack") || spells.iter().any(|s| g.contains(s.as_str())))
    });
    let of_event = each(card, "Triggered {").any(|t| {
        let event = t.split("body: Body {").next().unwrap_or("");
        event.contains("Cast") && given(t).iter().any(|g| g.contains("EventSubject"))
    });
    of_targets || of_event
}

#[test]
fn no_compiled_card_takes_control_of_a_spell() {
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
    let (mut control, mut spells) = (0, Vec::new());
    for l in cards.iter() {
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let text = format!(
            "{:?}",
            faces.iter().map(|f| &f.abilities).collect::<Vec<_>>()
        );
        if given(&text).is_empty() {
            continue;
        }
        if gx_compile::layout::compile_lowered(&faces, l.layout, &[], None, &st).is_err() {
            continue;
        }
        control += 1;
        if takes_a_spell(&text) {
            spells.push(l.oracle_id.as_str());
        }
    }
    println!("census: cards that give control of an object {control}");
    assert!(control > 200, "the texts are read: {control}");
    assert!(
        spells.is_empty(),
        "{spells:?} give control of a spell: \"if you cast it\" must ask who cast it first (#7769)"
    );
}

/// The check sees the three ways a card can name a spell it takes.
#[test]
fn a_spell_that_is_taken_is_seen() {
    let body = |targets: &str, effects: &str| {
        format!("Spell(Body {{ targets: [{targets}], effects: [{effects}], read: None }})")
    };
    let spell = "Target { kind: Object(Stack), filter: Spell, players: All }";
    let land = "Target { kind: Object(Battlefield), filter: Type(Land), players: All }";
    let both = format!("{spell}, {land}");
    let lasting = |on: &str| {
        format!("Continuous(Continuous {{ duration: Indefinite, changes: [Control], on: {on} }})")
    };
    assert!(takes_a_spell(&body(&both, &lasting("Target(0)"))));
    assert!(!takes_a_spell(&body(&both, &lasting("Target(1)"))));
    assert!(takes_a_spell(&body(
        &both,
        "ExchangeControl(Target(1), Target(0))"
    )));
    let trigger = |on: &str| {
        let b = body("", &lasting(on)).replace("Spell(Body", "body: Body");
        format!(
            "Triggered {{ event: Cast {{ players: All }}, {} }}",
            &b[..b.len() - 1]
        )
    };
    assert!(takes_a_spell(&trigger("Objects(One(EventSubject))")));
    assert!(!takes_a_spell(&trigger("Objects(One(Source))")));
}
