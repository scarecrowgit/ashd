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
//! **Through a restart** the locks do not lapse, not even for the moment in which logind would see
//! a closed lid and act on it: the service manager keeps a copy of each ([`crate::fdstore`]) and
//! hands it to the next shell, which goes on with it. What the state file does not want is closed,
//! what it wants and is missing is taken. When the unit really stops the copies go.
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
use crate::{fdstore::FdStore, service::ManagerProxy};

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
/// Their names in the fd store.
pub(crate) const IDLE_NAME: &str = "awake-idle";
pub(crate) const LID_NAME: &str = "awake-lid";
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
    Real(std::os::fd::OwnedFd),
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
    fds: FdStore,
    /// The locks were asked of logind in an earlier connection to it: ask anew.
    stale: bool,
}

impl Keeper {
    pub(crate) fn new(store: Option<Store>, mock: Mock) -> Self {
        Self { store, mock, ..Self::default() }
    }

    /// Go on with the locks the last shell left in the fd store, before logind is even found. (That
    /// they are the right ones is settled by [`Self::restore`].)
    pub(crate) fn adopt(&mut self, fds: FdStore, left: Vec<(String, std::os::fd::OwnedFd)>) {
        self.fds = fds;
        let want = self.store.as_ref().map(Store::load).unwrap_or_default();
        for (name, fd) in left {
            let (slot, wanted) = match name.as_str() {
                IDLE_NAME => (&mut self.idle, want.on()),
                LID_NAME => (&mut self.lid, want.lid()),
                other => {
                    tracing::warn!("stay awake: {other:?} in the fd store is not ours");
                    self.fds.remove(other);
                    continue;
                }
            };
            if wanted && slot.is_none() {
                *slot = Some(Lock::Real(fd));
            } else if !wanted {
                self.fds.remove(&name);
            }
        }
        self.state.mode = match (&self.idle, &self.lid) {
            (Some(_), Some(_)) => Awake::Lid,
            (Some(_), None) => Awake::Idle,
            _ => Awake::Off,
        };
        if self.state.mode.on() {
            tracing::info!("stay awake: {} goes on from the last shell", self.state.mode.word());
        }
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
        self.state.refused = match self.take(want, giver, false).await {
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

    /// logind is there: take what is missing of what this boot's shell held. When it is there again,
    /// take all of it anew. What was chosen comes back whole, or the switch is off and says why:
    /// never as something the user did not choose.
    pub(crate) async fn restore(&mut self, giver: &Giver<'_>) {
        // (what was adopted may be only a part of it)
        let want = self.state.mode.max(self.store.as_ref().map(Store::load).unwrap_or_default());
        if want.on() {
            self.retake(want, giver, self.stale).await;
        }
        self.stale = true;
    }

    /// Answer the wish that waits, if one does.
    pub(crate) async fn catch_up(&mut self, giver: &Giver<'_>) {
        if let Some(want) = self.waiting.take() {
            self.set(want, giver).await;
        }
    }

    /// `anew`: also what is held already. The old lock is let go when the new one is there.
    async fn retake(&mut self, want: Awake, giver: &Giver<'_>, anew: bool) {
        let (mode, refused) = match self.take(want, giver, anew).await {
            Ok(()) => (want, None),
            Err(r) => {
                tracing::warn!("stay awake: {} not taken again, it is off: {}", want.word(), r.why);
                (Awake::Off, Some(r))
            }
        };
        (self.state.mode, self.state.refused) = (mode, refused);
        if !mode.on() {
            self.release().await;
        }
        if let Some(s) = &self.store {
            s.save(mode);
        }
    }

    /// Let go of the locks (off, or before a sleep that was asked for: they would forbid it). When
    /// this returns the copies in the fd store are closed too.
    pub(crate) async fn release(&mut self) {
        self.hold(IDLE_NAME, None);
        self.hold(LID_NAME, None);
        self.fds.settled().await;
    }

    /// Put a lock (or nothing) in its place, here and in the fd store.
    fn hold(&mut self, name: &'static str, lock: Option<Lock>) {
        use std::os::fd::AsFd as _;
        match &lock {
            Some(Lock::Real(fd)) => self.fds.put(name, fd.as_fd()),
            _ => self.fds.remove(name),
        }
        *(if name == IDLE_NAME { &mut self.idle } else { &mut self.lid }) = lock;
    }

    /// After it.
    pub(crate) async fn resume(&mut self, giver: &Giver<'_>) {
        if self.state.mode.on() && self.idle.is_none() {
            self.retake(self.state.mode, giver, false).await;
        }
    }

    async fn take(&mut self, want: Awake, giver: &Giver<'_>, anew: bool) -> Result<(), Refused> {
        if want.lid() && self.state.lid.is_none() {
            return Err(Refused { lid: true, why: "This machine has no lid.".into() });
        }
        if !want.on() {
            self.release().await;
            return Ok(());
        }
        let refused = |lid| move |why| Refused { lid, why };
        // What is new is kept aside until all of it is there.
        let idle = if anew || self.idle.is_none() { Some(self.lock(IDLE_LOCK, giver).await.map_err(refused(false))?) } else { None };
        let lid = if want.lid() && (anew || self.lid.is_none()) { Some(self.lock(LID_LOCK, giver).await.map_err(refused(true))?) } else { None };
        if idle.is_some() {
            self.hold(IDLE_NAME, idle);
        }
        if lid.is_some() {
            self.hold(LID_NAME, lid);
        } else if !want.lid() && self.lid.is_some() {
            self.hold(LID_NAME, None);
            self.fds.settled().await;
        }
        Ok(())
    }

    async fn lock(&self, what: &'static str, giver: &Giver<'_>) -> Result<Lock, String> {
        match giver {
            Giver::Nobody => Err("The login service is silent.".into()),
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
                    Some(Ok(fd)) => Ok(Lock::Real(fd.into())),
                    Some(Err(e)) => Err(why(&e)),
                    None => Err("The login service is silent.".into()),
                }
            }
        }
    }
}

fn denied() -> String {
    "Not allowed by the system.".into()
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
    "The login service is silent.".into()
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
        assert_eq!(k.state.refused, Some(Refused { lid: false, why: "Not allowed by the system.".into() }));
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
        // the lid is refused this time: off, not the half of it nobody chose
        let k = start(&store, "lid,refuse-lid");
        assert_eq!((k.state.mode, held(&k), k.state.refused.is_some_and(|r| r.lid)), (Awake::Off, (false, false), true));
        assert_eq!(start(&store, "lid").state.mode, Awake::Off, "and that is remembered");
        set(&mut start(&store, "lid"), Awake::Idle);
        assert_eq!(start(&store, "lid").state.mode, Awake::Idle, "on is on, without the lid");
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
        smol::block_on(k.release());
        assert_eq!((k.state.mode, held(&k)), (Awake::Lid, (false, false)));
        smol::block_on(k.resume(&Giver::Fake));
        assert_eq!((k.state.mode, held(&k)), (Awake::Lid, (true, true)));
        // off stays off
        set(&mut k, Awake::Off);
        smol::block_on(k.resume(&Giver::Fake));
        assert_eq!(held(&k), (false, false));
    }

    use crate::fdstore::tests::Manager;

    /// The next shell under the service manager `m`, before it has found logind.
    fn next_shell(m: &Manager, store: &Store) -> Keeper {
        let mut k = Keeper::new(Some(store.clone()), Mock::parse("lid"));
        k.adopt(m.client(), m.hand_over());
        k.set_lid(k.mock_lid());
        k
    }

    fn scratch(name: &str) -> Store {
        Store { file: std::env::temp_dir().join(format!("ashd-awake-{name}-{}", std::process::id())), boot: "boot-1".into() }
    }

    /// Something put into the store by the last shell; the reader tells when the last copy is closed.
    fn left(m: &Manager, name: &str) -> std::io::PipeReader {
        use std::os::fd::AsFd as _;
        let (r, w) = std::io::pipe().unwrap();
        m.client().put(name, w.as_fd());
        assert!(smol::block_on(m.client().settled()));
        r
    }

    /// Waits for the last copy to be closed (a test that hangs here: it never was).
    fn closed(mut r: std::io::PipeReader) -> bool {
        std::io::Read::read(&mut r, &mut [0u8]).unwrap() == 0
    }

    #[test]
    fn the_next_shell_goes_on_with_the_same_locks() {
        let (m, store) = (Manager::new(), scratch("adopt"));
        store.save(Awake::Lid);
        let (a, b) = (left(&m, IDLE_NAME), left(&m, LID_NAME));
        let mut k = next_shell(&m, &store);
        assert_eq!((k.state.mode, held(&k)), (Awake::Lid, (true, true)), "at once, without logind");
        smol::block_on(k.restore(&Giver::Nobody));
        assert_eq!((k.state.mode, k.state.refused.clone()), (Awake::Lid, None), "logind was not asked");
        // The shell that goes leaves the copies where they are …
        drop(k);
        assert_eq!(m.names(), [IDLE_NAME, LID_NAME]);
        // … the switch takes them out.
        let mut k = next_shell(&m, &store);
        set(&mut k, Awake::Off);
        assert!(m.names().is_empty() && closed(a) && closed(b), "off is off when the answer is there");
    }

    #[test]
    fn stopped_and_started_in_one_boot_with_an_empty_store() {
        // The unit really stopped (niri was left and started again): systemd dropped the copies,
        // the file lives on.
        for chosen in [Awake::Idle, Awake::Lid] {
            let (m, store) = (Manager::new(), scratch("stopped"));
            store.save(chosen);
            let mut k = next_shell(&m, &store);
            assert_eq!(k.state.mode, Awake::Off, "nothing is held yet");
            smol::block_on(k.restore(&Giver::Fake));
            assert_eq!((k.state.mode, held(&k), store.load()), (chosen, (true, chosen.lid()), chosen));
            store.save(Awake::Off);
        }
    }

    #[test]
    fn what_the_file_does_not_want_is_closed() {
        let (m, store) = (Manager::new(), scratch("unwanted"));
        // switched off, or another boot: nothing is wanted
        let (a, b, c) = (left(&m, IDLE_NAME), left(&m, LID_NAME), left(&m, "something-else"));
        let k = next_shell(&m, &store);
        smol::block_on(k.fds.settled());
        assert_eq!((k.state.mode, held(&k)), (Awake::Off, (false, false)));
        assert!(m.names().is_empty() && closed(a) && closed(b) && closed(c));
        // only the lid's part is not
        store.save(Awake::Idle);
        let (_a, b) = (left(&m, IDLE_NAME), left(&m, LID_NAME));
        let k = next_shell(&m, &store);
        smol::block_on(k.fds.settled());
        assert_eq!((k.state.mode, held(&k), m.names()), (Awake::Idle, (true, false), vec![IDLE_NAME.to_string()]));
        assert!(closed(b));
        store.save(Awake::Off);
    }

    #[test]
    fn what_is_missing_is_taken() {
        let (m, store) = (Manager::new(), scratch("missing"));
        store.save(Awake::Lid);
        let _a = left(&m, IDLE_NAME);
        let mut k = next_shell(&m, &store);
        assert_eq!(k.state.mode, Awake::Idle, "true to what is held");
        smol::block_on(k.restore(&Giver::Fake));
        assert_eq!((k.state.mode, held(&k)), (Awake::Lid, (true, true)));
        assert!(matches!((&k.idle, &k.lid), (Some(Lock::Real(_)), Some(Lock::Fake(LID_LOCK)))), "the one that was there stays");
        store.save(Awake::Off);
    }

    #[test]
    fn a_sleep_takes_the_copies_out_first() {
        let (m, store) = (Manager::new(), scratch("sleep"));
        store.save(Awake::Lid);
        let (a, b) = (left(&m, IDLE_NAME), left(&m, LID_NAME));
        let mut k = next_shell(&m, &store);
        smol::block_on(k.release());
        assert!(m.names().is_empty() && closed(a) && closed(b), "or logind would refuse to sleep");
        assert_eq!((k.state.mode, store.load()), (Awake::Lid, Awake::Lid), "it is let go for the sleep only");
        store.save(Awake::Off);
    }

    #[test]
    fn a_logind_that_starts_again_is_asked_anew() {
        let (m, store) = (Manager::new(), scratch("anew"));
        store.save(Awake::Idle);
        let a = left(&m, IDLE_NAME);
        let mut k = next_shell(&m, &store);
        smol::block_on(k.restore(&Giver::Fake));
        assert!(matches!(k.idle, Some(Lock::Real(_))));
        smol::block_on(k.restore(&Giver::Fake));
        assert!(matches!(k.idle, Some(Lock::Fake(_))), "the old lock was given by a logind that is gone");
        smol::block_on(k.fds.settled());
        assert!(closed(a));
        store.save(Awake::Off);
    }

    #[test]
    fn finding_a_lid() {
        assert!(!has_lid(Path::new("/nonexistent")));
        assert!(has_lid(Path::new("/proc/self/fd")), "a directory with something in it");
    }
}
