//! Tests of `progress.rs`: counts are spaced out, and a terminal line is rewritten and then closed.

use std::cell::Cell;

use super::*;

fn written(live: bool, act: impl FnOnce(&Screen<'_>, &Cell<u64>)) -> String {
    let start = Instant::now();
    let millis = Cell::new(0_u64);
    let now = || start + Duration::from_millis(millis.get());
    let mut out = Vec::new();
    act(&Screen::new(&mut out, live, &now), &millis);
    String::from_utf8(out).expect("utf8")
}

#[test]
fn a_file_gets_a_count_at_most_every_five_seconds() {
    let said = written(false, |screen, millis| {
        screen.line(format_args!("reading"));
        for second in 1..=12 {
            millis.set(second * 1000);
            screen.count(format_args!("{second} read"));
        }
        screen.line(format_args!("done"));
        screen.close();
    });
    assert_eq!(said, "reading\n5 read\n10 read\ndone\n");
}

#[test]
fn a_terminal_rewrites_one_line_and_clears_what_was_longer() {
    let said = written(true, |screen, millis| {
        millis.set(1000);
        screen.count(format_args!("100 read"));
        screen.count(format_args!("dropped"));
        millis.set(2000);
        screen.count(format_args!("2 read"));
        screen.line(format_args!("ok"));
        millis.set(3000);
        screen.count(format_args!("3 read"));
        screen.close();
        screen.close();
    });
    assert_eq!(said, "\r100 read\r2 read  \rok    \n\r3 read\n");
}
