#[cfg(target_os = "horizon")]
fn main() {
    hbc_rs::platform::run();
}

#[cfg(not(target_os = "horizon"))]
fn main() {
    eprintln!(
        "hbc-rs ne tourne que sur 3DS : `make` (cargo 3ds build). Sur PC, lance `cargo test`."
    );
}
