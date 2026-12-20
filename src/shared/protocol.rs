//! Stable arguments and identifiers used by the installer, service and agent.
pub const LAUNCH_AGENT: &str = "--launch-agent";
pub const SESSION_AGENT: &str = "--session-agent";
pub const AGENT_EXE: &str = "desktop-controller-agent.exe";

pub fn valid_nonce(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

// Keep the original kernel object name across upgrades.
pub fn stop_event_name(nonce: &str) -> Vec<u16> {
    format!(r"Global\DesktopControllerAdminProbe-{nonce}")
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
    fn stop_event_preserves_the_installed_protocol() {
        let id = "0123456789abcdef0123456789ABCDEF";
        let expected = "Global\\DesktopControllerAdminProbe-0123456789abcdef0123456789ABCDEF\0";
        assert_eq!(
            stop_event_name(id),
            expected.encode_utf16().collect::<Vec<_>>()
        );
    }
}
