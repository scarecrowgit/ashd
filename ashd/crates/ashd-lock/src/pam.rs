//! Authentication for ashd-lock: PAM service `ashd-lock` (`/etc/pam.d/ashd-lock`, from
//! `modules/desktop/lock.nix`) through `pam-client`, run on a worker thread.
//!
//! Transactions are started by the UI thread ([`Worker::start`], see `flow.rs`) *before*
//! any password exists, so modules that need no password (pam_howdy: face recognition on
//! the IR camera) run as soon as the lock appears. The conversation forwards info/error
//! texts at once ([`AuthEvent::Info`]) and, on the first hidden prompt, reports
//! [`AuthEvent::Prompt`] and blocks until the UI answers it ([`Worker::answer`]) or
//! cancels it ([`Worker::cancel`], or the [`Worker`] is dropped): a cancelled prompt is a
//! conversation error, which ends the transaction. Further hidden prompts of the same
//! transaction get the same password (stacked modules).
//!
//! Every event and answer carries the transaction id; an answer for another transaction
//! is wiped and ignored, so a password can never answer a later transaction's prompt.
//!
//! The password lives in `Zeroizing` buffers. One unavoidable copy: pam-client takes the
//! conversation reply as a `CString`, `strdup`s it for libpam (which wipes and frees
//! its copy) and drops ours — `CString`'s drop only clears the first byte. We build that
//! `CString` in place from the zeroizing buffer (no reallocation) to keep it to one.
//!
//! The worker thread is detached: when the process exits (unlocked, or the compositor
//! ended the lock) it dies with it, even while blocked in a prompt.
//!
//! Feature `test-auth` (debug builds only, never in the Nix build) replaces PAM with a
//! fake transaction that prompts like pam_unix and compares against
//! `$ASHD_LOCK_TEST_PASSWORD`; `$ASHD_LOCK_TEST_FACE=ok|fail|quick` puts a fake face scan
//! (howdy's notice, then 1.5 s) before the prompt so the nested session can show it.

use std::{
    ffi::{CStr, CString},
    rc::Rc,
    sync::mpsc,
};

use zeroize::Zeroizing;

#[cfg(all(feature = "test-auth", not(debug_assertions)))]
compile_error!(
    "ashd-lock: the `test-auth` feature replaces PAM with an environment-variable password; it must never be \
     enabled in a release build"
);

/// PAM service name (`/etc/pam.d/ashd-lock`, provided by the NixOS module).
pub const SERVICE: &str = "ashd-lock";

/// Transaction id (per process, increasing).
pub type TxnId = u64;

/// Outcome of one transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthOutcome {
    Ok,
    /// Refused (wrong password, face not recognised and no password, cancelled prompt).
    Denied,
    /// Any other refusal, with the text to show (account expired, PAM broken, …).
    Error(String),
}

#[derive(Debug)]
pub enum AuthEvent {
    /// Text PAM wants shown (`PAM_TEXT_INFO` / `PAM_ERROR_MSG`), forwarded live.
    Info { id: TxnId, text: String },
    /// The transaction asks for the password and blocks until answered or cancelled.
    Prompt { id: TxnId },
    Done { id: TxnId, outcome: AuthOutcome },
}

/// What the UI sends to a blocked conversation.
enum Answer {
    Password(Zeroizing<String>),
    Cancel,
}

/// Handle to the worker thread. Dropping it cancels a blocked prompt and ends the thread.
pub struct Worker {
    start_tx: mpsc::Sender<TxnId>,
    answer_tx: mpsc::Sender<(TxnId, Answer)>,
}

impl Worker {
    /// Begin transaction `id` (queued if one is still running). False if the worker died.
    pub fn start(&self, id: TxnId) -> bool {
        self.start_tx.send(id).is_ok()
    }

    /// Answer transaction `id`'s password prompt.
    pub fn answer(&self, id: TxnId, password: Zeroizing<String>) -> bool {
        self.answer_tx.send((id, Answer::Password(password))).is_ok()
    }

    /// Make transaction `id`'s prompt fail (conversation error), ending the transaction.
    pub fn cancel(&self, id: TxnId) -> bool {
        self.answer_tx.send((id, Answer::Cancel)).is_ok()
    }
}

type Reply = Rc<dyn Fn(AuthEvent)>;

/// Conversation of one transaction: forwards texts, blocks on the first hidden prompt;
/// visible prompts get the user name.
struct Conversation {
    id: TxnId,
    user: String,
    reply: Reply,
    answers: Rc<mpsc::Receiver<(TxnId, Answer)>>,
    /// The answer to the first hidden prompt, reused for later ones in this transaction.
    password: Option<Zeroizing<Vec<u8>>>,
    /// Set when a prompt was cancelled (not a wrong password).
    cancelled: bool,
}

impl Conversation {
    fn wait_for_password(&mut self) -> Option<Zeroizing<Vec<u8>>> {
        (self.reply)(AuthEvent::Prompt { id: self.id });
        loop {
            match self.answers.recv() {
                Ok((id, Answer::Password(pw))) if id == self.id => return Some(Zeroizing::new(pw.as_bytes().to_vec())),
                Ok((id, Answer::Cancel)) if id == self.id => return None,
                // A stale answer for an earlier transaction: dropped (and wiped) here.
                Ok(_) => continue,
                // The UI side is gone (process shutting down).
                Err(_) => return None,
            }
        }
    }
}

impl pam_client::ConversationHandler for Conversation {
    fn prompt_echo_on(&mut self, _prompt: &CStr) -> Result<CString, pam_client::ErrorCode> {
        CString::new(self.user.clone()).map_err(|_| pam_client::ErrorCode::CONV_ERR)
    }

    fn prompt_echo_off(&mut self, _prompt: &CStr) -> Result<CString, pam_client::ErrorCode> {
        if self.password.is_none() {
            match self.wait_for_password() {
                Some(pw) => self.password = Some(pw),
                None => {
                    self.cancelled = true;
                    return Err(pam_client::ErrorCode::CONV_ERR);
                }
            }
        }
        let Some(password) = &self.password else { return Err(pam_client::ErrorCode::CONV_ERR) };
        // A copy of the zeroizing buffer with room for the NUL, so CString::new does not
        // reallocate; see the module docs for its fate.
        let mut bytes = Vec::with_capacity(password.len() + 1);
        bytes.extend_from_slice(password);
        CString::new(bytes).map_err(|e| {
            let mut v = e.into_vec();
            zeroize::Zeroize::zeroize(&mut v);
            pam_client::ErrorCode::CONV_ERR
        })
    }

    fn text_info(&mut self, msg: &CStr) {
        (self.reply)(AuthEvent::Info { id: self.id, text: msg.to_string_lossy().into_owned() });
    }

    fn error_msg(&mut self, msg: &CStr) {
        (self.reply)(AuthEvent::Info { id: self.id, text: msg.to_string_lossy().into_owned() });
    }
}

#[cfg_attr(feature = "test-auth", allow(dead_code))]
fn pam_transaction(conv: Conversation) -> AuthOutcome {
    use pam_client::{Context, ErrorCode, Flag};
    let user = conv.user.clone();
    let mut ctx = match Context::new(SERVICE, Some(&user), conv) {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("pam_start({SERVICE}) failed: {e}");
            return AuthOutcome::Error(format!("PAM service {SERVICE} unavailable"));
        }
    };
    let result = ctx.authenticate(Flag::NONE).and_then(|()| ctx.acct_mgmt(Flag::NONE));
    if ctx.conversation_mut().cancelled {
        return AuthOutcome::Denied;
    }
    match result {
        Ok(()) => AuthOutcome::Ok,
        Err(e) => match e.code() {
            ErrorCode::AUTH_ERR | ErrorCode::CRED_INSUFFICIENT | ErrorCode::CONV_ERR => AuthOutcome::Denied,
            // Correct password, expired: the session is already this user's — unlock, and
            // leave changing the password to a terminal.
            ErrorCode::NEW_AUTHTOK_REQD => {
                tracing::warn!("password expired for {user}; unlocking anyway (change it with `passwd`)");
                AuthOutcome::Ok
            }
            ErrorCode::ACCT_EXPIRED => AuthOutcome::Error("Account expired".into()),
            ErrorCode::PERM_DENIED => AuthOutcome::Error("Permission denied".into()),
            ErrorCode::USER_UNKNOWN => AuthOutcome::Error(format!("Unknown user {user}")),
            ErrorCode::MAXTRIES => AuthOutcome::Error("Too many attempts (PAM)".into()),
            ErrorCode::AUTHINFO_UNAVAIL => AuthOutcome::Error("Authentication service unavailable".into()),
            code => {
                tracing::error!("PAM error {code:?}: {e}");
                AuthOutcome::Error(format!("PAM error: {}", e.message().unwrap_or("unknown")))
            }
        },
    }
}

/// test-auth: a fake stack shaped like the laptop's (optional face scan, then a pam_unix
/// style hidden prompt), driven through the real [`Conversation`].
#[cfg(feature = "test-auth")]
fn test_transaction(mut conv: Conversation) -> AuthOutcome {
    use pam_client::ConversationHandler as _;
    if let Ok(mode @ ("ok" | "fail" | "quick")) = std::env::var("ASHD_LOCK_TEST_FACE").as_deref() {
        conv.text_info(c"Attempting face detection");
        if mode == "quick" {
            conv.error_msg(c"There is no face model known");
        } else {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            if mode == "ok" {
                return AuthOutcome::Ok;
            }
        }
    }
    let Ok(answer) = conv.prompt_echo_off(c"Password: ") else { return AuthOutcome::Denied };
    let answer = Zeroizing::new(answer.into_bytes());
    std::thread::sleep(std::time::Duration::from_millis(400)); // let the spinner show
    match std::env::var("ASHD_LOCK_TEST_PASSWORD") {
        Ok(expected) if !expected.is_empty() => {
            let expected = Zeroizing::new(expected);
            if constant_time_eq(expected.as_bytes(), &answer) { AuthOutcome::Ok } else { AuthOutcome::Denied }
        }
        _ => AuthOutcome::Error("test-auth: ASHD_LOCK_TEST_PASSWORD is not set".into()),
    }
}

#[cfg(feature = "test-auth")]
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn transaction(conv: Conversation) -> AuthOutcome {
    #[cfg(feature = "test-auth")]
    {
        test_transaction(conv)
    }
    #[cfg(not(feature = "test-auth"))]
    {
        pam_transaction(conv)
    }
}

/// Worker thread: runs one transaction per [`Worker::start`], events go to `reply`.
pub fn spawn_worker(user: String, reply: impl Fn(AuthEvent) + Send + 'static) -> std::io::Result<Worker> {
    spawn_with(user, reply, transaction)
}

fn spawn_with(
    user: String,
    reply: impl Fn(AuthEvent) + Send + 'static,
    run: fn(Conversation) -> AuthOutcome,
) -> std::io::Result<Worker> {
    let (start_tx, start_rx) = mpsc::channel::<TxnId>();
    let (answer_tx, answer_rx) = mpsc::channel::<(TxnId, Answer)>();
    std::thread::Builder::new().name("ashd-lock-auth".into()).spawn(move || {
        let reply: Reply = Rc::new(reply);
        let answers = Rc::new(answer_rx);
        for id in start_rx {
            // Answers for transactions that ended before reading them: drop (wipe) them.
            while answers.try_recv().is_ok() {}
            let conv = Conversation {
                id,
                user: user.clone(),
                reply: reply.clone(),
                answers: answers.clone(),
                password: None,
                cancelled: false,
            };
            let outcome = run(conv);
            reply(AuthEvent::Done { id, outcome });
        }
    })?;
    Ok(Worker { start_tx, answer_tx })
}

#[cfg(test)]
mod tests {
    use std::{sync::Mutex, time::Duration};

    use super::*;

    fn conv(id: TxnId, answers: mpsc::Receiver<(TxnId, Answer)>, events: std::sync::Arc<Mutex<Vec<String>>>) -> Conversation {
        Conversation {
            id,
            user: "me".into(),
            reply: Rc::new(move |e| events.lock().unwrap().push(format!("{e:?}"))),
            answers: Rc::new(answers),
            password: None,
            cancelled: false,
        }
    }

    #[test]
    fn hidden_prompt_waits_for_the_answer_of_its_own_transaction() {
        use pam_client::ConversationHandler as _;
        let (tx, rx) = mpsc::channel();
        let events = std::sync::Arc::new(Mutex::new(Vec::new()));
        let mut c = conv(7, rx, events.clone());
        // a stale answer for an earlier transaction must not answer this prompt
        tx.send((6, Answer::Password(Zeroizing::new("old".into())))).unwrap();
        tx.send((7, Answer::Password(Zeroizing::new("s3cret".into())))).unwrap();
        assert_eq!(c.prompt_echo_off(c"Password: ").unwrap().as_bytes(), b"s3cret");
        assert_eq!(events.lock().unwrap().as_slice(), ["Prompt { id: 7 }"]);
        // a second hidden prompt (stacked module) reuses it without asking again
        assert_eq!(c.prompt_echo_off(c"Password: ").unwrap().as_bytes(), b"s3cret");
        assert_eq!(events.lock().unwrap().len(), 1);
        assert_eq!(c.prompt_echo_on(c"login: ").unwrap().as_bytes(), b"me");
        c.text_info(c"Attempting face detection");
        assert_eq!(events.lock().unwrap()[1], r#"Info { id: 7, text: "Attempting face detection" }"#);
    }

    #[test]
    fn cancel_or_a_dropped_worker_fails_the_prompt() {
        use pam_client::ConversationHandler as _;
        let (tx, rx) = mpsc::channel();
        let mut c = conv(1, rx, Default::default());
        tx.send((1, Answer::Cancel)).unwrap();
        assert!(c.prompt_echo_off(c"Password: ").is_err());
        assert!(c.cancelled);
        let (tx, rx) = mpsc::channel::<(TxnId, Answer)>();
        let mut c = conv(2, rx, Default::default());
        drop(tx);
        assert!(c.prompt_echo_off(c"Password: ").is_err(), "no UI: the prompt fails instead of hanging");
    }

    /// A fake transaction: prompts once, succeeds for "right".
    fn fake(mut c: Conversation) -> AuthOutcome {
        use pam_client::ConversationHandler as _;
        c.text_info(c"hello");
        match c.prompt_echo_off(c"Password: ") {
            Ok(pw) if pw.as_bytes() == b"right" => AuthOutcome::Ok,
            _ => AuthOutcome::Denied,
        }
    }

    #[test]
    fn worker_runs_transactions_and_ends_when_dropped() {
        let (etx, erx) = mpsc::channel();
        let w = spawn_with("me".into(), move |e| drop(etx.send(e)), fake).unwrap();
        let next = || erx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(w.start(1));
        assert!(matches!(next(), AuthEvent::Info { id: 1, .. }));
        assert!(matches!(next(), AuthEvent::Prompt { id: 1 }));
        w.answer(1, Zeroizing::new("wrong".into()));
        assert!(matches!(next(), AuthEvent::Done { id: 1, outcome: AuthOutcome::Denied }));
        // an answer that arrives after its transaction ended is never used by the next one
        w.answer(1, Zeroizing::new("right".into()));
        assert!(w.start(2));
        assert!(matches!(next(), AuthEvent::Info { id: 2, .. }));
        assert!(matches!(next(), AuthEvent::Prompt { id: 2 }));
        w.answer(2, Zeroizing::new("right".into()));
        assert!(matches!(next(), AuthEvent::Done { id: 2, outcome: AuthOutcome::Ok }));
        // blocked in a prompt, then the UI goes away: the transaction ends and the thread exits
        assert!(w.start(3));
        assert!(matches!(next(), AuthEvent::Info { id: 3, .. }));
        assert!(matches!(next(), AuthEvent::Prompt { id: 3 }));
        drop(w);
        assert!(matches!(next(), AuthEvent::Done { id: 3, outcome: AuthOutcome::Denied }));
        assert!(erx.recv_timeout(Duration::from_secs(5)).is_err(), "worker thread ended (reply dropped)");
    }

    #[cfg(feature = "test-auth")]
    #[test]
    fn test_auth_compares_against_env() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }
}
