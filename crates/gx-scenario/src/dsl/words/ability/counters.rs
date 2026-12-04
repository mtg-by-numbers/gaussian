//! `gx-scenario::dsl::words::ability::counters`: the
//! `triggered-counters-put` word (CR 603.2, 603.2h, 122.1a).

use super::*;

/// `triggered-counters-put KIND [once-each-turn] [by you|opponent] "ASM"`: a
/// trigger on counters being put on the source (CR 603.2, 122.1a), with the
/// once-each-turn limit (CR 603.2h) and, with `by`, the player who must put
/// them (CR 122.6, 122.6a). The source is the subject (no `this` word).
pub(super) fn counters_put_trigger(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let counter = match c.word("plus-one or minus-one")? {
        "plus-one" | "+1/+1" => "plus-one",
        "minus-one" | "-1/-1" => "minus-one",
        w => {
            return err(
                line,
                format!("triggered-counters-put {w:?}: plus-one or minus-one"),
            );
        }
    };
    let once = c.peek_word() == Some("once-each-turn");
    c.i += usize::from(once);
    let by = if c.peek_word() == Some("by") {
        c.i += 1;
        let who = c.word("you or opponent")?;
        match who {
            "you" | "opponent" => {}
            w => {
                return err(
                    line,
                    format!("triggered-counters-put by {w:?}: you or opponent"),
                );
            }
        }
        Some(who.to_string())
    } else {
        None
    };
    let does = c.string("op assembly")?;
    d.triggered.push(Triggered {
        on: "counters-put".to_string(),
        counter: Some(counter.to_string()),
        once,
        by,
        this: gx_prog::spell::this::SOURCE,
        filter: None,
        does,
        ..Triggered::default()
    });
    d.last = Owner::Triggered(d.triggered.len() - 1);
    Ok(())
}
