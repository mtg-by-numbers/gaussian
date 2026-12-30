//! `gx-compile::effects::of_set`: the keywords that one object has because others have them ("the
//! same is true for ...", CR 113.10, 613.1f), by the words of [`gx_prog::keyword_set`].
//!
//! A static's part names its set and its list, which each layer walk reads anew (CR 611.3a). An
//! effect finds them once: its lines fill a set register, `KEYWORDS_OF` reads what those objects
//! have, and one `ADD_EFFECT` makes one effect of all it can hold (CR 611.2c, 613.7b). A quality that
//! has no room beside another of its keyword follows in a loop, an effect for each.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("Keywords of a set").

use super::{
    Compiled, EffectPart, ObjRef, ObjSet, Op, Refusal, SET_SCOPE, SLOT, Subtypes, Text, X_REGS,
    emit_guards, emit_skips, eval_guards, filter_ref, patch_skips, set_filter_seats,
};
use crate::layout::{granted_bits, keyword_bit};
use gx_ir::change::{Change, KeywordsOf};
use gx_ir::continuous::Continuous;
use gx_ir::effect::Recipient;
use gx_ir::filter::{CardType, Filter, PlayerSet, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::value::{Cmp, Value};
use gx_prog::keyword_set::{
    BATTLEFIELD_OPP, COUNTER_SHIFT, EXCLUDE_OWN_NAME, EXILED, LINKED, MORE, PROT_COLOUR_ONLY,
    QUALITIES,
};
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

/// The bits that a quality's byte takes in what a record keeps.
const BYTE_BITS: u32 = 8;

/// The keyword bits of the list `ks`: a keyword with qualities has them all.
fn list(ks: &[Keyword]) -> Result<u64, Refusal> {
    ks.iter().try_fold(0, |m, k| {
        Ok(m | match k {
            Keyword::Landwalk(0) => kw::LANDWALK,
            Keyword::Protection(0 | 0x1F) => kw::PROTECTION,
            // CR 702.11e: every "hexproof from" is an ability of hexproof.
            Keyword::Hexproof => kw::HEXPROOF | kw::HEXPROOF_FROM,
            // Nothing but its bit says what a grant of it gives.
            k => match keyword_bit(k.clone()) {
                0 => return Err("engine:keyword of a set".to_owned()),
                bit if granted_bits(k.clone()) != bit => {
                    return Err("engine:keyword of a set".to_owned());
                }
                bit => bit,
            },
        })
    })
}

/// The word of a static that gives the keywords of `of` (`gx_view`'s `GrantKeywordsOf`): of creature
/// cards in every graveyard, or in exile, each with a counter of one kind or not; or of the cards exiled
/// with its source, whose link `routine::linked` maps to the ability's paragraph (CR 607.2a, 603.11).
pub(crate) fn static_word(of: &KeywordsOf, st: &Subtypes) -> Result<u64, Refusal> {
    let no = || Refusal::from("engine:keywords of this set");
    let prot_col = if of.keywords.contains(&Keyword::Protection(0x1F)) {
        PROT_COLOUR_ONLY
    } else {
        0
    };
    if let Some((link, Filter::Any)) = crate::routine::linked::picked(&of.set) {
        note(of, st);
        return Ok(list(&of.keywords)? | LINKED | prot_col | u64::from(link) << COUNTER_SHIFT);
    }
    let ObjSet::Zone {
        zone,
        players: None | Some(PlayerSet::All),
        filter,
    } = &of.set
    else {
        return Err(no());
    };
    let mut asks = Vec::new();
    super::play::conjuncts(filter, &mut asks);
    if *zone == Zone::Battlefield {
        return battlefield_word(of, &asks, prot_col, st);
    }
    // CR 108.2b: what is in either zone is a card.
    asks.retain(|f| !matches!(f, Filter::Card));
    let counter = match asks.as_slice() {
        [Filter::Type(CardType::Creature)] => 0,
        [
            Filter::Type(CardType::Creature),
            Filter::Counters {
                kind,
                cmp: Cmp::Gt,
                value: Value::Fixed(0),
            },
        ] if *kind != gx_ir::effect::Counter::EachKind => crate::routine::counter::of(*kind, st)?,
        _ => return Err(no()),
    };
    let place = match zone {
        Zone::Graveyard => 0,
        Zone::Exile => EXILED,
        _ => return Err(no()),
    };
    note(of, st);
    Ok(list(&of.keywords)? | u64::from(counter) << COUNTER_SHIFT | place | prot_col)
}

/// Static `GrantKeywordsOf` over creatures controlled by opponents on the battlefield (CR 613.1f).
fn battlefield_word(
    of: &KeywordsOf,
    asks: &[&Filter],
    prot_col: u64,
    st: &Subtypes,
) -> Result<u64, Refusal> {
    let (mut creature, mut opp, mut excl_own) = (false, false, false);
    for f in asks {
        match f {
            Filter::Permanent => {}
            Filter::Type(CardType::Creature) => creature = true,
            Filter::Controller(gx_ir::filter::Relation::Opponent) => opp = true,
            Filter::Not(inner)
                if matches!(
                    &**inner,
                    Filter::SharesNameWith(gx_ir::filter::ObjRef::Source)
                ) =>
            {
                excl_own = true;
            }
            _ => return Err("engine:keywords of this set".to_owned()),
        }
    }
    if !(creature && opp) {
        return Err("engine:keywords of this set".to_owned());
    }
    note(of, st);
    let excl = if excl_own { EXCLUDE_OWN_NAME } else { 0 };
    Ok(list(&of.keywords)? | BATTLEFIELD_OPP | excl | prot_col)
}

/// The program gives an id to each protection that a card prints when some object can have it from others.
pub(super) fn note(of: &KeywordsOf, st: &Subtypes) {
    if of.keywords.contains(&Keyword::Protection(0)) {
        st.gives_protection();
    }
}

/// The keywords that the effect `x` finds, when it is one.
pub(super) fn of(x: &Continuous) -> Option<&KeywordsOf> {
    x.changes.iter().find_map(|c| match c {
        Change::GainKeywordsOf(of) => Some(&**of),
        _ => None,
    })
}

/// The parts of the effects that `x` makes: the one of all that fits in a record, and the one of a
/// quality alone where the list has a keyword that can need it.
pub(super) fn tables(x: &Continuous, of: &KeywordsOf) -> Result<Vec<Vec<EffectPart>>, Refusal> {
    let list = list(&of.keywords)?;
    if x.changes.len() != 1 {
        return Err("engine:keywords of a set beside another change".to_owned());
    }
    // CR 702.16n: what others gain would keep the Auras that the one it is taken from keeps; and nothing
    // gives a protection whose quality a permanent's own choice names (CR 607.2d).
    if list & kw::PROTECTION != 0 {
        return Err("engine:protection of the permanents of a set".to_owned());
    }
    let part = |list, at| EffectPart::new(Op::KeywordsFound { list, at }, true);
    let plain = list & !QUALITIES;
    let (mut first, mut at) = (Vec::new(), plain.count_ones());
    if plain != 0 {
        first.push(part(plain, 0));
    }
    for quality in [kw::LANDWALK, kw::HEXPROOF_FROM, kw::PROTECTION] {
        if list & quality != 0 {
            first.push(part(quality, at as u16));
            at += BYTE_BITS;
        }
    }
    if at > u32::BITS {
        return Err("engine:keywords of a set past a record".to_owned());
    }
    let mut out = vec![first];
    let more = list & QUALITIES;
    if more != 0 {
        out.push(vec![part(more, MORE)]);
    }
    Ok(out)
}

/// The lines of `x`, whose first table entry starts at `part`.
pub(super) fn line(
    x: &Continuous,
    of: &KeywordsOf,
    (part, dur): (usize, u16),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // The set that is asked, and before it the one that is given what it has where that is another.
    let (whole, asked) = match &x.on {
        Recipient::Objects(ObjSet::One(ObjRef::Source)) => (0, 0),
        Recipient::Objects(s) if *s == of.set => (SET_SCOPE, 0),
        Recipient::Objects(
            s @ ObjSet::Zone {
                zone: Zone::Battlefield,
                ..
            },
        ) => {
            fill(s, 0, c, t)?;
            (SET_SCOPE, 1)
        }
        _ => return Err("engine:keywords of a set for another".to_owned()),
    };
    fill(&of.set, asked, c, t)?;
    let (r, last) = X_REGS;
    if t.next > r {
        return Err("engine:effect X registers".into());
    }
    c.regs = c.regs.max(last + 1);
    let add = |t: &mut Text<'_>, part: usize| {
        let a = part as u16 | whole;
        t.lines.push(format!("KEYWORDS_OF r{r}, s{asked}, #{a}"));
        t.lines.push(format!("ADD_EFFECT #{a}, ctx.self, #{dur}"));
    };
    add(t, part);
    if tables(x, of)?.len() == 1 {
        return Ok(());
    }
    let mark = t.next;
    let n = t.reg()?;
    if t.next > r {
        return Err("engine:effect X registers".into());
    }
    // CR 613.7b: these have the next timestamps. Nothing is made between them, they end together and each
    // only adds, so no other effect can tell those numbers from one.
    t.lines.push(format!("LOAD r{n}, #0"));
    let head = t.lines.len();
    t.lines.push(format!("LOAD r{r}, r{n}"));
    add(t, part + SLOT);
    let after = t.lines.len() + 2;
    let made = t.lines.pop().unwrap_or_default();
    t.lines.push(format!("JUMP_IF_NOT r{r}, #{}", after + 1));
    t.lines.push(made);
    t.lines.push(format!("ADD r{n}, r{n}, #1"));
    t.lines.push(format!("JUMP #{head}"));
    debug_assert_eq!(t.lines.len(), after + 1);
    t.release(mark, c);
    Ok(())
}

/// Fills set register `to` with the permanents, or the cards in graveyards, of `s` as they are now.
fn fill(s: &ObjSet, to: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let ObjSet::Zone {
        zone: Zone::Battlefield | Zone::Graveyard,
        ..
    } = s
    else {
        return Err("engine:keywords of this set".to_owned());
    };
    let mark = t.next;
    let (f, excluded, seats) = set_filter_seats(s)?;
    let f = filter_ref(c, &f, t)?;
    let seats = eval_guards(&seats, c, t)?;
    let r = t.reg()?;
    t.lines.push(format!("SET_OP s{to}, s{to}, #0"));
    let head = t.lines.len();
    t.lines.push(String::new());
    let mut skips = emit_skips(t, r, &excluded)?;
    skips.extend(emit_guards(r, &[], None, &seats, t)?);
    t.lines.push(format!("SET_ADD s{to}, r{r}, #0"));
    let next = t.lines.len();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    patch_skips(&mut t.lines, &skips, next);
    t.release(mark, c);
    Ok(())
}
