//! How many notifications wait in the shell's centre, for the foot row ("3 notifications"). Only
//! the number: `Request::NotificationCount` never carries a text. Asked on a thread of its own,
//! so a shell that hangs or is gone costs the lock screen nothing but the line.

use std::time::Duration;

use ashd_ipc::{Client, IpcError, Request, Response};

/// A note that arrives while the screen is locked shows up this much later at most.
const EVERY: Duration = Duration::from_secs(5);
const TIMEOUT: Duration = Duration::from_secs(1);

/// Start asking; `send` gets the first answer and every change (`None`: the shell does not say).
pub fn spawn(send: impl Fn(Option<u32>) + Send + 'static) {
    let spawned = std::thread::Builder::new().name("ashd-lock-notes".into()).spawn(move || {
        let mut client: Option<Client> = None;
        // what the screen shows before the first answer
        let mut last = None;
        loop {
            let count = ask(&mut client);
            if count != last {
                last = count;
                send(count);
            }
            std::thread::sleep(EVERY);
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("notifications: no worker thread: {e}");
    }
}

fn ask(client: &mut Option<Client>) -> Option<u32> {
    if client.is_none() {
        *client = Client::connect_timeout(ashd_ipc::socket_path(), TIMEOUT).ok();
    }
    count_of(client.as_mut()?.request(&Request::NotificationCount))
}

fn count_of(answer: Result<Response, IpcError>) -> Option<u32> {
    match answer {
        Ok(Response::NotificationCount { count, .. }) => Some(count),
        Ok(other) => {
            tracing::debug!("notifications: {other:?}");
            None
        }
        Err(e) => {
            tracing::debug!("notifications: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_or_nothing() {
        assert_eq!(count_of(Ok(Response::NotificationCount { count: 3, dnd: true })), Some(3));
        assert_eq!(count_of(Ok(Response::error("no panel handles it"))), None, "an older shell");
        assert_eq!(count_of(Err(IpcError::Closed)), None);
    }
}
