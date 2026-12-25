//! `ashd caffeine on|off|toggle|status [--lid]`: "Stay awake". The shell passes the wish to the
//! login service, which answers a moment later: wait for that answer, so that a script knows
//! whether the machine really stays up.

use std::time::{Duration, Instant};

use anyhow::bail;
use ashd_ipc::{CaffeineOp, IpcError, Request, Response};

use crate::{
    cli::CaffeineArg,
    ui::{EXIT_ERROR, EXIT_NOT_RUNNING, EXIT_OK, friendly_ipc_error, not_running_message},
};

/// The login service is asked with a deadline of 5 s, twice for the lid.
const PATIENCE: Duration = Duration::from_secs(11);

struct State {
    on: bool,
    lid: bool,
    refused: Option<String>,
    answered: u64,
}

fn ask(op: CaffeineOp) -> Result<State, IpcError> {
    match ashd_ipc::request(&Request::Caffeine(op))?.into_result()? {
        Response::Caffeine { on, lid, refused, answered } => Ok(State { on, lid, refused, answered }),
        other => Err(IpcError::Remote(format!("unexpected answer {other:?}"))),
    }
}

fn words(on: bool, lid: bool) -> &'static str {
    match (on, lid) {
        (false, _) => "off",
        (true, false) => "on",
        (true, true) => "on, also with the lid closed",
    }
}

fn go(op: CaffeineOp) -> Result<Option<State>, IpcError> {
    // (the state before the wish: its count is what has to move)
    let before = ask(op)?;
    if op == CaffeineOp::Status {
        return Ok(Some(before));
    }
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        let now = ask(CaffeineOp::Status)?;
        if now.answered != before.answered {
            return Ok(Some(now));
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    Ok(None)
}

pub fn run(op: CaffeineArg, lid: bool, json: bool) -> anyhow::Result<u8> {
    let op = match op {
        CaffeineArg::On => CaffeineOp::On { lid },
        CaffeineArg::Off => CaffeineOp::Off { lid },
        CaffeineArg::Toggle => CaffeineOp::Toggle { lid },
        CaffeineArg::Status => CaffeineOp::Status,
    };
    let now = match go(op) {
        Ok(Some(s)) => s,
        Ok(None) => bail!("the login service did not answer"),
        Err(IpcError::NotRunning(socket)) => {
            eprintln!("ashd: {}", not_running_message(&socket));
            return Ok(EXIT_NOT_RUNNING);
        }
        Err(e) => bail!(friendly_ipc_error(&e)),
    };
    if json {
        println!("{}", serde_json::json!({ "on": now.on, "lid": now.lid, "refused": now.refused }));
    } else {
        println!("{}", words(now.on, now.lid));
    }
    match now.refused {
        // an old refusal is no failure of a question
        Some(why) if op != CaffeineOp::Status => {
            eprintln!("ashd: not granted: {why}");
            Ok(EXIT_ERROR)
        }
        _ => Ok(EXIT_OK),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_in_words() {
        assert_eq!([words(false, false), words(true, false), words(true, true)], ["off", "on", "on, also with the lid closed"]);
    }
}
