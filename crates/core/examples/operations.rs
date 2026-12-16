#![forbid(unsafe_code)]

#[path = "../trace_fixture.rs"]
mod trace;

fn main() {
    trace::run();
}
