//! `rice-lock`: screen locker. ext-session-lock-v1 via smithay-client-toolkit (one lock
//! surface per output), UI from rice-lockui drawn with rice-gfx, authentication with
//! PAM (`pam-client`, service `rice-lock`), passwords in `zeroize::Zeroizing`.
//! Spawned by rice-shell (`Request::Lock`, logind `Lock` signal) through niri.
//!
//! Owner: lock. M0: refuses to run (a locker that does not lock must never pretend to).

mod pam;

fn main() -> std::process::ExitCode {
    eprintln!("rice-lock: not implemented yet (M0 scaffold); refusing to pretend the session is locked");
    let _ = pam::SERVICE;
    std::process::ExitCode::from(1)
}
