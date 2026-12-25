//! The one shell setting the lock screen honours: `reduceMotion` (`shell.json`, see
//! `ashd-shell-core/src/config.rs`), with the shell's own precedence: `ASHD_REDUCE_MOTION` if
//! it is set, else the last of the files that says something.
//!
//! For the coordinator: [`flag`] reads the one boolean without a JSON dependency, because
//! adding one changes the shared `Cargo.lock`. A `reduce_motion()` next to
//! `ashd_tokens::dock_pins::config_paths` would replace this file.

pub fn reduce_motion() -> bool {
    match std::env::var("ASHD_REDUCE_MOTION") {
        Ok(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        Err(_) => ashd_tokens::dock_pins::config_paths()
            .iter()
            .filter_map(|p| flag(&std::fs::read_to_string(p).ok()?, "reduceMotion"))
            .next_back()
            .unwrap_or(false),
    }
}

/// The boolean `key` of the outermost object of a JSON text; `None` when it is not there or
/// something else.
fn flag(json: &str, key: &str) -> Option<bool> {
    let mut found = None;
    let mut depth = 0u32;
    let mut rest = json;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            '"' => {
                let mut escaped = false;
                let end = rest.find(|c| {
                    let closes = c == '"' && !escaped;
                    escaped = c == '\\' && !escaped;
                    closes
                })?;
                let string = &rest[..end];
                rest = &rest[end + 1..];
                if depth == 1
                    && string == key
                    && let Some(value) = rest.trim_start().strip_prefix(':').map(str::trim_start)
                {
                    found = if value.starts_with("true") {
                        Some(true)
                    } else if value.starts_with("false") {
                        Some(false)
                    } else {
                        None
                    };
                }
            }
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_flag_of_the_outermost_object() {
        let f = |s| flag(s, "reduceMotion");
        assert_eq!(f(r#"{"dock":["kitty"],"apps":{"terminal":"kitty"},"reduceMotion" : true}"#), Some(true));
        assert_eq!(f(r#"{ "reduceMotion":false }"#), Some(false));
        assert_eq!(f(r#"{"apps":{"reduceMotion":true}}"#), None, "somebody else's");
        assert_eq!(f(r#"{"note":"\"reduceMotion\": true","dock":["reduceMotion"]}"#), None, "only words");
        assert_eq!(f(r#"{"reduceMotion":null}"#), None);
        assert_eq!(f(r#"{"reduceMotion"#), None);
        assert_eq!(f(""), None);
    }
}
