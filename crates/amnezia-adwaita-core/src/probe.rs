use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::tunnel::{KERNEL_MODULE, check_iface, run_with_timeout};

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

pub const DNS_PRESETS: &[(&str, &str, &str)] = &[
    ("Cloudflare", "1.1.1.1", "1.0.0.1"),
    ("Quad9", "9.9.9.9", "149.112.112.112"),
    ("Google", "8.8.8.8", "8.8.4.4"),
    ("AdGuard", "94.140.14.14", "94.140.15.15"),
    ("From tunnel (VPN)", "10.8.0.1", ""),
];

fn dns_provider_name(ip: &str) -> Option<&'static str> {
    match ip {
        "1.1.1.1" | "1.0.0.1" => Some("Cloudflare"),
        "9.9.9.9" | "149.112.112.112" => Some("Quad9"),
        "8.8.8.8" | "8.8.4.4" => Some("Google"),
        "94.140.14.14" | "94.140.15.15" => Some("AdGuard"),
        _ => None,
    }
}

pub(crate) fn parse_handshake_age(stdout: &str, now_unix_secs: u64) -> Option<u64> {
    let last = stdout.split_whitespace().last()?;
    let ts: u64 = last.parse().ok()?;
    if ts == 0 {
        None
    } else {
        Some(now_unix_secs.saturating_sub(ts))
    }
}

pub fn handshake_age(iface: &str) -> Option<u64> {
    check_iface(iface).ok()?;
    let out = run_with_timeout("awg", &["show", iface, "latest-handshakes"], None, PROBE_TIMEOUT)
        .ok()?;
    if out.timed_out || out.code != Some(0) {
        return None;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    parse_handshake_age(&out.stdout, now)
}

pub(crate) fn parse_resolvectl_dns(stdout: &str) -> Option<String> {
    let (_, rhs) = stdout.trim().split_once(':')?;
    let primary = rhs.split_whitespace().next()?;
    if let Some(provider) = dns_provider_name(primary) {
        Some(format!("{primary} ({provider})"))
    } else {
        Some(primary.to_string())
    }
}

pub fn resolvectl_dns(iface: &str) -> Option<String> {
    check_iface(iface).ok()?;
    let out = run_with_timeout("resolvectl", &["dns", iface], None, PROBE_TIMEOUT).ok()?;
    if out.timed_out || out.code != Some(0) {
        return None;
    }
    parse_resolvectl_dns(&out.stdout)
}

pub(crate) fn parse_version_line(stdout: &str, stderr: &str) -> String {
    let text = if !stdout.trim().is_empty() {
        stdout
    } else {
        stderr
    };
    text.trim()
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map_or_else(|| "not found".to_string(), ToString::to_string)
}

pub fn binary_version_line(binary: &str) -> String {
    let Ok(out) = run_with_timeout(binary, &["--version"], None, PROBE_TIMEOUT) else {
        return "not found".to_string();
    };
    if out.timed_out || out.code != Some(0) {
        return "not found".to_string();
    }
    parse_version_line(&out.stdout, &out.stderr)
}

pub fn kernel_module_present() -> bool {
    Path::new(KERNEL_MODULE).exists()
}

pub(crate) fn parse_os_pretty_name(contents: &str) -> Option<String> {
    for raw in contents.lines() {
        let line = raw.trim();
        if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
            let trimmed = val.trim();
            let unquoted = trimmed
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| trimmed.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(trimmed);
            if !unquoted.is_empty() {
                return Some(unquoted.to_string());
            }
        }
    }
    None
}

pub fn os_pretty_name() -> String {
    for path in ["/etc/os-release", "/usr/lib/os-release"] {
        if let Ok(contents) = fs::read_to_string(path)
            && let Some(name) = parse_os_pretty_name(&contents)
        {
            return name;
        }
    }
    "Linux".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_handshake_age() {
        assert_eq!(parse_handshake_age("pubkey\t0\n", 1000), None);
        assert_eq!(parse_handshake_age("pubkey\t950\n", 1000), Some(50));
        assert_eq!(parse_handshake_age("", 1000), None);
        assert_eq!(parse_handshake_age("pubkey\tabc", 1000), None);
    }

    #[test]
    fn test_parse_resolvectl_dns() {
        assert_eq!(
            parse_resolvectl_dns("Link 3 (awg0): 1.1.1.1 1.0.0.1\n"),
            Some("1.1.1.1 (Cloudflare)".to_string())
        );
        assert_eq!(
            parse_resolvectl_dns("Link 3 (awg0): 9.9.9.9\n"),
            Some("9.9.9.9 (Quad9)".to_string())
        );
        assert_eq!(
            parse_resolvectl_dns("Link 3 (awg0): 8.8.8.8 8.8.4.4\n"),
            Some("8.8.8.8 (Google)".to_string())
        );
        assert_eq!(
            parse_resolvectl_dns("Link 3 (awg0): 94.140.14.14\n"),
            Some("94.140.14.14 (AdGuard)".to_string())
        );
        assert_eq!(
            parse_resolvectl_dns("Link 3 (awg0): 10.8.0.1\n"),
            Some("10.8.0.1".to_string())
        );
        assert_eq!(parse_resolvectl_dns("Link 3 (awg0):\n"), None);
        assert_eq!(parse_resolvectl_dns("invalid output"), None);
    }

    #[test]
    fn test_parse_version_line() {
        assert_eq!(
            parse_version_line("amneziawg-tools v3.1.20260812\nsecond line\n", ""),
            "amneziawg-tools v3.1.20260812"
        );
        assert_eq!(
            parse_version_line("", "  amneziawg-go v3.1.0  \n"),
            "amneziawg-go v3.1.0"
        );
        assert_eq!(parse_version_line("   \n", "  "), "not found");
    }

    #[test]
    fn test_parse_os_pretty_name() {
        assert_eq!(
            parse_os_pretty_name("NAME=Fedora\nPRETTY_NAME=\"Fedora Linux 43 (Workstation Edition)\"\n"),
            Some("Fedora Linux 43 (Workstation Edition)".to_string())
        );
        assert_eq!(
            parse_os_pretty_name("PRETTY_NAME='Arch Linux'\n"),
            Some("Arch Linux".to_string())
        );
        assert_eq!(
            parse_os_pretty_name("PRETTY_NAME=CustomOS\n"),
            Some("CustomOS".to_string())
        );
        assert_eq!(parse_os_pretty_name("NAME=Linux\n"), None);
    }
}
