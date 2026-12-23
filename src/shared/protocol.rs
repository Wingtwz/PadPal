//! Stable arguments and identifiers used by the installer, service and agent.
pub const LAUNCH_AGENT: &str = "--launch-agent";
pub const SESSION_AGENT: &str = "--session-agent";
pub const PRELOGIN_AGENT: &str = "--prelogin-agent";
pub const AGENT_EXE: &str = "PadPal-Agent.exe";

pub fn valid_nonce(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

// Both processes use the launch nonce to identify the same stop event.
pub fn stop_event_name(nonce: &str) -> Vec<u16> {
    format!(r"Global\PadPal.AgentStop-{nonce}")
        .encode_utf16()
        .chain([0])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launch_identifier_is_exactly_32_hex_digits() {
        let id = "0123456789abcdef0123456789ABCDEF";
        assert!(valid_nonce(id));
        assert!(!valid_nonce(&id[1..]));
        assert!(!valid_nonce(&format!("{id}0")));
        assert!(!valid_nonce(&id.replace('a', "g")));
    }

    #[test]
    fn stop_event_includes_the_launch_nonce() {
        let id = "0123456789abcdef0123456789ABCDEF";
        let expected = "Global\\PadPal.AgentStop-0123456789abcdef0123456789ABCDEF\0";
        assert_eq!(
            stop_event_name(id),
            expected.encode_utf16().collect::<Vec<_>>()
        );
    }
}
