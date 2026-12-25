//! `insert TEXT`: inserts TEXT into the focused text field of the compositor named by
//! WAYLAND_DISPLAY and prints what happened and how long it took.

fn main() {
    let text = std::env::args().nth(1).expect("usage: insert TEXT");
    let start = std::time::Instant::now();
    let outcome = text_insert::insert(&text, || true);
    println!(
        "{outcome:?} {:.1} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
}
