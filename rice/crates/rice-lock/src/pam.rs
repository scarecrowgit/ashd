//! PAM authentication for rice-lock.

use zeroize::Zeroizing;

/// PAM service name (`/etc/pam.d/rice-lock`, provided by the NixOS module).
pub const SERVICE: &str = "rice-lock";

/// Authenticate `user` with `password`. Blocking: run off the render loop.
#[allow(dead_code)]
pub fn authenticate(user: &str, password: &Zeroizing<String>) -> anyhow::Result<()> {
    let _ = (user, password.len());
    anyhow::bail!("PAM authentication is not implemented yet (owner: lock)")
}
