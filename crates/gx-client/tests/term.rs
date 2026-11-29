//! The terminal client over a real session (17): every board and option
//! line of a whole game fits 100 columns, a typed number becomes the listed
//! option's id, and a number not listed is refused before anything is
//! sent. Skips, saying so, when the card release is absent.

gx_alloc::install!();

use gx_client::term::{COLUMNS, Client};
use gx_server::bot::Policy;
use gx_server::session::{N, Session};
use gx_server::wire;

#[test]
fn a_whole_game_renders_in_100_columns() {
    let Some((book, names, setup)) =
        gx_server::real::bench_game(gx_server::real::SEED, false).unwrap_or_else(|e| panic!("{e}"))
    else {
        println!("term: SKIP: the card release is absent");
        return;
    };
    let mut s = Session::new(book, names, setup).unwrap_or_else(|e| panic!("{e}"));
    let mut clients: Vec<Client> = (0..N as u8).map(Client::new).collect();
    let mut bots: Vec<Policy> = (0..N).map(|_| Policy::fixed()).collect();
    let mut rendered = 0;
    let mut answered = false;
    while s.posed().is_some() {
        for seat in 0..N as u8 {
            let c = &mut clients[usize::from(seat)];
            for line in s.take_out(seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                match wire::kind(&v) {
                    "update" => c.take_update(&v),
                    "decision" => {
                        c.learn(&v);
                        let view = v
                            .get("view")
                            .unwrap_or_else(|| panic!("a decision has a view"));
                        let lines: Vec<String> =
                            c.board(view).into_iter().chain(c.options(&v)).collect();
                        assert!(
                            lines.iter().all(|l| l.chars().count() <= COLUMNS),
                            "a line is over {COLUMNS} columns"
                        );
                        rendered += 1;
                        c.ask = Some(v);
                    }
                    _ => {}
                }
            }
        }
        let p = s.posed().cloned().unwrap_or_else(|| panic!("posed"));
        let seat = p.decision.answerer;
        let c = &clients[usize::from(seat)];
        let ask = wire::read_ask(c.ask.as_ref().unwrap_or_else(|| panic!("asked")))
            .unwrap_or_else(|e| panic!("{e}"));
        let want = bots[usize::from(seat)].choose(&ask);
        if !answered {
            // Typing the option's number gives the option's id.
            let k = ask
                .options
                .iter()
                .position(|o| o.id == want.ids[0])
                .unwrap_or(0);
            assert_eq!(c.read_answer(&(k + 1).to_string()), Ok(want.clone()));
            assert!(c.read_answer(&(ask.options.len() + 1).to_string()).is_err());
            assert!(c.read_answer("x").is_err());
            answered = true;
        }
        s.answer(seat, &want)
            .unwrap_or_else(|e| panic!("{}", e.reason()));
    }
    assert!(rendered > 1000);
}
