//! Release guard for the card-name universe (CR 201.4): a `NAME` choice lists
//! `S + U` entries, `S` the shortlist (the names of the cards' other faces) and
//! `U` the release's card count (`Program::name_count`). The list must fit
//! `gx_core::control::choose::name::NAME_MAX`, since `Decision.count` is a
//! u16. Past it the pose is a counted capacity stall and a game would stall on
//! a card-name choice, so table growth fails here, in CI, instead.
//! Design: `DESIGN-blocked-bugs-1204`, section "#1607". Prints counts only;
//! skips, saying so, when the release is absent (it fails under
//! `GX_ORACLE_REQUIRE=1`).
gx_alloc::install!();

use gx_bench::real::{self, Missing};
use gx_compile::filter::{EXTRA_NAME_BASE, EXTRA_NAME_CAP, Subtypes};
use gx_core::control::choose::name::NAME_MAX;
use gx_front::{lower, ogram};
use gx_view::ce::part::Program;

#[test]
fn release_name_universe_fits_the_declared_limit() {
    let real = match real::load() {
        Ok(r) => r,
        Err(Missing::Absent) => {
            println!("name_universe: SKIP: {}", gx_front::ogram::ABSENT);
            return;
        }
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    let u = real.book.name_count();
    let s = real.book.choosable_names().len() as u32;
    println!("name_universe: name_count={u} shortlist={s} limit={NAME_MAX}");
    assert!(
        u + s <= NAME_MAX,
        "the card table ({u} names) plus the shortlist ({s}) exceeds NAME_MAX ({NAME_MAX}): \
         Decision.count is a u16 and u16::MAX means no list, so a card-name choice would stall. \
         See DESIGN-blocked-bugs-1204, section #1607: the universe is never cut (CR 201.4); \
         raise the limit by widening Decision.count"
    );
}

/// Every name of the release has an id of 16 bits of its own: the table of the whole release, the
/// fullest there is, gives no id to two names. Prints how far it is from its two limits.
#[test]
fn the_names_of_the_whole_release_fit_sixteen_bits() {
    let Some(dir) = ogram::default_dir() else {
        println!("name_universe: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let st = Subtypes::default();
    real::faces::name_cards(&all, &st);
    let names = st.card_names();
    let mut ids: Vec<u16> = names.iter().map(|(_, id)| *id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), names.len(), "one id for two names");
    let other = ids.iter().filter(|&&id| id >= EXTRA_NAME_BASE).count();
    println!(
        "name_universe: cards={} of {EXTRA_NAME_BASE}, names of other faces={other} of {EXTRA_NAME_CAP}",
        all.len()
    );
    assert!(all.len() < usize::from(EXTRA_NAME_BASE) && other < usize::from(EXTRA_NAME_CAP));
}

#[test]
#[should_panic(expected = "reach the ids of other names")]
fn more_cards_than_card_name_ids_are_refused() {
    let card = lower::Lowered::default();
    let cards = core::iter::repeat_n(&card, usize::from(EXTRA_NAME_BASE));
    real::faces::name_cards(cards, &Subtypes::default());
}

#[test]
#[should_panic(expected = "names of other faces")]
fn more_other_names_than_ids_are_refused() {
    let names = 0..=usize::from(EXTRA_NAME_CAP);
    let card = lower::Lowered {
        face_names: names.map(|k| format!("Name {k}")).collect(),
        ..Default::default()
    };
    real::faces::name_cards([&card], &Subtypes::default());
}

/// CR 201.2a, 201.4: every number a card-name choice offers stands for a name that a card of the program
/// has. In the release that is so for cards that share their name with an earlier one as well.
#[test]
fn every_number_of_the_name_table_is_the_name_of_a_card() {
    let real = match real::load() {
        Ok(r) => r,
        Err(Missing::Absent) => {
            println!("name_universe: SKIP: {}", gx_front::ogram::ABSENT);
            return;
        }
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    assert_numbers_are_names(&real.book);
}

/// The same with one card twice in the program: both numbers are the name of the first.
#[test]
fn a_card_twice_in_the_program_has_one_name() {
    let Some(dir) = ogram::default_dir() else {
        println!("name_universe: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let plain = |l: &&lower::Lowered| l.face_names.is_empty() && l.card.abilities.is_empty();
    let mut two = all.iter().filter(plain);
    let (a, b) = (two.next().expect("a card"), two.next().expect("another"));
    let book = real::RealBook::of(&[a, b, a]).expect("the cards compile");
    let names: Vec<u32> = (1..=3).map(|n| book.numbered_name(n)).collect();
    assert_eq!(names, [1, 2, 1]);
    assert_numbers_are_names(&book);
}

fn assert_numbers_are_names(book: &real::RealBook) {
    use gx_prog::table::name::shares;
    let mut twins = 0;
    for n in 1..=book.name_count() {
        let name = book.numbered_name(n);
        assert!(
            shares(book.face(n as u16, 0).name, name),
            "card {n} does not have the name {name} its number stands for"
        );
        twins += u32::from(name != n);
    }
    println!("name_universe: {twins} numbers stand for an earlier card's name");
}

/// CR 123.6b, 201.2a: every name of the release with the word of one name sticker of its sheets at every place is a
/// made name of its own: no two different ones have the same bits ([`gx_prog::sticker::joined`]), and none is the
/// number of a real name, which stays below the made ones. Prints how many share the 28 bits a filter reads, which
/// a walk that meets both tells apart by the 32 bits beside them.
#[test]
fn no_name_with_a_sticker_word_is_taken_for_another() {
    use gx_prog::table::name::{MADE, both, is_made};
    let Some(dir) = ogram::default_dir() else {
        println!("name_universe: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let st = Subtypes::default();
    real::faces::name_cards(&all, &st);
    let names = st.card_names();
    let top = names.iter().map(|(_, id)| *id).max().expect("a name");
    assert!(!is_made(both(top, top)), "a real name reaches {MADE:#x}");

    let mut number = std::collections::BTreeMap::new();
    let mut id = |w: &str| {
        let next = number.len() as u16 + 1;
        *number.entry(w.to_owned()).or_insert(next)
    };
    let split = |n: &str, id: &mut dyn FnMut(&str) -> u16| -> Vec<u16> {
        gx_prog::sticker::split(n).map(id).collect()
    };
    let mut real: Vec<Vec<u16>> = names.iter().map(|(n, _)| split(n, &mut id)).collect();
    real.sort_unstable();
    real.dedup();
    let sheets = all.iter().filter_map(|l| l.card.stickers.as_ref());
    let mut words: Vec<Vec<u16>> = sheets
        .flat_map(|s| s.names.iter().map(|n| split(n, &mut id)).collect::<Vec<_>>())
        .collect();
    words.sort_unstable();
    words.dedup();
    assert!(words.len() >= 100, "{} words of stickers", words.len());

    let made = |k: usize, out: &mut Vec<u16>| {
        // Name, then place, then word: number `k` of them all.
        let (n, rest) = (k >> 16, k & 0xFFFF);
        let (place, word) = (rest / words.len(), &words[rest % words.len()]);
        out.clear();
        out.extend_from_slice(&real[n][..place]);
        out.extend_from_slice(word);
        out.extend_from_slice(&real[n][place..]);
    };
    let (mut keys, mut buf) = (Vec::new(), Vec::new());
    for (n, r) in real.iter().enumerate() {
        for rest in 0..(r.len() + 1) * words.len() {
            let k = n << 16 | rest;
            made(k, &mut buf);
            let (a, b) = gx_prog::sticker::joined(&buf);
            assert!(is_made(a));
            keys.push((u64::from(a) << 32 | u64::from(b), k as u32));
        }
    }
    assert!(real.len() < 1 << 16);
    keys.sort_unstable();
    let (mut whole, mut short, mut other) = (0, 0, Vec::new());
    for w in keys.windows(2) {
        let same = w[0].0 >> 32 == w[1].0 >> 32;
        if !same {
            continue;
        }
        made(w[0].1 as usize, &mut buf);
        made(w[1].1 as usize, &mut other);
        short += usize::from(buf != other);
        whole += usize::from(buf != other && w[0].0 == w[1].0);
    }
    println!(
        "name_universe: {} names, {} words of stickers, {} made names; {short} neighbours share 28 bits, {whole} share 60",
        real.len(),
        words.len(),
        keys.len()
    );
    assert_eq!(whole, 0, "two made names with the same bits");
}
