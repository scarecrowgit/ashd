//! Face sign-in outside the UI: whether a scan can run, asking PAM for one, and telling a
//! boot from a log out.
//!
//! greetd runs the whole PAM stack for every password attempt, so a face module in it would
//! switch the camera on each time. It runs only when the greeter asks: [`request`] leaves
//! the user name in `<run>/scan`, a PAM rule in front of the face module (NixOS:
//! `modules/desktop/session.nix`) takes the file away and skips the module unless the name
//! is the one signing in. The greeter can ask for a scan, never vouch for its result.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use ashd_lockui::FaceReason;
use serde::Deserialize;

/// Where the kernel tells about the lid (howdy looks there too).
pub const LID_DIR: &str = "/proc/acpi/button/lid";

/// `face` in `/etc/ashd/greeter.json`; its presence turns face sign-in on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FaceConfig {
    /// howdy's `<user>.dat` files.
    #[serde(default = "default_models")]
    pub models: PathBuf,
    /// Directory of the greeter user, gone after a reboot.
    #[serde(default = "default_run")]
    pub run: PathBuf,
    /// The camera node, when known.
    #[serde(default)]
    pub device: Option<PathBuf>,
}

fn default_models() -> PathBuf {
    "/var/lib/howdy/models".into()
}

fn default_run() -> PathBuf {
    "/run/ashd-greeter".into()
}

impl FaceConfig {
    /// Can a scan for `user` run at all?
    pub fn check(&self, user: &str, lid_dir: &Path) -> Result<(), FaceReason> {
        // The name becomes a file name.
        if user.is_empty() || user.contains('/') || user.starts_with('.') || !self.models.join(format!("{user}.dat")).is_file() {
            return Err(FaceReason::NoModel);
        }
        if lid_closed(lid_dir) {
            return Err(FaceReason::LidClosed);
        }
        if self.device.as_deref().is_some_and(|d| !d.exists()) {
            return Err(FaceReason::Camera);
        }
        Ok(())
    }

    /// Someone signed in from here since the boot.
    pub fn after_logout(&self) -> bool {
        self.run.join("signed-in").exists()
    }

    pub fn mark_signed_in(&self) -> io::Result<()> {
        fs::write(self.run.join("signed-in"), "")
    }
}

fn lid_closed(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else { return false };
    entries.flatten().any(|e| fs::read_to_string(e.path().join("state")).is_ok_and(|s| s.contains("closed")))
}

/// Let the next PAM conversation for `user` run the face module.
pub fn request(run: &Path, user: &str) -> io::Result<()> {
    fs::write(run.join("scan"), user)
}

/// Take back a request nobody used.
pub fn withdraw(run: &Path) {
    let _ = fs::remove_file(run.join("scan"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_names_the_reason() {
        let tmp = tempfile::tempdir().unwrap();
        let (models, lid) = (tmp.path().join("models"), tmp.path().join("lid"));
        fs::create_dir_all(&models).unwrap();
        fs::create_dir_all(lid.join("LID0")).unwrap();
        fs::write(models.join("ivan.dat"), "[]").unwrap();
        fs::write(tmp.path().join("secret.dat"), "").unwrap();
        fs::write(lid.join("LID0/state"), "state:      open\n").unwrap();
        let camera = tmp.path().join("video2");
        let cfg = FaceConfig { models, run: tmp.path().into(), device: Some(camera.clone()) };
        assert_eq!(cfg.check("ivan", &lid), Err(FaceReason::Camera));
        fs::write(&camera, "").unwrap();
        assert_eq!(cfg.check("ivan", &lid), Ok(()));
        for nobody in ["root", "", "../secret", "."] {
            assert_eq!(cfg.check(nobody, &lid), Err(FaceReason::NoModel), "{nobody:?}");
        }
        fs::write(lid.join("LID0/state"), "state:      closed\n").unwrap();
        assert_eq!(cfg.check("ivan", &lid), Err(FaceReason::LidClosed));
        assert_eq!(cfg.check("ivan", &tmp.path().join("no-lid")), Ok(()), "a machine without a lid");
    }

    #[test]
    fn a_log_out_is_remembered() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = FaceConfig { models: default_models(), run: tmp.path().into(), device: None };
        assert!(!cfg.after_logout());
        cfg.mark_signed_in().unwrap();
        assert!(cfg.after_logout());
    }
}
