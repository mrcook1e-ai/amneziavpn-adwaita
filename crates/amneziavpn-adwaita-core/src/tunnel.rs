use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use regex::Regex;
use thiserror::Error;

use crate::profile::AwgVersion;
use crate::vpn_url::detect_awg_version;

pub const HELPER: &str = "/usr/libexec/amnezia-vpn-helper";
pub const MIN_AWG3: (u32, u32) = (3, 1);
pub const KERNEL_MODULE: &str = "/sys/module/amneziawg";
pub const TOOLS_BINARY: &str = "awg";
pub const GO_BINARY: &str = "amneziawg-go";

const HELPER_TIMEOUT: Duration = Duration::from_secs(30);
const PIPE_DRAIN_GRACE: Duration = Duration::from_millis(500);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const SYS_CLASS_NET: &str = "/sys/class/net";

#[derive(Debug, Error)]
pub enum TunnelError {
    #[error("{0}")]
    StackVersion(String),
    #[error("{0}")]
    PermissionDenied(String),
    #[error("{0}")]
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TunnelStatus {
    pub up: bool,
    pub rx: u64,
    pub tx: u64,
}

#[derive(Clone, Default)]
pub struct TunnelStatusCache {
    inner: Arc<Mutex<CacheState>>,
}

#[derive(Default)]
struct CacheState {
    refreshing: bool,
    statuses: HashMap<String, TunnelStatus>,
}

impl TunnelStatusCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, iface: &str) -> TunnelStatus {
        if check_iface(iface).is_err() {
            return TunnelStatus::default();
        }
        self.inner
            .lock()
            .ok()
            .and_then(|s| s.statuses.get(iface).copied())
            .unwrap_or_default()
    }

    pub fn refresh<F>(&self, ifaces: Vec<String>, on_updated: F) -> bool
    where
        F: FnOnce() + Send + 'static,
    {
        self.refresh_with(ifaces, Self::probe_sysfs, on_updated)
    }

    /// Start a background refresh using a custom probe function, coalescing concurrent calls.
    pub fn refresh_with<P, F>(&self, ifaces: Vec<String>, probe: P, on_updated: F) -> bool
    where
        P: Fn(&str) -> TunnelStatus + Send + 'static,
        F: FnOnce() + Send + 'static,
    {
        if ifaces.is_empty() || ifaces.iter().any(|i| check_iface(i).is_err()) {
            return false;
        }
        {
            let Ok(mut state) = self.inner.lock() else {
                return false;
            };
            if state.refreshing {
                return false;
            }
            state.refreshing = true;
        }

        let inner = Arc::clone(&self.inner);
        std::thread::spawn(move || {
            struct Guard {
                inner: Arc<Mutex<CacheState>>,
                done: bool,
            }
            impl Drop for Guard {
                fn drop(&mut self) {
                    if !self.done
                        && let Ok(mut state) = self.inner.lock()
                    {
                        state.refreshing = false;
                    }
                }
            }

            let mut guard = Guard {
                inner: Arc::clone(&inner),
                done: false,
            };

            let mut probed = Vec::with_capacity(ifaces.len());
            for iface in ifaces {
                let status = probe(&iface);
                probed.push((iface, status));
            }

            if let Ok(mut state) = inner.lock() {
                for (iface, status) in probed {
                    state.statuses.insert(iface, status);
                }
                state.refreshing = false;
                guard.done = true;
            }

            on_updated();
        });

        true
    }

    fn probe_sysfs(iface: &str) -> TunnelStatus {
        if !is_up(iface) {
            return TunnelStatus::default();
        }
        let (rx, tx) = stats(iface);
        TunnelStatus { up: true, rx, tx }
    }
}

pub fn check_iface(name: &str) -> Result<(), TunnelError> {
    let valid = !name.is_empty()
        && name.len() <= 15
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !valid {
        return Err(TunnelError::Failed(format!(
            "invalid interface name: {name:?}"
        )));
    }
    Ok(())
}

// ===== subprocess execution with timeout =====

pub(crate) struct CmdOutput {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

pub(crate) fn run_with_timeout(
    program: &str,
    args: &[&str],
    stdin_data: Option<&str>,
    timeout: Duration,
) -> std::io::Result<CmdOutput> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd.spawn()?;

    let stdin_handle = stdin_data.map(|data| {
        let owned = data.as_bytes().to_vec();
        let mut stdin = child.stdin.take();
        std::thread::spawn(move || {
            if let Some(ref mut pipe) = stdin {
                let _ = pipe.write_all(&owned);
            }
        })
    });

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let (stdout_tx, stdout_rx) = std::sync::mpsc::channel();
    let (stderr_tx, stderr_rx) = std::sync::mpsc::channel();

    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        let _ = stdout_tx.send(buf);
    });
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        let _ = stderr_tx.send(buf);
    });

    let deadline = Instant::now() + timeout;
    let mut exit_code = None;
    let mut timed_out = false;

    loop {
        if let Some(status) = child.try_wait()? {
            exit_code = status.code();
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            timed_out = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    if let Some(h) = stdin_handle {
        let _ = h.join();
    }
    // Bound pipe draining so a daemonized grandchild (e.g. amneziawg-go) that
    // inherited stdout/stderr can never block the caller forever after exit.
    let stdout_bytes = stdout_rx.recv_timeout(PIPE_DRAIN_GRACE).unwrap_or_default();
    let stderr_bytes = stderr_rx.recv_timeout(PIPE_DRAIN_GRACE).unwrap_or_default();

    Ok(CmdOutput {
        code: exit_code,
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
        timed_out,
    })
}

// ===== stack preflight =====

type ProbeCacheMap = HashMap<String, Option<(u32, u32)>>;

fn probe_cache() -> &'static Mutex<ProbeCacheMap> {
    static CACHE: OnceLock<Mutex<ProbeCacheMap>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn version_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"v?(\d+)\.(\d+)").expect("valid regex"))
}

pub fn reset_stack_probe_cache() {
    if let Ok(mut cache) = probe_cache().lock() {
        cache.clear();
    }
}

pub(crate) fn parse_version_pair(text: &str) -> Option<(u32, u32)> {
    let caps = version_regex().captures(text)?;
    let major = caps.get(1)?.as_str().parse().ok()?;
    let minor = caps.get(2)?.as_str().parse().ok()?;
    Some((major, minor))
}

fn probe_binary_version_uncached(binary: &str) -> Option<(u32, u32)> {
    let out = run_with_timeout(binary, &["--version"], None, PROBE_TIMEOUT).ok()?;
    if out.timed_out || out.code != Some(0) {
        return None;
    }
    let combined = format!("{}{}", out.stdout, out.stderr);
    parse_version_pair(&combined)
}

fn probe_binary_cached_with<F>(binary: &str, probe_fn: &F) -> Option<(u32, u32)>
where
    F: Fn(&str) -> Option<(u32, u32)>,
{
    if let Ok(cache) = probe_cache().lock()
        && let Some(cached) = cache.get(binary)
    {
        return *cached;
    }

    let version = probe_fn(binary);
    if let Ok(mut cache) = probe_cache().lock() {
        cache.insert(binary.to_string(), version);
    }
    version
}

fn package_name(binary: &str) -> &str {
    match binary {
        TOOLS_BINARY => "amneziawg-tools",
        GO_BINARY => "amneziawg-go",
        other => other,
    }
}

fn describe_version(binary: &str, version: Option<(u32, u32)>) -> String {
    let pkg = package_name(binary);
    match version {
        Some((major, minor)) => format!("{pkg} v{major}.{minor}"),
        None => format!("{pkg} not found"),
    }
}

fn outdated_reason<F>(binary: &str, probe_fn: &F) -> Option<String>
where
    F: Fn(&str) -> Option<(u32, u32)>,
{
    let version = probe_binary_cached_with(binary, probe_fn);
    match version {
        Some(v) if v >= MIN_AWG3 => None,
        other => Some(describe_version(binary, other)),
    }
}

/// Run AWG 3.1 stack preflight with injectable kernel-module check and version probe.
pub fn preflight_with<K, P>(
    conf: &str,
    kernel_module_exists: K,
    probe_version: P,
) -> Result<(), TunnelError>
where
    K: Fn() -> bool,
    P: Fn(&str) -> Option<(u32, u32)>,
{
    if detect_awg_version(conf) != AwgVersion::V3_1 {
        return Ok(());
    }

    let mut problems = Vec::new();
    if let Some(p) = outdated_reason(TOOLS_BINARY, &probe_version) {
        problems.push(p);
    }
    if !kernel_module_exists()
        && let Some(p) = outdated_reason(GO_BINARY, &probe_version)
    {
        problems.push(p);
    }

    if problems.is_empty() {
        return Ok(());
    }

    Err(TunnelError::StackVersion(format!(
        "This profile requires AmneziaWG 3.1, but the installed stack is older: {}. \
Update amneziawg-tools and amneziawg-go (see README).",
        problems.join(", ")
    )))
}

pub fn preflight(conf: &str) -> Result<(), TunnelError> {
    preflight_with(
        conf,
        || Path::new(KERNEL_MODULE).exists(),
        probe_binary_version_uncached,
    )
}

// ===== helper invocations =====

fn run_helper(args: &[&str], stdin_data: Option<&str>) -> Result<String, TunnelError> {
    let mut full_args = Vec::with_capacity(2 + args.len());
    full_args.push("-n");
    full_args.push(HELPER);
    full_args.extend_from_slice(args);

    let out = run_with_timeout("sudo", &full_args, stdin_data, HELPER_TIMEOUT)
        .map_err(|e| TunnelError::Failed(format!("failed to execute sudo: {e}")))?;

    if out.timed_out {
        return Err(TunnelError::Failed(format!(
            "helper timed out after {}s: {}",
            HELPER_TIMEOUT.as_secs(),
            args.join(" ")
        )));
    }

    if out.code == Some(1) && out.stderr.to_ascii_lowercase().contains("sudo") {
        return Err(TunnelError::PermissionDenied(
            "sudo: permission denied. Run install-system.sh to install NOPASSWD rule.".into(),
        ));
    }

    if out.code != Some(0) {
        let stderr = out.stderr.trim();
        let stdout = out.stdout.trim();
        let msg = if !stderr.is_empty() {
            stderr.to_string()
        } else if !stdout.is_empty() {
            stdout.to_string()
        } else {
            format!(
                "helper failed (exit {}): {}",
                out.code.map_or_else(|| "signal".into(), |c| c.to_string()),
                args.join(" ")
            )
        };
        return Err(TunnelError::Failed(msg));
    }

    Ok(out.stdout)
}

pub(crate) fn build_install_payload(conf_text: &str, postup: &str, postdown: &str) -> String {
    if postup.is_empty() && postdown.is_empty() {
        return conf_text.to_string();
    }
    let ensure_nl = |s: &str| -> String {
        if s.is_empty() || s.ends_with('\n') {
            s.to_string()
        } else {
            format!("{s}\n")
        }
    };
    format!(
        "AMZCONF\n{}AMZPOSTUP\n{}AMZPOSTDOWN\n{}",
        ensure_nl(conf_text),
        ensure_nl(postup),
        ensure_nl(postdown)
    )
}

pub fn install_conf_with<F, R>(
    iface: &str,
    conf_text: &str,
    postup: &str,
    postdown: &str,
    preflight_fn: F,
    helper_fn: R,
) -> Result<(), TunnelError>
where
    F: FnOnce(&str) -> Result<(), TunnelError>,
    R: FnOnce(&[&str], Option<&str>) -> Result<String, TunnelError>,
{
    check_iface(iface)?;
    preflight_fn(conf_text)?;
    let payload = build_install_payload(conf_text, postup, postdown);
    helper_fn(&["install", iface], Some(&payload))?;
    Ok(())
}

pub fn install_conf(
    iface: &str,
    conf_text: &str,
    postup: &str,
    postdown: &str,
) -> Result<(), TunnelError> {
    install_conf_with(iface, conf_text, postup, postdown, preflight, run_helper)
}

pub fn up(iface: &str) -> Result<(), TunnelError> {
    check_iface(iface)?;
    run_helper(&["up", iface], None)?;
    Ok(())
}

pub fn down(iface: &str) -> Result<(), TunnelError> {
    check_iface(iface)?;
    run_helper(&["down", iface], None)?;
    Ok(())
}

pub fn clean_stale() -> Result<(), TunnelError> {
    run_helper(&["clean-stale", "awg0"], None)?;
    Ok(())
}

// ===== sysfs status & stats =====

pub fn is_up_in(sys_class_net: &Path, iface: &str) -> bool {
    if check_iface(iface).is_err() {
        return false;
    }
    sys_class_net.join(iface).exists()
}

pub fn stats_in(sys_class_net: &Path, iface: &str) -> (u64, u64) {
    if check_iface(iface).is_err() {
        return (0, 0);
    }
    let stats_dir = sys_class_net.join(iface).join("statistics");
    let read_counter = |name: &str| -> u64 {
        fs::read_to_string(stats_dir.join(name))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    (read_counter("rx_bytes"), read_counter("tx_bytes"))
}

pub fn is_up(iface: &str) -> bool {
    is_up_in(Path::new(SYS_CLASS_NET), iface)
}

pub fn stats(iface: &str) -> (u64, u64) {
    stats_in(Path::new(SYS_CLASS_NET), iface)
}

pub fn operation_failure_message(action: &str, err: &TunnelError) -> String {
    match err {
        TunnelError::StackVersion(msg) => msg.clone(),
        TunnelError::PermissionDenied(_) => format!(
            "{action} failed: permission was denied. Run install-system.sh and try again."
        ),
        TunnelError::Failed(_) => {
            format!("{action} failed. Check your VPN settings and try again.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use tempfile::tempdir;

    static PROBE_TEST_LOCK: Mutex<()> = Mutex::new(());

    const AWG20_CONF: &str = "\
[Interface]
PrivateKey = client-private-key
Address = 10.8.1.26/32, fd00::26/128
Jc = 4
S3 = 41
S4 = 4
H1 = 1406335250-2044199808

[Peer]
PublicKey = server-public-key
AllowedIPs = 0.0.0.0/0, ::/0
Endpoint = 77.91.77.26:46895
";

    const AWG31_CONF: &str = "\
[Interface]
PrivateKey = client-private-key
Address = 10.8.1.26/32
Jc = 5
S1 = 88
S2 = 104
S3 = 41
S4 = 12
H1 = 1
H2 = 2
H3 = 3
H4 = 4
HeaderProtectionKey = aGVhZGVyLXByb3RlY3Rpb24ta2V5LTMyLWJ5dGVzIQ=
ContentPaddingAddition = 10-100
RandomTrailers = on
DisableCookies = on

[Peer]
PublicKey = server-public-key
AllowedIPs = 0.0.0.0/0, ::/0
Endpoint = 31.77.183.118:43195
";

    fn fake_probe<'a>(
        versions: &'a [(&'a str, &'a str)],
        calls: Option<&'a Mutex<Vec<String>>>,
    ) -> impl Fn(&str) -> Option<(u32, u32)> + 'a {
        move |binary: &str| {
            if let Some(c) = calls {
                c.lock().expect("lock").push(binary.to_string());
            }
            versions
                .iter()
                .find(|(b, _)| *b == binary)
                .and_then(|(_, out)| parse_version_pair(out))
        }
    }

    #[test]
    fn test_check_iface_validation() {
        assert!(check_iface("awg0").is_ok());
        assert!(check_iface("my-vpn_1").is_ok());
        assert!(check_iface("123456789012345").is_ok());
        assert!(check_iface("").is_err());
        assert!(check_iface("1234567890123456").is_err());
        assert!(check_iface("awg0;rm").is_err());
        assert!(check_iface("../awg0").is_err());
    }

    #[test]
    fn test_preflight_passes_on_a_current_stack() {
        let _guard = PROBE_TEST_LOCK.lock().expect("lock");
        reset_stack_probe_cache();
        let current = [
            ("awg", "amneziawg-tools v3.1.20260812 - https://amnezia.org\n"),
            ("amneziawg-go", "amneziawg-go v3.1.20260828\n"),
        ];
        assert!(preflight_with(AWG31_CONF, || false, fake_probe(&current, None)).is_ok());
        reset_stack_probe_cache();
    }

    #[test]
    fn test_preflight_rejects_stale_stack_for_v3_profile() {
        let _guard = PROBE_TEST_LOCK.lock().expect("lock");
        reset_stack_probe_cache();
        let stale = [
            ("awg", "amneziawg-tools v3.0.20260730 - https://amnezia.org\n"),
            ("amneziawg-go", "amneziawg-go v0.2.18\n"),
        ];
        let err = preflight_with(AWG31_CONF, || false, fake_probe(&stale, None)).unwrap_err();
        assert!(matches!(err, TunnelError::StackVersion(_)));
        let msg = err.to_string();
        assert!(msg.contains("3.1"));
        assert!(msg.contains("amneziawg-tools"));
        assert!(msg.contains("amneziawg-go"));
        assert!(msg.contains("v3.0"));
        assert!(msg.contains("v0.2"));
        reset_stack_probe_cache();
    }

    #[test]
    fn test_preflight_reports_a_missing_binary() {
        let _guard = PROBE_TEST_LOCK.lock().expect("lock");
        reset_stack_probe_cache();
        let err = preflight_with(AWG31_CONF, || false, fake_probe(&[], None)).unwrap_err();
        assert!(matches!(err, TunnelError::StackVersion(_)));
        assert!(err.to_string().contains("not found"));
        reset_stack_probe_cache();
    }

    #[test]
    fn test_preflight_ignores_old_stack_for_awg2_profile() {
        let _guard = PROBE_TEST_LOCK.lock().expect("lock");
        reset_stack_probe_cache();
        let stale = [
            ("awg", "amneziawg-tools v3.0.20260730\n"),
            ("amneziawg-go", "amneziawg-go v0.2.18\n"),
        ];
        assert!(preflight_with(AWG20_CONF, || false, fake_probe(&stale, None)).is_ok());
        reset_stack_probe_cache();
    }

    #[test]
    fn test_preflight_skips_go_when_kernel_module_is_loaded() {
        let _guard = PROBE_TEST_LOCK.lock().expect("lock");
        reset_stack_probe_cache();
        let calls = Mutex::new(Vec::new());
        let current = [("awg", "amneziawg-tools v3.1.20260812\n")];
        assert!(preflight_with(AWG31_CONF, || true, fake_probe(&current, Some(&calls))).is_ok());
        assert_eq!(*calls.lock().expect("lock"), vec!["awg".to_string()]);
        reset_stack_probe_cache();
    }

    #[test]
    fn test_stack_probe_is_cached_for_the_session() {
        let _guard = PROBE_TEST_LOCK.lock().expect("lock");
        reset_stack_probe_cache();
        let calls = Mutex::new(Vec::new());
        let current = [
            ("awg", "amneziawg-tools v3.1.20260812\n"),
            ("amneziawg-go", "amneziawg-go v3.1.20260828\n"),
        ];
        for _ in 0..3 {
            assert!(preflight_with(AWG31_CONF, || false, fake_probe(&current, Some(&calls))).is_ok());
        }
        let mut recorded = calls.lock().expect("lock").clone();
        recorded.sort();
        assert_eq!(recorded, vec!["amneziawg-go".to_string(), "awg".to_string()]);
        reset_stack_probe_cache();
    }

    #[test]
    fn test_install_payload_plain_and_multipart() {
        assert_eq!(
            build_install_payload("[Interface]\n", "", ""),
            "[Interface]\n"
        );
        assert_eq!(
            build_install_payload("[Interface]\n", "up\n", "down\n"),
            "AMZCONF\n[Interface]\nAMZPOSTUP\nup\nAMZPOSTDOWN\ndown\n"
        );
    }

    #[test]
    fn test_install_conf_runs_preflight_before_touching_the_helper() {
        let _guard = PROBE_TEST_LOCK.lock().expect("lock");
        reset_stack_probe_cache();
        let stale = [
            ("awg", "amneziawg-tools v3.0.20260730\n"),
            ("amneziawg-go", "amneziawg-go v0.2.18\n"),
        ];
        let mut helper_called = false;
        let err = install_conf_with(
            "awg0",
            AWG31_CONF,
            "",
            "",
            |conf| preflight_with(conf, || false, fake_probe(&stale, None)),
            |_, _| {
                helper_called = true;
                Ok(String::new())
            },
        )
        .unwrap_err();
        assert!(matches!(err, TunnelError::StackVersion(_)));
        assert!(!helper_called);
        reset_stack_probe_cache();
    }

    #[test]
    fn test_sysfs_is_up_and_stats() {
        let dir = tempdir().expect("tempdir");
        assert!(!is_up_in(dir.path(), "awg0"));
        assert_eq!(stats_in(dir.path(), "awg0"), (0, 0));

        let stats_dir = dir.path().join("awg0").join("statistics");
        fs::create_dir_all(&stats_dir).expect("mkdir");
        fs::write(stats_dir.join("rx_bytes"), "12345\n").expect("rx");
        fs::write(stats_dir.join("tx_bytes"), "67890\n").expect("tx");

        assert!(is_up_in(dir.path(), "awg0"));
        assert_eq!(stats_in(dir.path(), "awg0"), (12345, 67890));
        assert!(!is_up_in(dir.path(), "../bad"));
        assert_eq!(stats_in(dir.path(), "../bad"), (0, 0));
    }

    #[test]
    fn test_status_cache_probes_link_state_in_a_worker() {
        let cache = TunnelStatusCache::new();
        let (started_tx, started_rx) = mpsc::channel();
        let (allow_tx, allow_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let allow_rx = Arc::new(Mutex::new(Some(allow_rx)));
        let main_thread = std::thread::current().id();
        let probe_thread = Arc::new(Mutex::new(None));
        let probe_thread_clone = Arc::clone(&probe_thread);

        let started = cache.refresh_with(
            vec!["awg0".to_string()],
            move |_iface| {
                *probe_thread_clone.lock().expect("lock") = Some(std::thread::current().id());
                let _ = started_tx.send(());
                if let Some(rx) = allow_rx.lock().expect("lock").take() {
                    let _ = rx.recv_timeout(Duration::from_secs(2));
                }
                TunnelStatus {
                    up: true,
                    rx: 11,
                    tx: 22,
                }
            },
            move || {
                let _ = ready_tx.send(());
            },
        );
        assert!(started);
        started_rx.recv_timeout(Duration::from_secs(2)).expect("probe started");

        // Concurrent refresh while probe is in flight is coalesced.
        assert!(!cache.refresh_with(
            vec!["awg0".to_string()],
            |_| TunnelStatus::default(),
            || {}
        ));

        // Caller stays unblocked and sees previous state while probing.
        assert!(!cache.get("awg0").up);
        assert_ne!(*probe_thread.lock().expect("lock"), Some(main_thread));

        let _ = allow_tx.send(());
        ready_rx.recv_timeout(Duration::from_secs(2)).expect("status ready");

        let status = cache.get("awg0");
        assert!(status.up);
        assert_eq!(status.rx, 11);
        assert_eq!(status.tx, 22);
    }

    #[test]
    fn test_run_with_timeout_does_not_hang_on_inherited_pipes() {
        let start = Instant::now();
        let out = run_with_timeout(
            "sh",
            &["-c", "(sleep 5) & echo done"],
            None,
            Duration::from_secs(5),
        )
        .expect("spawn sh");
        assert!(!out.timed_out);
        assert_eq!(out.code, Some(0));
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "run_with_timeout blocked on inherited pipe FD: {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn test_operation_failure_message() {
        let stack = TunnelError::StackVersion("too old".into());
        assert_eq!(operation_failure_message("Connect", &stack), "too old");

        let denied = TunnelError::PermissionDenied("sudo".into());
        assert!(operation_failure_message("Connect", &denied).contains("install-system.sh"));

        let failed = TunnelError::Failed("boom".into());
        assert!(operation_failure_message("Disconnect", &failed).contains("Disconnect failed."));
    }
}
