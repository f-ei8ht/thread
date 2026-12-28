#![forbid(unsafe_code)]

mod app;

fn main() {
    rune::run(app::spec());
}
