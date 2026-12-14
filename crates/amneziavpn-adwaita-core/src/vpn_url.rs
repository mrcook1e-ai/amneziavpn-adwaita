use std::collections::{HashMap, HashSet};
use std::fmt::Write as FmtWrite;
use std::io::Read;
use std::io::Write as IoWrite;
use std::net::IpAddr;
use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use ipnet::IpNet;
use regex::{Captures, NoExpand, Regex};
use serde_json::Value;
use thiserror::Error;

use crate::profile::{AwgVersion, BuildResult, HeaderVal, Profile, SplitMode};

pub const CONF_DIR: &str = "/etc/amnezia/amneziawg";
pub const BYPASS_TABLE: u32 = 51821;
pub const BYPASS_PRIORITY: u32 = 50;

#[derive(Debug, Error)]
pub enum ConfigDecodeError {
    #[error("{0}")]
    Invalid(String),
}

// ===== compiled regexes =====

fn re_empty_optional() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?m)^[ \t]*(?:I[1-5]|Jc|Jmin|Jmax|S[1-4]|H[1-4]|HeaderProtectionKey|ContentPaddingAddition|RekeyAfterTime|RekeyTimeout|RejectAfterTime|KeepaliveTimeout|MaxHandshakeAttempts|RandomTrailers|DisableCookies)[ \t]*=[ \t]*$",
        )
        .expect("valid regex")
    })
}

fn re_address_line() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?mi)^[ \t]*Address[ \t]*=[ \t]*([^\r\n]+)$").expect("valid regex"))
}

fn re_allowed_line() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?mi)^([ \t]*AllowedIPs[ \t]*=[ \t]*)([^\r\n]+)$").expect("valid regex")
    })
}

fn re_unsupported_awg_quick() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?mi)^[ \t]*(?:J1|J2|J3|ITime)[ \t]*=[^\n]*\n?").expect("valid regex")
    })
}

fn re_multi_blank() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\n{3,}").expect("valid regex"))
}

fn re_dns() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^[ \t]*DNS[ \t]*=[^\n]*").expect("valid regex"))
}

fn re_mtu() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^[ \t]*MTU[ \t]*=[^\n]*").expect("valid regex"))
}

fn re_keepalive() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?m)^[ \t]*PersistentKeepalive[ \t]*=[^\n]*").expect("valid regex")
    })
}

fn re_allowed() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^[ \t]*AllowedIPs[ \t]*=[^\n]*").expect("valid regex"))
}

fn re_postup() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^[ \t]*PostUp[ \t]*=[^\n]*").expect("valid regex"))
}

fn re_postdown() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^[ \t]*PostDown[ \t]*=[^\n]*").expect("valid regex"))
}

fn re_table() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^[ \t]*Table[ \t]*=[^\n]*").expect("valid regex"))
}

fn re_obf_key(key: &str) -> &'static Regex {
    static JC: OnceLock<Regex> = OnceLock::new();
    static JMIN: OnceLock<Regex> = OnceLock::new();
    static JMAX: OnceLock<Regex> = OnceLock::new();
    static S1: OnceLock<Regex> = OnceLock::new();
    static S2: OnceLock<Regex> = OnceLock::new();
    static H1: OnceLock<Regex> = OnceLock::new();
    static H2: OnceLock<Regex> = OnceLock::new();
    static H3: OnceLock<Regex> = OnceLock::new();
    static H4: OnceLock<Regex> = OnceLock::new();

    match key {
        "Jc" => JC.get_or_init(|| Regex::new(r"(?m)^[ \t]*Jc[ \t]*=[^\n]*").expect("valid regex")),
        "Jmin" => {
            JMIN.get_or_init(|| Regex::new(r"(?m)^[ \t]*Jmin[ \t]*=[^\n]*").expect("valid regex"))
        }
        "Jmax" => {
            JMAX.get_or_init(|| Regex::new(r"(?m)^[ \t]*Jmax[ \t]*=[^\n]*").expect("valid regex"))
        }
        "S1" => S1.get_or_init(|| Regex::new(r"(?m)^[ \t]*S1[ \t]*=[^\n]*").expect("valid regex")),
        "S2" => S2.get_or_init(|| Regex::new(r"(?m)^[ \t]*S2[ \t]*=[^\n]*").expect("valid regex")),
        "H1" => H1.get_or_init(|| Regex::new(r"(?m)^[ \t]*H1[ \t]*=[^\n]*").expect("valid regex")),
        "H2" => H2.get_or_init(|| Regex::new(r"(?m)^[ \t]*H2[ \t]*=[^\n]*").expect("valid regex")),
        "H3" => H3.get_or_init(|| Regex::new(r"(?m)^[ \t]*H3[ \t]*=[^\n]*").expect("valid regex")),
        "H4" => H4.get_or_init(|| Regex::new(r"(?m)^[ \t]*H4[ \t]*=[^\n]*").expect("valid regex")),
        _ => unreachable!("unexpected obfuscation key: {key}"),
    }
}

// ===== conf sanitization & detection =====

fn conf_has_ipv6_address(conf: &str) -> bool {
    for cap in re_address_line().captures_iter(conf) {
        if let Some(m) = cap.get(1) {
            for part in m.as_str().split(',') {
                let token = part.trim().split('/').next().unwrap_or("");
                if token.contains(':') {
                    return true;
                }
            }
        }
    }
    false
}

fn drop_ipv6_default_allowed(conf: &str) -> String {
    if conf_has_ipv6_address(conf) {
        return conf.to_string();
    }

    re_allowed_line()
        .replace_all(conf, |caps: &Captures<'_>| {
            let prefix = caps.get(1).map_or("", |m| m.as_str());
            let list = caps.get(2).map_or("", |m| m.as_str());
            let kept: Vec<&str> = list
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty() && *item != "::/0")
                .collect();
            if kept.is_empty() {
                caps.get(0).map_or("", |m| m.as_str()).to_string()
            } else {
                format!("{prefix}{}", kept.join(", "))
            }
        })
        .into_owned()
}

pub fn sanitize_conf(conf: &str) -> String {
    let normalized = conf.replace("\r\n", "\n");
    let cleaned = re_empty_optional().replace_all(&normalized, "");
    let cleaned = drop_ipv6_default_allowed(&cleaned);
    let cleaned = re_unsupported_awg_quick().replace_all(&cleaned, "");
    let cleaned = re_multi_blank().replace_all(&cleaned, "\n\n");
    format!("{}\n", cleaned.trim())
}

const V3_VALUE_KEYS: &[&str] = &[
    "headerprotectionkey",
    "contentpaddingaddition",
    "rekeyaftertime",
    "rekeytimeout",
    "rejectaftertime",
    "keepalivetimeout",
    "maxhandshakeattempts",
];

const V3_FLAG_KEYS: &[&str] = &["randomtrailers", "disablecookies"];

pub fn detect_awg_version(conf: &str) -> AwgVersion {
    // Single-pass, zero-allocation scan over [Interface] keys mirroring
    // official client 5.x marker precedence (3.1 > 2.0 > 1.5 > 1.0).
    let mut in_interface = false;
    let mut has_v2 = false;
    let mut has_v1_5 = false;

    for raw in conf.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            in_interface = &line[1..line.len() - 1] == "Interface";
            continue;
        }
        if !in_interface {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if val.is_empty() {
            continue;
        }

        if V3_VALUE_KEYS.iter().any(|vk| key.eq_ignore_ascii_case(vk)) {
            return AwgVersion::V3_1;
        }
        if V3_FLAG_KEYS.iter().any(|fk| key.eq_ignore_ascii_case(fk))
            && val.eq_ignore_ascii_case("on")
        {
            return AwgVersion::V3_1;
        }
        if !has_v2
            && (key.eq_ignore_ascii_case("s3")
                || key.eq_ignore_ascii_case("s4")
                || ((key.eq_ignore_ascii_case("h1")
                    || key.eq_ignore_ascii_case("h2")
                    || key.eq_ignore_ascii_case("h3")
                    || key.eq_ignore_ascii_case("h4"))
                    && val.contains('-')))
        {
            has_v2 = true;
        } else if !has_v1_5
            && (key.eq_ignore_ascii_case("i1")
                || key.eq_ignore_ascii_case("i2")
                || key.eq_ignore_ascii_case("i3")
                || key.eq_ignore_ascii_case("i4")
                || key.eq_ignore_ascii_case("i5"))
        {
            has_v1_5 = true;
        }
    }

    if has_v2 {
        AwgVersion::V2
    } else if has_v1_5 {
        AwgVersion::V1_5
    } else {
        AwgVersion::V1_0
    }
}

pub fn awg_version_label(conf: &str) -> &'static str {
    detect_awg_version(conf).label()
}

// ===== decode / encode =====

fn decode_native_conf(conf: &str) -> Result<Profile, ConfigDecodeError> {
    let conf = sanitize_conf(conf);
    let fields = parse_conf_fields(&conf);
    let endpoint = fields
        .get("Peer.Endpoint")
        .map(String::as_str)
        .unwrap_or("");
    let (host, port_str) = endpoint
        .rsplit_once(':')
        .ok_or_else(|| ConfigDecodeError::Invalid("native configuration has no valid Peer.Endpoint".into()))?;
    if host.is_empty() || port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ConfigDecodeError::Invalid(
            "native configuration has no valid Peer.Endpoint".into(),
        ));
    }
    let port: u16 = port_str.parse().map_err(|_| {
        ConfigDecodeError::Invalid("native configuration has no valid Peer.Endpoint".into())
    })?;

    let clean_host = host
        .strip_prefix('[')
        .unwrap_or(host);
    let clean_host = clean_host
        .strip_suffix(']')
        .unwrap_or(clean_host)
        .to_string();

    let dns_parts: Vec<String> = fields
        .get("Interface.DNS")
        .map(|s| s.split(',').map(|v| v.trim().to_string()).collect())
        .unwrap_or_default();
    let dns0 = dns_parts.first().cloned().unwrap_or_default();
    let dns1 = dns_parts.get(1).cloned().unwrap_or_default();

    Ok(Profile {
        name: clean_host.clone(),
        host: clean_host,
        port,
        dns: [dns0, dns1],
        conf,
        ..Default::default()
    })
}

fn find_awg_container(root: &Value) -> Option<&Value> {
    let containers = root.get("containers")?.as_array()?;

    let non_empty = |v: &Value| -> bool {
        match v {
            Value::Object(m) => !m.is_empty(),
            Value::Null => false,
            _ => true,
        }
    };

    for c in containers {
        if let Some(awg) = c.get("awg").filter(|v| non_empty(v)) {
            return Some(awg);
        }
        if let Some(awg2) = c.get("awg2").filter(|v| non_empty(v)) {
            return Some(awg2);
        }
        if matches!(
            c.get("container").and_then(Value::as_str),
            Some("amnezia-awg" | "amnezia-awg2")
        ) {
            for k in ["awg", "awg2", "amnezia-awg", "amnezia-awg2"] {
                if let Some(found) = c.get(k).filter(|v| non_empty(v)) {
                    return Some(found);
                }
            }
        }
    }

    if let Some(first) = containers.first() {
        for key in ["awg", "awg2", "wireguard", "openvpn"] {
            if let Some(found) = first.get(key).filter(|v| non_empty(v)) {
                return Some(found);
            }
        }
        if let Some(obj) = first.as_object()
            && obj.len() > 1
        {
            for (k, v) in obj {
                if k != "container" && v.is_object() {
                    return Some(v);
                }
            }
        }
    }

    None
}

fn parse_port(val: Option<&Value>) -> Option<u16> {
    let val = val?;
    if let Some(n) = val.as_u64() {
        return u16::try_from(n).ok();
    }
    if let Some(s) = val.as_str() {
        return s.trim().parse::<u16>().ok();
    }
    None
}

pub fn decode(input: &str) -> Result<Profile, ConfigDecodeError> {
    if !input.starts_with("vpn://") {
        return decode_native_conf(input);
    }

    let payload = input.strip_prefix("vpn://").unwrap_or("").trim_end_matches('=');
    let raw = URL_SAFE_NO_PAD
        .decode(payload)
        .map_err(|e| ConfigDecodeError::Invalid(format!("invalid base64 payload: {e}")))?;

    if raw.len() < 4 {
        return Err(ConfigDecodeError::Invalid(
            "invalid Amnezia VPN URL: truncated header".into(),
        ));
    }

    let mut decoder = ZlibDecoder::new(&raw[4..]);
    let mut decompressed = Vec::new();
    decoder
        .read_to_end(&mut decompressed)
        .map_err(|e| ConfigDecodeError::Invalid(format!("zlib decompression failed: {e}")))?;

    let root: Value = serde_json::from_slice(&decompressed)
        .map_err(|e| ConfigDecodeError::Invalid(format!("invalid JSON payload: {e}")))?;

    let awg = find_awg_container(&root).ok_or_else(|| {
        ConfigDecodeError::Invalid("Invalid Amnezia VPN URL: missing AWG container configuration".into())
    })?;

    let last_val = match awg.get("last_config") {
        Some(Value::String(s)) => serde_json::from_str::<Value>(s)
            .map_err(|e| ConfigDecodeError::Invalid(format!("invalid last_config JSON: {e}")))?,
        Some(v) => v.clone(),
        None => Value::Object(serde_json::Map::new()),
    };

    let config_str = last_val
        .get("config")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            ConfigDecodeError::Invalid("Invalid Amnezia VPN URL: missing last_config.config".into())
        })?;

    let description = root
        .get("description")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let host_name = root
        .get("hostName")
        .and_then(Value::as_str)
        .unwrap_or("");
    let name = description
        .or_else(|| (!host_name.is_empty()).then_some(host_name))
        .unwrap_or("amnezia")
        .to_string();

    let port = parse_port(last_val.get("port"))
        .or_else(|| parse_port(awg.get("port")))
        .unwrap_or(51820);

    let dns1 = root
        .get("dns1")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("1.1.1.1")
        .to_string();
    let dns2 = root
        .get("dns2")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();

    Ok(Profile {
        name,
        host: host_name.to_string(),
        port,
        dns: [dns1, dns2],
        conf: sanitize_conf(config_str),
        raw: root,
        ..Default::default()
    })
}

pub fn encode(root: &Value) -> Result<String, ConfigDecodeError> {
    let body = serde_json::to_vec(root)
        .map_err(|e| ConfigDecodeError::Invalid(format!("JSON serialization failed: {e}")))?;
    let len = u32::try_from(body.len())
        .map_err(|_| ConfigDecodeError::Invalid("payload too large to encode".into()))?;

    let mut out = Vec::from(len.to_be_bytes());
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(&body)
        .map_err(|e| ConfigDecodeError::Invalid(format!("zlib compression failed: {e}")))?;
    let compressed = encoder
        .finish()
        .map_err(|e| ConfigDecodeError::Invalid(format!("zlib compression failed: {e}")))?;
    out.extend_from_slice(&compressed);

    Ok(format!("vpn://{}", URL_SAFE_NO_PAD.encode(&out)))
}

// ===== conf transformations =====

fn set_section_field(conf: &str, pattern: &Regex, section: &str, line: &str) -> String {
    if pattern.is_match(conf) {
        return pattern.replace(conf, NoExpand(line)).into_owned();
    }
    let replacement = format!("{section}\n{line}");
    conf.replacen(section, &replacement, 1)
}

fn set_iface_field(conf: &str, pattern: &Regex, line: &str) -> String {
    set_section_field(conf, pattern, "[Interface]", line)
}

fn set_peer_field(conf: &str, pattern: &Regex, line: &str) -> String {
    set_section_field(conf, pattern, "[Peer]", line)
}

fn set_allowed_ips(conf: &str, cidrs: &[String], chunk: usize) -> String {
    let stripped = re_allowed().replace_all(conf, "");
    let lines: Vec<String> = cidrs
        .chunks(chunk)
        .map(|c| format!("AllowedIPs = {}", c.join(", ")))
        .collect();
    let block = lines.join("\n");
    stripped.replacen("[Peer]", &format!("[Peer]\n{block}"), 1)
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@%+=:,./-_".contains(&b))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn partition_cidrs(cidrs: &[String]) -> (Vec<&str>, Vec<&str>) {
    let mut v4 = Vec::with_capacity(cidrs.len());
    let mut v6 = Vec::new();
    for cidr in cidrs {
        // Fast path: IPv4 CIDRs never contain ':', avoiding IpNet parsing for 99%+ of entries.
        if cidr.contains(':') && matches!(cidr.parse::<IpNet>(), Ok(IpNet::V6(_))) {
            v6.push(cidr.as_str());
        } else {
            v4.push(cidr.as_str());
        }
    }
    (v4, v6)
}

fn append_bypass_table_batch(out: &mut String, ver: &str, routes: &[&str]) {
    if routes.is_empty() {
        return;
    }
    let def_var = if ver == "6" { "DEF6" } else { "DEF4" };
    out.reserve(routes.len() * 48 + 320);
    let _ = writeln!(
        out,
        "{def_var}=$(ip -{ver} route show default table main 2>/dev/null | awk 'NR==1{{for(i=2;i<=NF;i++){{if($i==\"via\"||$i==\"dev\"){{printf \"%s %s \",$i,$(i+1); i++}}}}}}')"
    );
    let _ = writeln!(out, "while ip -{ver} rule del priority {BYPASS_PRIORITY} 2>/dev/null; do :; done");
    let _ = writeln!(out, "ip -{ver} route flush table {BYPASS_TABLE} 2>/dev/null || true");
    let _ = writeln!(out, "if [ -n \"${def_var}\" ]; then");
    // Every CIDR is validated via IpNet in parse_iplist (only hex/digits/./:/), so
    // unquoted AMZEOF expansion of ${def_var} is safe and avoids extra subshells.
    let _ = writeln!(
        out,
        "  ip -{ver} -force -batch - 2>&1 << AMZEOF | head -n 20 | logger -t amneziavpn-adwaita"
    );
    for c in routes {
        let _ = writeln!(out, "route replace {c} ${{{def_var}}}table {BYPASS_TABLE}");
    }
    out.push_str("AMZEOF\n");
    let _ = writeln!(
        out,
        "  ip -{ver} rule add from all lookup {BYPASS_TABLE} priority {BYPASS_PRIORITY} 2>&1 | logger -t amneziavpn-adwaita || true"
    );
    out.push_str("fi\n");
}

fn build_blacklist_scripts(cidrs: &[String]) -> (String, String) {
    let (v4, v6) = partition_cidrs(cidrs);

    let est = cidrs.len() * 48 + 512;
    let mut postup = String::with_capacity(est);
    postup.push_str(
        "#!/bin/bash\n# amneziavpn-adwaita blacklist: route listed CIDRs direct via dedicated table (O(log N))\n",
    );
    append_bypass_table_batch(&mut postup, "4", &v4);
    append_bypass_table_batch(&mut postup, "6", &v6);

    // O(1) teardown: deleting one rule + flushing the dedicated table takes <5ms even for 50k CIDRs.
    let postdown = format!(
        "#!/bin/bash\n\
# amneziavpn-adwaita blacklist: remove direct-routing table & rule\n\
while ip -4 rule del priority {BYPASS_PRIORITY} 2>/dev/null; do :; done\n\
ip -4 route flush table {BYPASS_TABLE} 2>/dev/null || true\n\
while ip -6 rule del priority {BYPASS_PRIORITY} 2>/dev/null; do :; done\n\
ip -6 route flush table {BYPASS_TABLE} 2>/dev/null || true\n"
    );

    (postup, postdown)
}

fn build_killswitch_scripts(iface: &str, server_host: &str, port: u16) -> (String, String) {
    let chain = "AMZ_KILLSWITCH";
    let (v4_endpoint, v6_endpoint) = match server_host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) if port > 0 => (
            format!("  iptables -A {chain} -d {ip}/32 -p udp --dport {port} -j ACCEPT\n"),
            String::new(),
        ),
        Ok(IpAddr::V6(ip)) if port > 0 => (
            String::new(),
            format!("  ip6tables -A {chain} -d {ip}/128 -p udp --dport {port} -j ACCEPT\n"),
        ),
        _ => (String::new(), String::new()),
    };

    let base = format!(
        "#!/bin/bash\n\
# amneziavpn-adwaita kill switch — block non-VPN outbound traffic while {iface} is up\n\
set -u\n\
if command -v iptables >/dev/null 2>&1; then\n\
  iptables -N {chain} 2>/dev/null || true\n\
  iptables -F {chain}\n\
  iptables -A {chain} -o lo -j ACCEPT\n\
  iptables -A {chain} -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT\n\
  iptables -A {chain} -o {iface} -j ACCEPT\n\
  # allow encrypted WireGuard/AWG outer packets (fwmark set by awg-quick) and server endpoint\n\
  iptables -A {chain} -m mark ! --mark 0 -j ACCEPT\n\
{v4_endpoint}\
  # allow local networks (RFC1918), link-local, multicast, and ICMP\n\
  iptables -A {chain} -d 10.0.0.0/8 -j ACCEPT\n\
  iptables -A {chain} -d 172.16.0.0/12 -j ACCEPT\n\
  iptables -A {chain} -d 192.168.0.0/16 -j ACCEPT\n\
  iptables -A {chain} -d 169.254.0.0/16 -j ACCEPT\n\
  iptables -A {chain} -d 224.0.0.0/4 -j ACCEPT\n\
  iptables -A {chain} -p icmp -j ACCEPT\n\
  iptables -A {chain} -j DROP\n\
  iptables -C OUTPUT -j {chain} 2>/dev/null || iptables -A OUTPUT -j {chain}\n\
fi\n\
if command -v ip6tables >/dev/null 2>&1; then\n\
  ip6tables -N {chain} 2>/dev/null || true\n\
  ip6tables -F {chain}\n\
  ip6tables -A {chain} -o lo -j ACCEPT\n\
  ip6tables -A {chain} -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT\n\
  ip6tables -A {chain} -o {iface} -j ACCEPT\n\
  ip6tables -A {chain} -m mark ! --mark 0 -j ACCEPT\n\
{v6_endpoint}\
  # allow IPv6 ULA, link-local, multicast, and ICMPv6\n\
  ip6tables -A {chain} -d fc00::/7 -j ACCEPT\n\
  ip6tables -A {chain} -d fe80::/10 -j ACCEPT\n\
  ip6tables -A {chain} -d ff00::/8 -j ACCEPT\n\
  ip6tables -A {chain} -p ipv6-icmp -j ACCEPT\n\
  ip6tables -A {chain} -j DROP\n\
  ip6tables -C OUTPUT -j {chain} 2>/dev/null || ip6tables -A OUTPUT -j {chain}\n\
fi\n"
    );
    let teardown = format!(
        "#!/bin/bash\n\
# amneziavpn-adwaita kill switch — remove the OUTPUT hook and flush the chain\n\
set -u\n\
for BIN in iptables ip6tables; do\n\
  command -v \"$BIN\" >/dev/null 2>&1 || continue\n\
  while $BIN -D OUTPUT -j {chain} 2>/dev/null; do :; done\n\
  $BIN -F {chain} 2>/dev/null || true\n\
  $BIN -X {chain} 2>/dev/null || true\n\
done\n"
    );
    (base, teardown)
}

fn build_whitelist_scripts(
    cidrs: &[String],
    server_host: &str,
    iface: &str,
    dns_servers: &[&str],
) -> (String, String) {
    let (v4, v6) = partition_cidrs(cidrs);

    let (bypass_add, bypass_del) = match server_host.parse::<IpAddr>() {
        Ok(addr) => {
            let (ver, pfx) = if addr.is_ipv6() { ("6", "128") } else { ("4", "32") };
            (
                format!(
                    "DEF=$(ip -{ver} route show default table main 2>/dev/null | awk 'NR==1{{for(i=2;i<=NF;i++){{if($i==\"via\"||$i==\"dev\"){{printf \"%s %s \",$i,$(i+1); i++}}}}}}')\n\
[ -n \"$DEF\" ] && ip -{ver} route replace {server_host}/{pfx} $DEF 2>&1 | logger -t amneziavpn-adwaita || true\n"
                ),
                format!("ip -{ver} route del {server_host}/{pfx} 2>/dev/null || true\n"),
            )
        }
        Err(_) => {
            let clean_host = shell_quote(server_host);
            (
                format!(
                    "SRV=$(getent hosts {clean_host} 2>/dev/null | awk '{{print $1; exit}}')\n\
if [ -n \"$SRV\" ]; then\n\
  case \"$SRV\" in\n\
    *:*) _PFX=128 _AF=6 ;;\n\
    *)   _PFX=32  _AF=4 ;;\n\
  esac\n\
  DEF=$(ip -$_AF route show default table main 2>/dev/null | awk 'NR==1{{for(i=2;i<=NF;i++){{if($i==\"via\"||$i==\"dev\"){{printf \"%s %s \",$i,$(i+1); i++}}}}}}')\n\
  [ -n \"$DEF\" ] && ip -$_AF route replace \"$SRV/$_PFX\" $DEF 2>&1 | logger -t amneziavpn-adwaita || true\n\
fi\n"
                ),
                format!(
                    "SRV=$(getent hosts {clean_host} 2>/dev/null | awk '{{print $1; exit}}')\n\
if [ -n \"$SRV\" ]; then\n\
  case \"$SRV\" in\n\
    *:*) _PFX=128 _AF=6 ;;\n\
    *)   _PFX=32  _AF=4 ;;\n\
  esac\n\
  ip -$_AF route del \"$SRV/$_PFX\" 2>/dev/null || true\n\
fi\n"
                ),
            )
        }
    };

    let append_batch = |out: &mut String, ver: &str, routes: &[&str]| {
        if routes.is_empty() {
            return;
        }
        out.reserve(routes.len() * (30 + iface.len()) + 96);
        let _ = writeln!(
            out,
            "ip -{ver} -force -batch - 2>&1 << 'AMZEOF' | head -n 20 | logger -t amneziavpn-adwaita"
        );
        for c in routes {
            let _ = writeln!(out, "route replace {c} dev {iface}");
        }
        out.push_str("AMZEOF\n");
    };

    let (dns_up, dns_down) = if dns_servers.is_empty() {
        (String::new(), String::new())
    } else {
        let dns_str: String = dns_servers
            .iter()
            .map(|s| shell_quote(s))
            .collect::<Vec<_>>()
            .join(" ");
        (
            format!(
                "if command -v resolvectl >/dev/null 2>&1; then\n\
  resolvectl dns {iface} {dns_str} 2>&1 | logger -t amneziavpn-adwaita || true\n\
  resolvectl domain {iface} '~.' 2>&1 | logger -t amneziavpn-adwaita || true\n\
fi\n"
            ),
            format!(
                "command -v resolvectl >/dev/null 2>&1 && resolvectl revert {iface} 2>/dev/null || true\n"
            ),
        )
    };

    let est = cidrs.len() * (30 + iface.len()) + bypass_add.len() + dns_up.len() + 192;
    let mut postup = String::with_capacity(est);
    postup.push_str("#!/bin/bash\n# amneziavpn-adwaita whitelist: route listed CIDRs through VPN\n");
    postup.push_str(&bypass_add);
    postup.push_str(&dns_up);
    append_batch(&mut postup, "4", &v4);
    append_batch(&mut postup, "6", &v6);

    // Kernel automatically drops dev <iface> routes when awg-quick deletes the link;
    // flush only if the link still exists, avoiding 10k failing `route del` calls.
    let mut postdown = String::with_capacity(bypass_del.len() + dns_down.len() + 256);
    postdown.push_str("#!/bin/bash\n# amneziavpn-adwaita whitelist: remove VPN routes\n");
    postdown.push_str(&bypass_del);
    let _ = writeln!(
        postdown,
        "if [ -d /sys/class/net/{iface} ]; then\n\
  ip -4 route flush dev {iface} 2>/dev/null || true\n\
  ip -6 route flush dev {iface} 2>/dev/null || true\n\
fi"
    );
    postdown.push_str(&dns_down);

    (postup, postdown)
}

fn normalize_cidr_entry(entry: &str) -> Option<String> {
    if let Ok(net) = entry.parse::<IpNet>() {
        return Some(net.to_string());
    }
    if let Ok(addr) = entry.parse::<IpAddr>() {
        let pfx = if addr.is_ipv6() { 128 } else { 32 };
        return Some(format!("{addr}/{pfx}"));
    }
    None
}

fn parse_iplist(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in text.lines() {
        let s = raw.split('#').next().unwrap_or("").trim();
        if s.is_empty() {
            continue;
        }
        if let Some(normalized) = normalize_cidr_entry(s)
            && seen.insert(normalized.clone())
        {
            out.push(normalized);
        }
    }
    out
}

pub fn build_conf(profile: &Profile, iface: &str) -> BuildResult {
    let mut conf = sanitize_conf(&profile.conf);

    // ---- DNS ----
    let dns_servers: Vec<&str> = profile
        .dns
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    if dns_servers.is_empty() {
        conf = re_dns().replace_all(&conf, "").into_owned();
    } else {
        let dns_line = format!("DNS = {}", dns_servers.join(", "));
        conf = set_iface_field(&conf, re_dns(), &dns_line);
    }

    // ---- MTU ----
    if profile.mtu > 0 {
        let mtu_line = format!("MTU = {}", profile.mtu);
        conf = set_iface_field(&conf, re_mtu(), &mtu_line);
    }

    // ---- Obfuscation overrides ----
    let int_obf: [(&str, Option<i64>); 5] = [
        ("Jc", profile.jc),
        ("Jmin", profile.jmin),
        ("Jmax", profile.jmax),
        ("S1", profile.s1),
        ("S2", profile.s2),
    ];
    for (key, val) in int_obf {
        if let Some(v) = val {
            let line = format!("{key} = {v}");
            conf = set_iface_field(&conf, re_obf_key(key), &line);
        }
    }

    let hdr_obf: [(&str, &Option<HeaderVal>); 4] = [
        ("H1", &profile.h1),
        ("H2", &profile.h2),
        ("H3", &profile.h3),
        ("H4", &profile.h4),
    ];
    for (key, val) in hdr_obf {
        if let Some(v) = val {
            let line = format!("{key} = {v}");
            conf = set_iface_field(&conf, re_obf_key(key), &line);
        }
    }

    // ---- PersistentKeepalive ----
    if profile.persistent_keepalive > 0 {
        let line = format!("PersistentKeepalive = {}", profile.persistent_keepalive);
        conf = set_peer_field(&conf, re_keepalive(), &line);
    }

    // ---- Split tunneling ----
    let mut cidrs = parse_iplist(&profile.split_list);
    let mut postup = String::new();
    let mut postdown = String::new();

    let mut full_tunnel = vec!["0.0.0.0/0".to_string()];
    if conf_has_ipv6_address(&conf) {
        full_tunnel.push("::/0".to_string());
    }

    let up_path = format!("{CONF_DIR}/.{iface}-postup.sh");
    let down_path = format!("{CONF_DIR}/.{iface}-postdown.sh");

    if profile.split_mode == SplitMode::Whitelist && !cidrs.is_empty() {
        for ip in &dns_servers {
            if let Some(with_pfx) = normalize_cidr_entry(ip)
                && !cidrs.iter().any(|c| c == &with_pfx)
            {
                cidrs.push(with_pfx);
            }
        }
        conf = re_postup().replace_all(&conf, "").into_owned();
        conf = re_postdown().replace_all(&conf, "").into_owned();
        conf = set_allowed_ips(&conf, &full_tunnel, 50);
        conf = set_iface_field(&conf, re_table(), "Table = off");
        conf = set_iface_field(&conf, re_postup(), &format!("PostUp   = {up_path}"));
        conf = set_iface_field(&conf, re_postdown(), &format!("PostDown = {down_path}"));
        (postup, postdown) = build_whitelist_scripts(&cidrs, &profile.host, iface, &dns_servers);
    } else if profile.split_mode == SplitMode::Blacklist && !cidrs.is_empty() {
        conf = re_postup().replace_all(&conf, "").into_owned();
        conf = re_postdown().replace_all(&conf, "").into_owned();
        conf = set_allowed_ips(&conf, &full_tunnel, 50);
        conf = set_iface_field(&conf, re_postup(), &format!("PostUp   = {up_path}"));
        conf = set_iface_field(&conf, re_postdown(), &format!("PostDown = {down_path}"));
        (postup, postdown) = build_blacklist_scripts(&cidrs);
    } else {
        conf = re_postup().replace_all(&conf, "").into_owned();
        conf = re_postdown().replace_all(&conf, "").into_owned();
        conf = re_table().replace_all(&conf, "").into_owned();
    }

    // ---- Kill switch ----
    if profile.kill_switch {
        let (ks_up, ks_down) = build_killswitch_scripts(iface, &profile.host, profile.port);
        postup = [postup, ks_up]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        postdown = [ks_down, postdown]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        conf = set_iface_field(&conf, re_postup(), &format!("PostUp   = {up_path}"));
        conf = set_iface_field(&conf, re_postdown(), &format!("PostDown = {down_path}"));
    }

    let squeezed = re_multi_blank().replace_all(&conf, "\n\n");
    BuildResult {
        conf: format!("{}\n", squeezed.trim()),
        postup,
        postdown,
    }
}

pub fn effective_conf(profile: &Profile) -> String {
    build_conf(profile, "awg0").conf
}

pub fn parse_conf_fields(conf: &str) -> HashMap<String, String> {
    let mut result = HashMap::new();
    let mut section = "";
    for raw in conf.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            section = &line[1..line.len() - 1];
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            result.insert(format!("{section}.{}", k.trim()), v.trim().to_string());
        }
    }
    result
}

pub fn parse_amnezia_json(text: &str) -> Option<String> {
    let data: Value = serde_json::from_str(text).ok()?;
    let entries = data.as_array()?;
    let mut lines = Vec::new();
    for entry in entries {
        let obj = entry.as_object()?;
        if let Some(hostname) = obj.get("hostname").and_then(Value::as_str) {
            let trimmed = hostname.trim();
            if !trimmed.is_empty() {
                lines.push(trimmed.to_string());
            }
        }
    }
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const AWG10_CONF: &str = "\
[Interface]
PrivateKey = client-private-key
Address = 10.8.0.2/32
DNS = 1.1.1.1, 1.0.0.1
Jc = 3
Jmin = 40
Jmax = 70
S1 = 0
S2 = 0
H1 = 12345678
H2 = 87654321
H3 = 11223344
H4 = 44332211

[Peer]
PublicKey = server-public-key
AllowedIPs = 0.0.0.0/0
Endpoint = vpn.example:51820
PersistentKeepalive = 25
";

    const AWG15_CONF: &str = "\
[Interface]
PrivateKey = client-private-key
Address = 10.8.0.2/32
Jc = 3
Jmin = 40
Jmax = 70
S1 = 0
S2 = 0
H1 = 12345678
H2 = 87654321
H3 = 11223344
H4 = 44332211
I1 = <r 2><b 0x8580>

[Peer]
PublicKey = server-public-key
AllowedIPs = 0.0.0.0/0
Endpoint = vpn.example:51820
";

    const AWG20_CONF: &str = "\
[Interface]
PrivateKey = client-private-key
Address = 10.8.1.26/32, fd00::26/128
DNS = 1.1.1.1, 1.0.0.1
Jc = 4
Jmin = 10
Jmax = 50
S1 = 88
S2 = 104
S3 = 41
S4 = 4
H1 = 1406335250-2044199808
H2 = 2044199809-2600000000
H3 = 2600000001-3200000000
H4 = 3200000001-4000000000
I1 = <r 2><b 0xabc>

[Peer]
PublicKey = server-public-key
PresharedKey = preshared-key
AllowedIPs = 0.0.0.0/0, ::/0
Endpoint = 77.91.77.26:46895
PersistentKeepalive = 25
";

    const AWG31_CONF: &str = "\
[Interface]
PrivateKey = client-private-key
Address = 10.8.1.26/32
DNS = 1.1.1.1, 1.0.0.1
Jc = 5
Jmin = 10
Jmax = 50
S1 = 88
S2 = 104
S3 = 41
S4 = 12
H1 = 1
H2 = 2
H3 = 3
H4 = 4
I1 = <r 2><b 0x8580>
I2 =
I3 =
I4 =
I5 =
HeaderProtectionKey = aGVhZGVyLXByb3RlY3Rpb24ta2V5LTMyLWJ5dGVzIQ=
ContentPaddingAddition = 10-100
RekeyAfterTime = 100-120
RekeyTimeout = 3-7
RejectAfterTime = 150-180
KeepaliveTimeout = 5-15
MaxHandshakeAttempts = 15-20
RandomTrailers = on
DisableCookies = on

[Peer]
PublicKey = server-public-key
PresharedKey = preshared-key
AllowedIPs = 0.0.0.0/0, ::/0
Endpoint = 31.77.183.118:43195
PersistentKeepalive = 25-35
";

    const AWG31_KEYS: &[&str] = &[
        "HeaderProtectionKey",
        "ContentPaddingAddition",
        "RekeyAfterTime",
        "RekeyTimeout",
        "RejectAfterTime",
        "KeepaliveTimeout",
        "MaxHandshakeAttempts",
        "RandomTrailers",
        "DisableCookies",
    ];

    // ===== test_vpn_url.py ports =====

    #[test]
    fn test_sanitize_conf_drops_empty_awg2_optional_fields() {
        let conf = "\
[Interface]
PrivateKey = client-private-key
Address = 10.8.1.26/32
Jc = 4
S3 = 41
S4 = 4
H1 = 1406335250-2044199808
I1 = <r 2><b 0xabc>
I2 =
I3 =
I4 =
I5 =

[Peer]
PublicKey = server-public-key
AllowedIPs = 0.0.0.0/0, ::/0
Endpoint = 77.91.77.26:46895
";
        let cleaned = sanitize_conf(conf);
        assert!(cleaned.contains("I1 = <r 2><b 0xabc>"));
        assert!(!cleaned.contains("I2"));
        assert!(!cleaned.contains("I3"));
        assert!(!cleaned.contains("I4"));
        assert!(!cleaned.contains("I5"));
        assert!(cleaned.contains("S3 = 41"));
        assert!(cleaned.contains("H1 = 1406335250-2044199808"));
        assert!(!cleaned.contains("::/0"));
        assert!(cleaned.contains("0.0.0.0/0"));
    }

    #[test]
    fn test_sanitize_conf_keeps_ipv6_default_when_address_is_v6() {
        let conf = "\
[Interface]
Address = 10.8.1.26/32, fd00::26/128
PrivateKey = k

[Peer]
AllowedIPs = 0.0.0.0/0, ::/0
PublicKey = p
Endpoint = vpn.example:1
";
        let cleaned = sanitize_conf(conf);
        assert!(cleaned.contains("::/0"));
        assert!(cleaned.contains("0.0.0.0/0"));
    }

    #[test]
    fn test_build_conf_strips_empty_i_fields_for_awg() {
        let conf = "\
[Interface]
PrivateKey = client-private-key
Address = 10.8.1.26/32
DNS = 1.1.1.1
I1 = <r 2><b 0xabc>
I2 =
I3 =

[Peer]
PublicKey = server-public-key
AllowedIPs = 0.0.0.0/0
Endpoint = vpn.example:51820
";
        let profile = Profile {
            name: "test".into(),
            host: "vpn.example".into(),
            port: 51820,
            dns: ["1.1.1.1".into(), String::new()],
            conf: conf.into(),
            ..Default::default()
        };
        let result = build_conf(&profile, "awg0");
        assert!(!result.conf.contains("I2"));
        assert!(!result.conf.contains("I3"));
        assert!(result.conf.contains("I1 = <r 2><b 0xabc>"));
    }

    #[test]
    fn test_decode_imports_current_amnezia_vpn_url() {
        let root = json!({
            "description": "Fresh Amnezia export",
            "dns1": "1.1.1.1",
            "dns2": "1.0.0.1",
            "containers": [{
                "awg": {
                    "last_config": {
                        "port": 51820,
                        "config": "[Interface]\nPrivateKey = key\n\n[Peer]\nEndpoint = vpn.example:51820\n"
                    }
                }
            }]
        });
        let encoded = encode(&root).expect("encode");
        let profile = decode(&encoded).expect("decode");
        assert_eq!(profile.name, "Fresh Amnezia export");
        assert_eq!(profile.port, 51820);
        assert_eq!(profile.dns, ["1.1.1.1".to_string(), "1.0.0.1".to_string()]);
    }

    #[test]
    fn test_decode_imports_current_amnezia_awg_native_config() {
        let conf = "\
[Interface]
PrivateKey = client-private-key
Address = 10.8.0.2/32
DNS = 1.1.1.1, 1.0.0.1
Jc = 3
Jmin = 40
Jmax = 70
S1 = 0
S2 = 0
H1 = 12345678
H2 = 87654321
H3 = 11223344
H4 = 44332211

[Peer]
PublicKey = server-public-key
AllowedIPs = 0.0.0.0/0, ::/0
Endpoint = vpn.example:51820
PersistentKeepalive = 25
";
        let profile = decode(conf).expect("decode native");
        assert_eq!(profile.name, "vpn.example");
        assert_eq!(profile.host, "vpn.example");
        assert_eq!(profile.port, 51820);
        assert_eq!(profile.dns, ["1.1.1.1".to_string(), "1.0.0.1".to_string()]);
        assert!(profile.conf.contains("PrivateKey = client-private-key"));
        assert!(profile.conf.contains("H4 = 44332211"));
        assert!(profile.conf.contains("0.0.0.0/0"));
        assert!(!profile.conf.contains("::/0"));
    }

    #[test]
    fn test_decode_awg2_container_format() {
        let awg_3_0_sample = "vpn://AAAMG3jalVbdUuJKEL73KajU3q385A_QKi9YRAERgayWrrGokQw6EhJOMvxaPsO-xHmEvdiqrfMO7hud6Z6IRIcLgKKm5_u6p6fn60me9zLiow3CgBMW0CjWDjO3OAef5_UIWWT-IOD0JAJV4U4D3iGex4KHivjnLAwEV9MLWb1Q0PY_-xyzmNz7tBqGI0ZhWU14KHh1HeMoIQMgQwmZAJlKyALIUkKUeDTqRCGnA9jBGV0i96bNG4_dUbWUvzr1eb7yjXeLF1160H5kzSd2Pjnj85OrgbngoyNV2AZuQYkYWxFzK2JtRextSHMASFEJjckCQLugRllyjir0jNIJ8dmMfmdjGk45xsnqtop7ThZ1EnjxIxnRCud0POF46rqdNZTBe4Idjr9HhPlSl1sE0qNP4rQqQ04jSEPGFLIrq6PSEV2myQVBNraTN_ZmZksqmoPnW1QK0cETttV-eMa2UtsOnrKujOmTmPdFyw4Z9KP27G5pQFc7dJMOdLV990PLIQokgdR1yZWGgYYhDRMNUxoWGpY0PjeLRHfoFgzUHKBfURpCjmjahcRmb_tA-6PkJFdoDlGVyKQ3qAwpaVltFuGDkBI_VFKCb0onSQq18w5vZiXUgoAji1uUBXVkde0Ek-W1ZeUdWV9dMonvh3Pq9dkE0rx1tUIOv3m53uEhDO7EaOAzcfgND51bUTO6Gq1qwxXv1FrsZMaXvdpBLTg1qkPD-NqYmuWCYxRJ3I1l-aW3WCXZUa6c03PmJjSJ2Kw_So63fnPNz0s3XtkLuTWvF7-NiyavMfskbsXB6Y-nkC9bfrl3Oh93U_En0_t1jN1zRLGj721DSD0akgG9c91ASD2icZw5yrwlnjcNMX_cdsTcl06vcV7p3fSFuZ_54tSqF-3jxBakjtgX4VQIV3B32pcbNAfCpwgDIVBcHsdkIcY2jB0dCJCLY8BcCUYmjHQYWeADaB14MFUHGs4Ay4QBkCwYfG41QHZpNDdQ3xGYOt4QbpAWOCJS3gmUiBuyy5ZwMtUw4JC0ixt87FPYOHSpG6h6FF2zcqVUfwpAdKc4z9TV9TYrfrcdSiNQQmd677OBrAx1lk5ncW1eNNvXXri67BLzwbyY_Tg55V-7l8vZ-aU1yl8el656N0eoAyqyiagnvZ9a0SLwav_4HY9dR2fXxa7zxPL0rNVb5YeV1eOKX8ytuhEOuxZ4V2SbNjqQ1rpF9zPYn25QC7xJyAKsmp4rlXJ62czpevnQMvUDqEdHbJPFcDTrmoEQ7KwJKMr_MYx5myR3TioKwmM-lb1rluQlOlmHFC1HJ30MKi91DIucMIJrCrMAMx6t23OnAkCsmEYzGqVafKcj0F5UjznIEF-_IEUlQTREOAj9_gz2K184RVVU1Hh6H1DeJ_K6kI99vC-Uz30ekSCG5fu4BNCn3kRLEV_Sfu-v0MAm44CuGMmKN2bj3e0FR3fSUfPokEx9Xt3qt-bFg4hN3t6oX_99_f363-ufvz_F_6_X339_Zt73rHlBLN-Xc_jdmDbkNMhzPf2mKyzcpqy0vZe9_wF9yEXa";
        let profile = decode(awg_3_0_sample).expect("decode sample");
        assert_eq!(profile.name, "Финляндия 3.1");
        assert_eq!(profile.host, "31.77.183.118");
        assert_eq!(profile.port, 43195);
        assert!(profile.conf.contains("HeaderProtectionKey"));
        assert!(profile.conf.contains("ContentPaddingAddition"));
    }

    // ===== test_awg31.py ports =====

    #[test]
    fn test_sanitize_keeps_every_awg31_key() {
        let cleaned = sanitize_conf(AWG31_CONF);
        for key in AWG31_KEYS {
            assert!(cleaned.contains(&format!("{key} = ")), "{key} was stripped");
        }
        assert!(cleaned.contains("HeaderProtectionKey = aGVhZGVy"));
        assert!(cleaned.contains("RandomTrailers = on"));
        assert!(cleaned.contains("ContentPaddingAddition = 10-100"));
    }

    #[test]
    fn test_sanitize_keeps_awg15_cps_fields() {
        let cleaned = sanitize_conf(AWG31_CONF);
        assert!(cleaned.contains("I1 = <r 2><b 0x8580>"));
        for n in 2..=5 {
            assert!(!cleaned.contains(&format!("I{n}")));
        }
    }

    #[test]
    fn test_sanitize_drops_only_dead_beta_fields() {
        let conf = "\
[Interface]
PrivateKey = k
Address = 10.8.0.2/32
J1 = 100
J2 = 200
J3 = 300
ITime = 30
Itime = 30
RandomTrailers = on

[Peer]
PublicKey = p
AllowedIPs = 0.0.0.0/0
Endpoint = vpn.example:51820
";
        let cleaned = sanitize_conf(conf);
        assert!(!cleaned.contains("J1"));
        assert!(!cleaned.contains("J2"));
        assert!(!cleaned.contains("J3"));
        assert!(!cleaned.contains("ITime"));
        assert!(!cleaned.contains("Itime"));
        assert!(cleaned.contains("RandomTrailers = on"));
    }

    #[test]
    fn test_sanitize_drops_empty_awg31_keys() {
        let conf = "\
[Interface]
PrivateKey = k
Address = 10.8.0.2/32
HeaderProtectionKey =
ContentPaddingAddition =
RandomTrailers =
DisableCookies =
KeepaliveTimeout =
MaxHandshakeAttempts =
RekeyAfterTime =
RekeyTimeout =
RejectAfterTime =

[Peer]
PublicKey = p
AllowedIPs = 0.0.0.0/0
Endpoint = vpn.example:51820
";
        let cleaned = sanitize_conf(conf);
        for key in AWG31_KEYS {
            assert!(!cleaned.contains(key), "{key} should be stripped");
        }
    }

    #[test]
    fn test_sanitize_keeps_persistent_keepalive_range() {
        let cleaned = sanitize_conf(AWG31_CONF);
        assert!(cleaned.contains("PersistentKeepalive = 25-35"));
    }

    #[test]
    fn test_keepalive_override_replaces_range() {
        let profile = Profile {
            name: "t".into(),
            host: "31.77.183.118".into(),
            port: 43195,
            dns: ["1.1.1.1".into(), String::new()],
            conf: AWG31_CONF.into(),
            persistent_keepalive: 25,
            ..Default::default()
        };
        let conf = build_conf(&profile, "awg0").conf;
        assert!(conf.contains("PersistentKeepalive = 25\n"));
        assert!(!conf.contains("25-35"));
        assert_eq!(conf.matches("PersistentKeepalive").count(), 1);
    }

    #[test]
    fn test_detect_awg_version_all_generations() {
        assert_eq!(detect_awg_version(AWG10_CONF), AwgVersion::V1_0);
        assert_eq!(detect_awg_version(AWG15_CONF), AwgVersion::V1_5);
        assert_eq!(detect_awg_version(AWG20_CONF), AwgVersion::V2);
        assert_eq!(detect_awg_version(AWG31_CONF), AwgVersion::V3_1);

        assert_eq!(awg_version_label(AWG10_CONF), "AWG 1.0");
        assert_eq!(awg_version_label(AWG15_CONF), "AWG 1.5");
        assert_eq!(awg_version_label(AWG20_CONF), "AWG 2.0");
        assert_eq!(awg_version_label(AWG31_CONF), "AWG 3.1");
    }

    #[test]
    fn test_detect_v3_from_random_trailers_alone() {
        let conf = "\
[Interface]
PrivateKey = k
Address = 10.8.0.2/32
Jc = 3
S1 = 0
S2 = 0
H1 = 1
HeaderProtectionKey =
ContentPaddingAddition =
RandomTrailers = on

[Peer]
PublicKey = p
AllowedIPs = 0.0.0.0/0
Endpoint = vpn.example:51820
";
        assert_eq!(detect_awg_version(conf), AwgVersion::V3_1);
    }

    #[test]
    fn test_detect_v3_bool_off_is_not_a_marker() {
        let conf = "\
[Interface]
PrivateKey = k
Address = 10.8.0.2/32
S3 = 41
RandomTrailers = off
DisableCookies = off

[Peer]
PublicKey = p
AllowedIPs = 0.0.0.0/0
Endpoint = vpn.example:51820
";
        assert_eq!(detect_awg_version(conf), AwgVersion::V2);
    }

    #[test]
    fn test_detect_v2_from_header_range() {
        let conf = "\
[Interface]
PrivateKey = k
Address = 10.8.0.2/32
Jc = 3
S1 = 0
S2 = 0
H1 = 1406335250-2044199808
H2 = 2
H3 = 3
H4 = 4

[Peer]
PublicKey = p
AllowedIPs = 0.0.0.0/0
Endpoint = vpn.example:51820
";
        assert_eq!(detect_awg_version(conf), AwgVersion::V2);
    }

    #[test]
    fn test_build_conf_overrides_do_not_duplicate_or_break_v3() {
        let profile = Profile {
            name: "t".into(),
            host: "31.77.183.118".into(),
            port: 43195,
            dns: ["1.1.1.1".into(), "1.0.0.1".into()],
            conf: AWG31_CONF.into(),
            jc: Some(7),
            s1: Some(20),
            s2: Some(30),
            h1: Some(HeaderVal::Int(11)),
            h4: Some(HeaderVal::Int(44)),
            ..Default::default()
        };

        let conf = build_conf(&profile, "awg0").conf;
        assert_eq!(conf.matches("Jc = ").count(), 1);
        assert!(conf.contains("Jc = 7"));
        assert_eq!(conf.matches("S1 = ").count(), 1);
        assert!(conf.contains("S1 = 20"));
        assert_eq!(conf.matches("S2 = ").count(), 1);
        assert!(conf.contains("S2 = 30"));
        assert_eq!(conf.matches("H1 = ").count(), 1);
        assert!(conf.contains("H1 = 11"));
        assert_eq!(conf.matches("H4 = ").count(), 1);
        assert!(conf.contains("H4 = 44"));

        for key in AWG31_KEYS {
            assert_eq!(
                conf.matches(&format!("{key} = ")).count(),
                1,
                "{key} duplicated or lost"
            );
        }
        assert!(conf.contains("S3 = 41"));
        assert!(conf.contains("S4 = 12"));
    }

    #[test]
    fn test_build_conf_preserves_v3_keys_in_every_split_mode() {
        for mode in [SplitMode::All, SplitMode::Whitelist, SplitMode::Blacklist] {
            let profile = Profile {
                name: "t".into(),
                host: "31.77.183.118".into(),
                port: 43195,
                dns: ["1.1.1.1".into(), String::new()],
                conf: AWG31_CONF.into(),
                split_mode: mode,
                split_list: "10.0.0.0/8\n192.168.0.0/16".into(),
                ..Default::default()
            };
            let conf = build_conf(&profile, "awg0").conf;
            for key in AWG31_KEYS {
                assert!(conf.contains(&format!("{key} = ")), "{key} lost in {mode:?}");
            }
        }
    }

    #[test]
    fn test_sanitize_is_a_noop_on_a_clean_awg20_export() {
        assert_eq!(sanitize_conf(AWG20_CONF), AWG20_CONF);
    }

    #[test]
    fn test_awg20_export_survives_build_conf() {
        let profile = Profile {
            name: "t".into(),
            host: "77.91.77.26".into(),
            port: 46895,
            dns: ["1.1.1.1".into(), "1.0.0.1".into()],
            conf: AWG20_CONF.into(),
            ..Default::default()
        };
        let conf = build_conf(&profile, "awg0").conf;
        for line in [
            "S3 = 41",
            "S4 = 4",
            "H1 = 1406335250-2044199808",
            "I1 = <r 2><b 0xabc>",
            "Jc = 4",
        ] {
            assert!(conf.contains(line), "missing {line}");
        }
        assert!(conf.contains("::/0"));
    }

    #[test]
    fn test_split_modes_do_not_force_ipv6_on_an_ipv4_only_profile() {
        for mode in [SplitMode::Whitelist, SplitMode::Blacklist] {
            let profile = Profile {
                name: "t".into(),
                host: "31.77.183.118".into(),
                port: 43195,
                dns: ["1.1.1.1".into(), String::new()],
                conf: AWG31_CONF.into(),
                split_mode: mode,
                split_list: "1.1.1.1/32".into(),
                ..Default::default()
            };
            let conf = build_conf(&profile, "awg0").conf;
            assert!(!conf.contains("::/0"));
            assert!(conf.contains("0.0.0.0/0"));
        }
    }

    #[test]
    fn test_split_modes_keep_ipv6_for_a_dual_stack_profile() {
        for mode in [SplitMode::Whitelist, SplitMode::Blacklist] {
            let profile = Profile {
                name: "t".into(),
                host: "77.91.77.26".into(),
                port: 46895,
                dns: ["1.1.1.1".into(), String::new()],
                conf: AWG20_CONF.into(),
                split_mode: mode,
                split_list: "1.1.1.1/32".into(),
                ..Default::default()
            };
            let conf = build_conf(&profile, "awg0").conf;
            assert!(conf.contains("::/0"));
        }
    }

    #[test]
    fn test_kill_switch_points_at_the_scripts_the_helper_writes() {
        for (mode, split_list) in [
            (SplitMode::All, ""),
            (SplitMode::Whitelist, "1.1.1.1/32"),
            (SplitMode::Blacklist, "1.1.1.1/32"),
        ] {
            let profile = Profile {
                name: "t".into(),
                host: "31.77.183.118".into(),
                port: 43195,
                dns: ["1.1.1.1".into(), String::new()],
                conf: AWG31_CONF.into(),
                split_mode: mode,
                split_list: split_list.into(),
                kill_switch: true,
                ..Default::default()
            };
            let result = build_conf(&profile, "awg0");
            let fields = parse_conf_fields(&result.conf);

            assert_eq!(
                fields.get("Interface.PostUp").map(String::as_str),
                Some("/etc/amnezia/amneziawg/.awg0-postup.sh")
            );
            assert_eq!(
                fields.get("Interface.PostDown").map(String::as_str),
                Some("/etc/amnezia/amneziawg/.awg0-postdown.sh")
            );
            assert!(result.postup.contains("AMZ_KILLSWITCH"));
            assert!(result.postdown.contains("AMZ_KILLSWITCH"));
        }
    }

    #[test]
    fn test_kill_switch_runs_after_split_routing_and_is_torn_down_first() {
        let profile = Profile {
            name: "t".into(),
            host: "31.77.183.118".into(),
            port: 43195,
            dns: ["1.1.1.1".into(), String::new()],
            conf: AWG31_CONF.into(),
            split_mode: SplitMode::Blacklist,
            split_list: "1.1.1.1/32".into(),
            kill_switch: true,
            ..Default::default()
        };
        let result = build_conf(&profile, "awg0");

        let up_bl = result.postup.find("blacklist").expect("blacklist up");
        let up_ks = result.postup.find("AMZ_KILLSWITCH").expect("ks up");
        assert!(up_bl < up_ks);

        let down_ks = result.postdown.find("AMZ_KILLSWITCH").expect("ks down");
        let down_bl = result.postdown.find("blacklist").expect("blacklist down");
        assert!(down_ks < down_bl);
    }

    // ===== additional coverage =====

    #[test]
    fn test_decode_container_fallbacks_and_errors() {
        // container with stringified last_config and awg2
        let root = json!({
            "hostName": "[2001:db8::1]",
            "containers": [{
                "container": "amnezia-awg2",
                "amnezia-awg2": {
                    "port": "443",
                    "last_config": "{\"config\":\"[Interface]\\nPrivateKey = k\\n[Peer]\\nEndpoint = [2001:db8::1]:443\\n\"}"
                }
            }]
        });
        let p = decode(&encode(&root).expect("encode")).expect("decode");
        assert_eq!(p.name, "[2001:db8::1]");
        assert_eq!(p.port, 443);
        assert_eq!(p.dns, ["1.1.1.1".to_string(), String::new()]);

        // Native IPv6 endpoint
        let native_v6 = decode("[Interface]\nPrivateKey = k\n[Peer]\nEndpoint = [2001:db8::1]:51820\n")
            .expect("native v6");
        assert_eq!(native_v6.host, "2001:db8::1");
        assert_eq!(native_v6.port, 51820);

        // Missing endpoint fails
        assert!(decode("[Interface]\nPrivateKey = k\n").is_err());

        // Missing container fails
        let no_container = encode(&json!({"containers": []})).expect("encode");
        assert!(decode(&no_container).is_err());
    }

    #[test]
    fn test_whitelist_scripts_shell_escapes_and_uses_amneziavpn_adwaita_tag() {
        let profile = Profile {
            name: "t".into(),
            host: "evil.example; rm -rf /".into(),
            port: 51820,
            dns: ["1.1.1.1".into(), "8.8.8.8".into()],
            conf: AWG10_CONF.into(),
            split_mode: SplitMode::Whitelist,
            split_list: "# comment\n10.10.0.0/16\n2001:db8::/32\n192.0.2.10\n".into(),
            ..Default::default()
        };
        let res = build_conf(&profile, "awg0");
        assert!(res.conf.contains("Table = off"));
        assert!(res.postup.contains("logger -t amneziavpn-adwaita"));
        assert!(res.postup.contains("# amneziavpn-adwaita whitelist:"));
        assert!(res.postup.contains("'evil.example; rm -rf /'"));
        assert!(res.postup.contains("resolvectl dns awg0 1.1.1.1 8.8.8.8"));
        assert!(res.postup.contains("route replace 10.10.0.0/16 dev awg0"));
        assert!(res.postup.contains("route replace 192.0.2.10/32 dev awg0"));
        assert!(res.postup.contains("route replace 1.1.1.1/32 dev awg0"));
        assert!(res.postup.contains("ip -6 -force -batch -"));
        assert!(res.postdown.contains("ip -4 route flush dev awg0"));
        assert!(res.postdown.contains("resolvectl revert awg0"));
    }

    #[test]
    fn test_blacklist_scripts_v4_v6_and_amneziavpn_adwaita_tag() {
        let profile = Profile {
            name: "t".into(),
            host: "1.2.3.4".into(),
            port: 51820,
            dns: [String::new(), String::new()],
            conf: AWG10_CONF.into(),
            mtu: 1380,
            split_mode: SplitMode::Blacklist,
            split_list: "192.168.10.0/24\n2001:db8:1::/48\n2001:db8::9\nnot-an-ip\n192.168.10.0/24\n".into(),
            ..Default::default()
        };
        let res = build_conf(&profile, "awg0");
        assert!(res.conf.contains("MTU = 1380"));
        assert!(!res.conf.contains("DNS = "));
        assert!(res.postup.contains("ip -4 -force -batch - 2>&1 << AMZEOF"));
        assert!(res.postup.contains("route replace 192.168.10.0/24 ${DEF4}table 51821"));
        assert_eq!(res.postup.matches("192.168.10.0/24").count(), 1, "deduplicated");
        assert!(!res.postup.contains("not-an-ip"), "invalid entries skipped");
        assert!(res.postup.contains("ip -4 rule add from all lookup 51821 priority 50"));
        assert!(res.postup.contains("ip -6 -force -batch - 2>&1 << AMZEOF"));
        assert!(res.postup.contains("route replace 2001:db8:1::/48 ${DEF6}table 51821"));
        assert!(res.postup.contains("route replace 2001:db8::9/128 ${DEF6}table 51821"));
        assert!(res.postup.contains("ip -6 rule add from all lookup 51821 priority 50"));
        assert!(res.postdown.contains("ip -4 rule del priority 50"));
        assert!(res.postdown.contains("ip -4 route flush table 51821"));
        assert!(res.postdown.contains("ip -6 route flush table 51821"));
    }

    #[test]
    fn test_kill_switch_allows_endpoint_and_separates_v4_v6() {
        let profile = Profile {
            name: "t".into(),
            host: "31.77.183.118".into(),
            port: 43195,
            dns: ["1.1.1.1".into(), String::new()],
            conf: AWG31_CONF.into(),
            kill_switch: true,
            ..Default::default()
        };
        let res = build_conf(&profile, "awg0");
        assert!(res.postup.contains("iptables -A AMZ_KILLSWITCH -d 31.77.183.118/32 -p udp --dport 43195 -j ACCEPT"));
        assert!(res.postup.contains("iptables -A AMZ_KILLSWITCH -m mark ! --mark 0 -j ACCEPT"));
        assert!(res.postup.contains("ip6tables -A AMZ_KILLSWITCH -d fe80::/10 -j ACCEPT"));
        assert!(!res.postup.contains("ip6tables -A AMZ_KILLSWITCH -d 10.0.0.0/8"));
    }

    #[test]
    fn test_parse_amnezia_json() {
        let json = r#"[
            {"hostname": "1.1.1.1", "ip": ""},
            {"hostname": "  10.0.0.0/8  "},
            {"hostname": ""}
        ]"#;
        assert_eq!(parse_amnezia_json(json), Some("1.1.1.1\n10.0.0.0/8".into()));
        assert_eq!(parse_amnezia_json("[]"), None);
        assert_eq!(parse_amnezia_json("{\"a\":1}"), None);
        assert_eq!(parse_amnezia_json("not json"), None);
    }

    #[test]
    fn test_set_allowed_ips_chunks_over_50() {
        let cidrs: Vec<String> = (0..55).map(|i| format!("10.0.{i}.0/24")).collect();
        let updated = set_allowed_ips(AWG10_CONF, &cidrs, 50);
        assert_eq!(updated.matches("AllowedIPs = ").count(), 2);
    }
}
