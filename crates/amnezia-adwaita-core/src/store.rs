use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::profile::Profile;

pub const APP_DIR_NAME: &str = "amnezia-adwaita";
pub const LEGACY_DIR_NAME: &str = "amneziette";

fn xdg_config_base() -> io::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    dirs::home_dir()
        .map(|h| h.join(".config"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "home directory not found"))
}

pub fn config_dir() -> io::Result<PathBuf> {
    let dir = xdg_config_base()?.join(APP_DIR_NAME);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn profiles_path() -> io::Result<PathBuf> {
    Ok(config_dir()?.join("profiles.json"))
}

pub fn load() -> io::Result<Vec<Profile>> {
    let base = xdg_config_base()?;
    load_from_base(&base)
}

pub fn save(profiles: &[Profile]) -> io::Result<()> {
    let base = xdg_config_base()?;
    save_to_base(&base, profiles)
}

/// Load profiles from an explicit XDG config base directory, falling back to legacy `amneziette`.
pub fn load_from_base(base: &Path) -> io::Result<Vec<Profile>> {
    let primary = base.join(APP_DIR_NAME).join("profiles.json");
    let path = if primary.exists() {
        primary
    } else {
        let legacy = base.join(LEGACY_DIR_NAME).join("profiles.json");
        if legacy.exists() {
            legacy
        } else {
            return Ok(Vec::new());
        }
    };

    let raw = fs::read_to_string(&path)?;
    serde_json::from_str(&raw).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Atomically save profiles under `<base>/amnezia-adwaita/profiles.json` with `0o600` permissions.
pub fn save_to_base(base: &Path, profiles: &[Profile]) -> io::Result<()> {
    let dir = base.join(APP_DIR_NAME);
    fs::create_dir_all(&dir)?;

    let target = dir.join("profiles.json");
    let tmp = dir.join("profiles.tmp");
    let data = serde_json::to_string_pretty(profiles)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.set_permissions(Permissions::from_mode(0o600))?;
        file.write_all(data.as_bytes())?;
        file.flush()?;
    }

    fs::rename(&tmp, &target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{HeaderVal, SplitMode};
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn save_and_load_roundtrip_with_0600_permissions() {
        let dir = tempdir().expect("tempdir");
        let profile = Profile {
            name: "Finland 3.1".into(),
            host: "31.77.183.118".into(),
            port: 43195,
            dns: ["1.1.1.1".into(), "1.0.0.1".into()],
            conf: "[Interface]\nPrivateKey = k\n".into(),
            raw: json!({"hostName": "31.77.183.118"}),
            mtu: 1420,
            persistent_keepalive: 25,
            jc: Some(5),
            jmin: Some(10),
            jmax: Some(50),
            s1: Some(88),
            s2: Some(104),
            h1: Some(HeaderVal::Int(1)),
            h2: Some(HeaderVal::Str("200-300".into())),
            h3: Some(HeaderVal::Int(3)),
            h4: Some(HeaderVal::Str("400-500".into())),
            split_mode: SplitMode::Blacklist,
            split_list: "192.168.1.0/24".into(),
            kill_switch: true,
        };

        save_to_base(dir.path(), std::slice::from_ref(&profile)).expect("save");

        let saved_path = dir.path().join(APP_DIR_NAME).join("profiles.json");
        let meta = fs::metadata(&saved_path).expect("metadata");
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);

        let loaded = load_from_base(dir.path()).expect("load");
        assert_eq!(loaded, vec![profile]);
    }

    #[test]
    fn load_falls_back_to_legacy_amneziette_and_prefers_new_path() {
        let dir = tempdir().expect("tempdir");
        let legacy_dir = dir.path().join(LEGACY_DIR_NAME);
        fs::create_dir_all(&legacy_dir).expect("create legacy dir");
        fs::write(
            legacy_dir.join("profiles.json"),
            r#"[{"name":"Legacy","host":"1.2.3.4","port":51820,"dns":["9.9.9.9",""],"conf":"c"}]"#,
        )
        .expect("write legacy");

        let loaded = load_from_base(dir.path()).expect("load legacy");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Legacy");

        let modern = Profile {
            name: "Modern".into(),
            host: "5.6.7.8".into(),
            ..Default::default()
        };
        save_to_base(dir.path(), &[modern]).expect("save modern");

        let loaded_modern = load_from_base(dir.path()).expect("load modern");
        assert_eq!(loaded_modern.len(), 1);
        assert_eq!(loaded_modern[0].name, "Modern");
    }

    #[test]
    fn load_ignores_unknown_keys_and_defaults_missing_keys() {
        let dir = tempdir().expect("tempdir");
        let app_dir = dir.path().join(APP_DIR_NAME);
        fs::create_dir_all(&app_dir).expect("create app dir");
        fs::write(
            app_dir.join("profiles.json"),
            r#"[{
                "name": "Compat",
                "host": "vpn.example",
                "dns": ["1.1.1.1"],
                "h1": 12345,
                "h2": "100-200",
                "future_field": {"nested": true}
            }]"#,
        )
        .expect("write compat");

        let loaded = load_from_base(dir.path()).expect("load compat");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Compat");
        assert_eq!(loaded[0].port, 51820);
        assert_eq!(loaded[0].dns, ["1.1.1.1".to_string(), String::new()]);
        assert_eq!(loaded[0].h1, Some(HeaderVal::Int(12345)));
        assert_eq!(loaded[0].h2, Some(HeaderVal::Str("100-200".into())));
        assert_eq!(loaded[0].split_mode, SplitMode::All);
        assert!(!loaded[0].kill_switch);
    }

    #[test]
    fn load_returns_empty_when_no_files_exist() {
        let dir = tempdir().expect("tempdir");
        let loaded = load_from_base(dir.path()).expect("load empty");
        assert!(loaded.is_empty());
    }
}
