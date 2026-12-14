use std::fmt::Write as _;
use std::fs;
use std::time::{Duration, Instant};

use amneziavpn_adwaita_core::log::tail_from;
use amneziavpn_adwaita_core::profile::{AwgVersion, HeaderVal, Profile, SplitMode};
use amneziavpn_adwaita_core::store::{load_from_base, save_to_base};
use amneziavpn_adwaita_core::tunnel::{is_up_in, stats_in};
use amneziavpn_adwaita_core::vpn_url::{build_conf, decode, detect_awg_version, encode};
use serde_json::json;
use tempfile::tempdir;

const AWG31_CONF: &str = "\
[Interface]
Address = 10.8.1.2/32
DNS = 1.1.1.1, 1.0.0.1
PrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=
Jc = 4
Jmin = 10
Jmax = 50
S1 = 88
S2 = 104
S3 = 32
S4 = 16
H1 = 100-200
H2 = 300-400
H3 = 500-600
H4 = 700-800
I1 = <b 0xdeadbeef>
HeaderProtectionKey = BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=
ContentPaddingAddition = 64
RandomTrailers = on
DisableCookies = off

[Peer]
PublicKey = CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC=
PresharedKey = DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD=
AllowedIPs = 0.0.0.0/0, ::/0
Endpoint = 198.51.100.42:51820
PersistentKeepalive = 15-30
";

fn make_large_cidr_list(count: usize) -> String {
    let mut out = String::with_capacity(count * 16);
    for i in 0..count {
        let b = (i >> 8) & 0xff;
        let c = i & 0xff;
        let _ = writeln!(out, "10.{b}.{c}.0/24");
    }
    // Include an IPv6 entry to exercise mixed-family partitioning too
    out.push_str("2001:db8:abcd::/48\n");
    out
}

fn budget(release_ms: u64, debug_ms: u64) -> Duration {
    if cfg!(debug_assertions) {
        Duration::from_millis(debug_ms)
    } else {
        Duration::from_millis(release_ms)
    }
}

#[test]
fn perf_build_conf_whitelist_10k_cidrs() {
    let mut profile = Profile {
        name: "Perf Whitelist".into(),
        host: "198.51.100.42".into(),
        port: 51820,
        dns: ["1.1.1.1".into(), "1.0.0.1".into()],
        conf: AWG31_CONF.into(),
        mtu: 1420,
        jc: Some(5),
        h1: Some(HeaderVal::Str("111-222".into())),
        split_mode: SplitMode::Whitelist,
        split_list: make_large_cidr_list(10_000),
        kill_switch: true,
        ..Default::default()
    };

    // Warm up OnceLock regexes
    let _ = build_conf(&profile, "awg0");

    let start = Instant::now();
    let res = build_conf(&profile, "awg0");
    let elapsed = start.elapsed();

    eprintln!(
        "[perf] build_conf whitelist (10k CIDRs + kill_switch): {:?} (postup={} KB)",
        elapsed,
        res.postup.len() / 1024
    );

    assert!(res.conf.contains("Table = off"));
    assert!(res.postup.contains("route replace 10.0.0.0/24 dev awg0"));
    assert!(res.postup.contains("route replace 2001:db8:abcd::/48 dev awg0"));
    assert!(res.postup.contains("AMZ_KILLSWITCH"));
    // Whitelist postdown stays O(1) (no 10k failing route del lines)
    assert!(res.postdown.len() < 2048, "whitelist postdown should be O(1)");
    assert!(
        elapsed < budget(50, 400),
        "build_conf whitelist 10k CIDRs too slow: {elapsed:?}"
    );

    // Ensure repeated calls stay consistent
    profile.split_mode = SplitMode::Blacklist;
    let start_bl = Instant::now();
    let res_bl = build_conf(&profile, "awg0");
    let elapsed_bl = start_bl.elapsed();

    eprintln!(
        "[perf] build_conf blacklist (10k CIDRs + kill_switch): {:?} (postup={} KB)",
        elapsed_bl,
        res_bl.postup.len() / 1024
    );

    assert!(res_bl.postup.contains("route replace 10.0.0.0/24 ${DEF4}table 51821"));
    assert!(res_bl.postup.contains("route replace 2001:db8:abcd::/48 ${DEF6}table 51821"));
    assert!(res_bl.postup.contains("ip -4 rule add from all lookup 51821 priority 50"));
    assert!(res_bl.postdown.contains("ip -4 route flush table 51821"));
    assert!(res_bl.postdown.len() < 2048, "blacklist postdown should be O(1)");
    assert!(
        elapsed_bl < budget(50, 400),
        "build_conf blacklist 10k CIDRs too slow: {elapsed_bl:?}"
    );
}

#[test]
fn perf_detect_awg_version_10k_iterations() {
    let v1_conf = "[Interface]\nPrivateKey = k\nJc = 3\n[Peer]\nPublicKey = p\n";
    let v15_conf = "[Interface]\nPrivateKey = k\nI1 = <b 0x01>\n[Peer]\nPublicKey = p\n";
    let v2_conf = "[Interface]\nPrivateKey = k\nS3 = 12\nH1 = 10-20\n[Peer]\nPublicKey = p\n";

    let start = Instant::now();
    for _ in 0..2_500 {
        assert_eq!(detect_awg_version(v1_conf), AwgVersion::V1_0);
        assert_eq!(detect_awg_version(v15_conf), AwgVersion::V1_5);
        assert_eq!(detect_awg_version(v2_conf), AwgVersion::V2);
        assert_eq!(detect_awg_version(AWG31_CONF), AwgVersion::V3_1);
    }
    let elapsed = start.elapsed();

    eprintln!("[perf] detect_awg_version (10,000 calls): {elapsed:?}");
    assert!(
        elapsed < budget(25, 250),
        "detect_awg_version 10k calls too slow: {elapsed:?}"
    );
}

#[test]
fn perf_vpn_url_encode_decode_500_roundtrips() {
    let payload = json!({
        "description": "Finland AWG 3.1",
        "hostName": "198.51.100.42",
        "dns1": "1.1.1.1",
        "dns2": "1.0.0.1",
        "containers": [{
            "container": "amnezia-awg2",
            "awg": {
                "port": "51820",
                "last_config": json!({
                    "port": 51820,
                    "config": AWG31_CONF,
                }).to_string()
            }
        }]
    });

    let encoded = encode(&payload).expect("encode");

    let start = Instant::now();
    for _ in 0..500 {
        let profile = decode(&encoded).expect("decode");
        assert_eq!(profile.port, 51820);
        assert_eq!(detect_awg_version(&profile.conf), AwgVersion::V3_1);
    }
    let elapsed = start.elapsed();

    eprintln!("[perf] vpn:// decode (500 AWG 3.1 URLs): {elapsed:?}");
    assert!(
        elapsed < budget(150, 1500),
        "500 vpn:// decodes too slow: {elapsed:?}"
    );
}

#[test]
fn perf_log_tail_500_from_20k_line_file() {
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("log.jsonl");

    let mut content = String::with_capacity(20_000 * 96);
    for i in 0..20_000 {
        let _ = writeln!(
            content,
            "{{\"ts\":\"2026-12-14T12:00:00\",\"level\":\"info\",\"msg\":\"event-{i}\",\"idx\":{i}}}"
        );
    }
    fs::write(&path, &content).expect("write 20k log lines");

    let start = Instant::now();
    let records = tail_from(&path, 500);
    let elapsed = start.elapsed();

    eprintln!(
        "[perf] log::tail_from(500) on 20k-line ({} KB) file: {:?}",
        content.len() / 1024,
        elapsed
    );

    assert_eq!(records.len(), 500);
    assert_eq!(records[0].msg, "event-19500");
    assert_eq!(records[499].msg, "event-19999");
    assert!(
        elapsed < budget(15, 120),
        "tail_from on 20k-line file too slow: {elapsed:?}"
    );
}

#[test]
fn perf_store_save_and_load_200_profiles() {
    let dir = tempdir().expect("tempdir");
    let profiles: Vec<Profile> = (0..200)
        .map(|i| Profile {
            name: format!("Server #{i}"),
            host: format!("198.51.100.{}", i % 250 + 1),
            port: 51820 + (i as u16 % 100),
            dns: ["1.1.1.1".into(), "1.0.0.1".into()],
            conf: AWG31_CONF.into(),
            h1: Some(HeaderVal::Str("100-200".into())),
            ..Default::default()
        })
        .collect();

    let start = Instant::now();
    save_to_base(dir.path(), &profiles).expect("save 200 profiles");
    let loaded = load_from_base(dir.path()).expect("load 200 profiles");
    let elapsed = start.elapsed();

    eprintln!("[perf] store save+load (200 profiles): {elapsed:?}");
    assert_eq!(loaded.len(), 200);
    assert_eq!(loaded[199].name, "Server #199");
    assert!(
        elapsed < budget(50, 400),
        "store save+load 200 profiles too slow: {elapsed:?}"
    );
}

#[test]
fn perf_sysfs_probe_1000_iterations() {
    let dir = tempdir().expect("tempdir");
    let stats_dir = dir.path().join("awg0").join("statistics");
    fs::create_dir_all(&stats_dir).expect("create sysfs mock");
    fs::write(stats_dir.join("rx_bytes"), "1234567890\n").expect("rx");
    fs::write(stats_dir.join("tx_bytes"), "987654321\n").expect("tx");

    let start = Instant::now();
    for _ in 0..1_000 {
        assert!(is_up_in(dir.path(), "awg0"));
        assert_eq!(stats_in(dir.path(), "awg0"), (1_234_567_890, 987_654_321));
    }
    let elapsed = start.elapsed();

    eprintln!("[perf] sysfs is_up + stats (1,000 probes): {elapsed:?}");
    assert!(
        elapsed < budget(150, 500),
        "sysfs 1000 probes too slow: {elapsed:?}"
    );
}
