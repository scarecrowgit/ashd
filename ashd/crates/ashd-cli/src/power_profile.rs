//! `ashd power-profile get | set <name> | cycle`: power-profiles-daemon on the system bus,
//! directly (no shell needed; a running shell follows through `PropertiesChanged`). Bindable
//! to a key: `ashd power-profile cycle`.

use anyhow::{Context as _, anyhow, bail};
use ashd_svc_powerprofiles::{PowerProfilesState, Profile, blocking};

use crate::{cli::PowerProfileCmd, ui::EXIT_OK};

fn state() -> anyhow::Result<PowerProfilesState> {
    blocking::get().context("power-profiles-daemon (net.hadess.PowerProfiles) is not reachable")
}

fn json_state(st: &PowerProfilesState) -> serde_json::Value {
    serde_json::json!({
        "active": st.active.map(Profile::as_str),
        "profiles": st.profiles.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
        "degraded": st.degraded,
        "holds": st.holds.iter().map(|h| serde_json::json!({
            "profile": h.profile.map(Profile::as_str), "application_id": h.application_id, "reason": h.reason,
        })).collect::<Vec<_>>(),
    })
}

fn switch(p: Profile, st: &PowerProfilesState) -> anyhow::Result<()> {
    if !st.profiles.contains(&p) {
        bail!("this machine does not offer {} (offers: {})", p.as_str(), st.profiles.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", "));
    }
    blocking::set(p).with_context(|| format!("switching to {}", p.as_str()))
}

pub fn run(cmd: PowerProfileCmd, json: bool) -> anyhow::Result<u8> {
    let st = state()?;
    match cmd {
        PowerProfileCmd::Get => {
            if json {
                println!("{}", json_state(&st));
            } else {
                println!("{}", st.active.map(Profile::as_str).unwrap_or("unknown"));
            }
        }
        PowerProfileCmd::Set { name } => {
            let p = Profile::parse(&name).ok_or_else(|| anyhow!("unknown profile {name:?} (power-saver, balanced, performance)"))?;
            switch(p, &st)?;
        }
        PowerProfileCmd::Cycle => {
            let p = st.next().context("the daemon offers no profiles")?;
            switch(p, &st)?;
            println!("{}", p.as_str());
        }
    }
    Ok(EXIT_OK)
}
