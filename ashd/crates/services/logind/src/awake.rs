//! "Stay awake": the shell keeps logind's inhibitor locks for as long as the user wants the
//! machine up, and with them its own idle steps (`ashd-svc-idle` stands still while one covers
//! `idle`; the shell's power bridge tells it as well).
//!
//! * [`Awake::Idle`] holds `sleep:idle`: nothing sends the machine to sleep by itself.
//! * [`Awake::Lid`] holds `handle-lid-switch` besides. logind asks for that lock before any of
//!   `HandleLidSwitch`, `HandleLidSwitchExternalPower` and `HandleLidSwitchDocked`.
//!
//! All in `block` mode, a file descriptor each: closing it gives the lock back, so a shell that
//! dies leaves nothing behind.
//!
//! **Refused**: when logind says no (or is not there) the mode stays what it was and
//! [`AwakeState::refused`] says why. What a mode needs is taken whole or not at all.
//!
//! **Asked to sleep**: Suspend and Hibernate through this service (the session menu, an empty
//! battery) are the user's word against his own switch: the locks are let go for them and taken
//! again when the machine is back.
//!
//! **Kept** in `$XDG_RUNTIME_DIR/ashd/awake` as `idle <boot id>` or `lid <boot id>`: a shell that
//! starts again takes the same locks, another boot (or a new login, which empties that directory)
//! starts without.
//!
//! **`ASHD_FAKE_POWER=1`**: no lock is asked of logind, only logged. `ASHD_AWAKE_MOCK`, honoured
//! only then, is a list of `lid` (there is a lid, set up like the Surface's), `refuse` and
//! `refuse-lid`.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use smol::future::or;
use zbus::zvariant::OwnedFd;

use crate::service::ManagerProxy;

/// What keeps the machine up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Awake {
    #[default]
    Off,
    /// It does not lock, go dark or sleep by itself.
    Idle,
    /// Nor when the lid is closed.
    Lid,
}

impl Awake {
    pub fn on(self) -> bool {
        self != Awake::Off
    }

    pub fn lid(self) -> bool {
        self == Awake::Lid
    }

    fn word(self) -> &'static str {
        match self {
            Awake::Off => "off",
            Awake::Idle => "idle",
            Awake::Lid => "lid",
        }
    }
}

/// logind's settings for the lid (`suspend`, `ignore`, …), as it reports them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LidSwitch {
    pub battery: String,
    /// Empty: the same as `battery`.
    pub charger: String,
    /// With an external screen.
    pub docked: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// It was the lid that could not be had.
    pub lid: bool,
    /// A sentence.
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AwakeState {
    pub mode: Awake,
    /// Why the last wish was not granted; gone with the next one that is.
    pub refused: Option<Refused>,
    /// Counts the wishes answered: whoever asked waits for it to move.
    pub answered: u64,
    /// `None`: this machine has no lid.
    pub lid: Option<LidSwitch>,
}

const IDLE_LOCK: &str = "sleep:idle";
const LID_LOCK: &str = "handle-lid-switch";
/// Deadline of one `Inhibit`.
const TIMEOUT: Duration = Duration::from_secs(5);

/// Who gives the locks.
pub(crate) enum Giver<'a> {
    Logind(&'a ManagerProxy<'a>),
    /// `ASHD_FAKE_POWER`.
    Fake,
    /// No connection to logind now.
    Nobody,
}

/// A lock, held until dropped.
enum Lock {
    /// (Never read: closing it is what counts.)
    Real(#[allow(dead_code)] OwnedFd),
    Fake(&'static str),
}

impl Drop for Lock {
    fn drop(&mut self) {
        if let Lock::Fake(what) = self {
            tracing::warn!(target: "ashd_svc_logind::fake", "ASHD_FAKE_POWER: would release the inhibitor {what}");
        }
    }
}

/// How the test session answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Mock {
    pub lid: bool,
    pub refuse: bool,
    pub refuse_lid: bool,
}

impl Mock {
    pub(crate) fn parse(list: &str) -> Self {
        let has = |w| list.split(',').any(|s| s.trim() == w);
        Self { lid: has("lid"), refuse: has("refuse"), refuse_lid: has("refuse-lid") }
    }
}

/// Where the mode is remembered, and the boot it is good for.
#[derive(Clone, Debug)]
pub(crate) struct Store {
    pub file: PathBuf,
    pub boot: String,
}

impl Store {
    /// `None` without a runtime directory or a boot id: then nothing is remembered.
    pub(crate) fn system() -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty())?);
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?.trim().to_string();
        (!boot.is_empty()).then(|| Self { file: dir.join("ashd/awake"), boot })
    }

    fn load(&self) -> Awake {
        let Ok(text) = std::fs::read_to_string(&self.file) else { return Awake::Off };
        match text.trim().split_once(' ') {
            Some((mode, boot)) if boot == self.boot => {
                [Awake::Idle, Awake::Lid].into_iter().find(|m| m.word() == mode).unwrap_or_default()
            }
            _ => Awake::Off,
        }
    }

    fn save(&self, mode: Awake) {
        let done = if mode.on() {
            let made = self.file.parent().map_or(Ok(()), std::fs::create_dir_all);
            made.and_then(|()| std::fs::write(&self.file, format!("{} {}\n", mode.word(), self.boot)))
        } else {
            match std::fs::remove_file(&self.file) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r,
            }
        };
        if let Err(e) = done {
            tracing::warn!("stay awake: cannot remember it in {}: {e}", self.file.display());
        }
    }
}

/// Keeps the locks. It outlives a connection to logind.
#[derive(Default)]
pub(crate) struct Keeper {
    state: AwakeState,
    idle: Option<Lock>,
    lid: Option<Lock>,
    store: Option<Store>,
    mock: Mock,
    /// A wish that came while logind was being looked for; it is answered when that is decided.
    pub(crate) waiting: Option<Awake>,
}

impl Keeper {
    pub(crate) fn new(store: Option<Store>, mock: Mock) -> Self {
        Self { store, mock, ..Self::default() }
    }

    pub(crate) fn state(&self) -> AwakeState {
        self.state.clone()
    }

    pub(crate) fn set_lid(&mut self, lid: Option<LidSwitch>) {
        self.state.lid = lid;
    }

    pub(crate) fn mock_lid(&self) -> Option<LidSwitch> {
        self.mock.lid.then(|| LidSwitch { battery: "suspend-then-hibernate".into(), charger: "suspend".into(), docked: "ignore".into() })
    }

    /// The user's wish. Granted whole, or everything stays as it is and `refused` says why.
    pub(crate) async fn set(&mut self, want: Awake, giver: &Giver<'_>) {
        self.state.refused = match self.take(want, giver).await {
            Ok(()) => {
                self.state.mode = want;
                if let Some(s) = &self.store {
                    s.save(want);
                }
                tracing::info!("stay awake: {}", want.word());
                None
            }
            Err(r) => {
                tracing::warn!("stay awake: {} refused: {}", want.word(), r.why);
                Some(r)
            }
        };
        self.state.answered += 1;
    }

    /// logind is there (again): take what this boot's shell held, anew. Without the lid's lock the
    /// other one is still worth having; without either the switch is off, and says so.
    pub(crate) async fn restore(&mut self, giver: &Giver<'_>) {
        let want = if self.state.mode.on() { self.state.mode } else { self.store.as_ref().map(Store::load).unwrap_or_default() };
        self.release();
        if want.on() {
            self.retake(want, giver).await;
        }
    }

    /// Answer the wish that waits, if one does.
    pub(crate) async fn catch_up(&mut self, giver: &Giver<'_>) {
        if let Some(want) = self.waiting.take() {
            self.set(want, giver).await;
        }
    }

    async fn retake(&mut self, want: Awake, giver: &Giver<'_>) {
        let mut mode = want;
        let mut refused = None;
        while mode.on() {
            match self.take(mode, giver).await {
                Ok(()) => break,
                Err(r) => {
                    tracing::warn!("stay awake: {} not taken again: {}", mode.word(), r.why);
                    mode = if r.lid { Awake::Idle } else { Awake::Off };
                    refused = refused.or(Some(r));
                }
            }
        }
        (self.state.mode, self.state.refused) = (mode, refused);
        if let Some(s) = &self.store {
            s.save(mode);
        }
    }

    /// Before a sleep that was asked for: the locks would forbid it.
    pub(crate) fn release(&mut self) {
        (self.idle, self.lid) = (None, None);
    }

    /// After it.
    pub(crate) async fn resume(&mut self, giver: &Giver<'_>) {
        if self.state.mode.on() && self.idle.is_none() {
            self.retake(self.state.mode, giver).await;
        }
    }

    async fn take(&mut self, want: Awake, giver: &Giver<'_>) -> Result<(), Refused> {
        if want == Awake::Lid && self.state.lid.is_none() {
            return Err(Refused { lid: true, why: "This machine has no lid.".into() });
        }
        let refused = |lid| move |why| Refused { lid, why };
        // What is new is kept aside until all of it is there.
        let idle = if want.on() && self.idle.is_none() { Some(self.lock(IDLE_LOCK, giver).await.map_err(refused(false))?) } else { None };
        let lid = if want == Awake::Lid && self.lid.is_none() { Some(self.lock(LID_LOCK, giver).await.map_err(refused(true))?) } else { None };
        if idle.is_some() || !want.on() {
            self.idle = idle;
        }
        if lid.is_some() || want != Awake::Lid {
            self.lid = lid;
        }
        Ok(())
    }

    async fn lock(&self, what: &'static str, giver: &Giver<'_>) -> Result<Lock, String> {
        match giver {
            Giver::Nobody => Err("The login service does not answer.".into()),
            Giver::Fake if self.mock.refuse || (self.mock.refuse_lid && what == LID_LOCK) => Err(denied()),
            Giver::Fake => {
                tracing::warn!(target: "ashd_svc_logind::fake", "ASHD_FAKE_POWER: would take the inhibitor {what}");
                Ok(Lock::Fake(what))
            }
            Giver::Logind(m) => {
                let asked = or(async { Some(m.inhibit(what, "ashd", "Stay awake", "block").await) }, async {
                    smol::Timer::after(TIMEOUT).await;
                    None
                });
                match asked.await {
                    Some(Ok(fd)) => Ok(Lock::Real(fd)),
                    Some(Err(e)) => Err(why(&e)),
                    None => Err("The login service does not answer.".into()),
                }
            }
        }
    }
}

fn denied() -> String {
    "The system does not allow it.".into()
}

/// logind's error as a sentence.
fn why(e: &zbus::Error) -> String {
    if let zbus::Error::MethodError(name, text, _) = e {
        let no = ["AccessDenied", "InteractiveAuthorizationRequired", "NotAuthorized"];
        return match text {
            _ if no.iter().any(|n| name.ends_with(n)) => denied(),
            Some(t) if !t.trim().is_empty() => format!("The system says: {}.", t.trim().trim_end_matches('.')),
            _ => format!("The system says: {name}."),
        };
    }
    "The login service does not answer.".into()
}

/// The kernel lists a lid switch.
pub(crate) fn has_lid(proc_acpi_lid: &Path) -> bool {
    std::fs::read_dir(proc_acpi_lid).is_ok_and(|mut d| d.next().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keeper(mock: &str, store: Option<&Store>) -> Keeper {
        let mut k = Keeper::new(store.cloned(), Mock::parse(mock));
        k.set_lid(k.mock_lid());
        k
    }

    fn set(k: &mut Keeper, want: Awake) -> Awake {
        smol::block_on(k.set(want, &Giver::Fake));
        k.state.mode
    }

    /// Which locks are held.
    fn held(k: &Keeper) -> (bool, bool) {
        (k.idle.is_some(), k.lid.is_some())
    }

    #[test]
    fn each_mode_holds_what_it_needs() {
        let mut k = keeper("lid", None);
        assert_eq!((k.state.mode, held(&k)), (Awake::Off, (false, false)));
        assert_eq!((set(&mut k, Awake::Idle), held(&k)), (Awake::Idle, (true, false)));
        assert_eq!((set(&mut k, Awake::Lid), held(&k)), (Awake::Lid, (true, true)));
        assert_eq!((set(&mut k, Awake::Idle), held(&k)), (Awake::Idle, (true, false)));
        assert_eq!((set(&mut k, Awake::Lid), held(&k)), (Awake::Lid, (true, true)));
        assert_eq!((set(&mut k, Awake::Off), held(&k)), (Awake::Off, (false, false)));
        assert_eq!((set(&mut k, Awake::Lid), held(&k)), (Awake::Lid, (true, true)), "both at once");
        assert_eq!((k.state.answered, k.state.refused.clone()), (6, None));
    }

    #[test]
    fn a_refusal_changes_nothing_and_says_why() {
        let mut k = keeper("lid,refuse", None);
        assert_eq!((set(&mut k, Awake::Idle), held(&k)), (Awake::Off, (false, false)));
        assert_eq!(k.state.refused, Some(Refused { lid: false, why: "The system does not allow it.".into() }));
        // the lid alone: neither half-way from off …
        let mut k = keeper("lid,refuse-lid", None);
        assert_eq!((set(&mut k, Awake::Lid), held(&k)), (Awake::Off, (false, false)));
        assert!(k.state.refused.as_ref().unwrap().lid);
        // … nor does it take the other one away
        assert_eq!(set(&mut k, Awake::Idle), Awake::Idle);
        assert_eq!(k.state.refused, None);
        assert_eq!((set(&mut k, Awake::Lid), held(&k)), (Awake::Idle, (true, false)));
        // no logind at all; giving up always works
        smol::block_on(k.set(Awake::Lid, &Giver::Nobody));
        assert_eq!(k.state.mode, Awake::Idle);
        smol::block_on(k.set(Awake::Off, &Giver::Nobody));
        assert_eq!((k.state.mode, held(&k), k.state.refused), (Awake::Off, (false, false), None));
        // a machine without a lid
        let mut k = keeper("", None);
        assert_eq!(set(&mut k, Awake::Lid), Awake::Off);
        assert_eq!(k.state.refused.unwrap().why, "This machine has no lid.");
    }

    #[test]
    fn it_outlives_the_shell_but_not_the_boot() {
        let dir = std::env::temp_dir().join(format!("ashd-awake-{}", std::process::id()));
        let store = Store { file: dir.join("ashd/awake"), boot: "boot-1".into() };
        let start = |store: &Store, mock: &str| {
            let mut k = keeper(mock, Some(store));
            smol::block_on(k.restore(&Giver::Fake));
            k
        };
        assert_eq!(start(&store, "lid").state.mode, Awake::Off, "nothing was on");
        set(&mut keeper("lid", Some(&store)), Awake::Lid);
        // the shell starts again
        let k = start(&store, "lid");
        assert_eq!((k.state.mode, held(&k)), (Awake::Lid, (true, true)));
        // another boot
        let next = Store { boot: "boot-2".into(), ..store.clone() };
        assert_eq!(start(&next, "lid").state.mode, Awake::Off);
        // the lid is refused this time: the rest is kept, and that is remembered
        let k = start(&store, "lid,refuse-lid");
        assert_eq!((k.state.mode, held(&k), k.state.refused.is_some_and(|r| r.lid)), (Awake::Idle, (true, false), true));
        assert_eq!(start(&store, "lid").state.mode, Awake::Idle);
        // switched off: off
        set(&mut start(&store, "lid"), Awake::Off);
        assert_eq!(start(&store, "lid").state.mode, Awake::Off);
        // junk
        std::fs::write(&store.file, "always boot-1").unwrap();
        assert_eq!(start(&store, "lid").state.mode, Awake::Off);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sleep_that_was_asked_for_gets_through() {
        let mut k = keeper("lid", None);
        set(&mut k, Awake::Lid);
        k.release();
        assert_eq!((k.state.mode, held(&k)), (Awake::Lid, (false, false)));
        smol::block_on(k.resume(&Giver::Fake));
        assert_eq!((k.state.mode, held(&k)), (Awake::Lid, (true, true)));
        // off stays off
        set(&mut k, Awake::Off);
        smol::block_on(k.resume(&Giver::Fake));
        assert_eq!(held(&k), (false, false));
    }

    #[test]
    fn finding_a_lid() {
        assert!(!has_lid(Path::new("/nonexistent")));
        assert!(has_lid(Path::new("/proc/self/fd")), "a directory with something in it");
    }
}
