use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitMode {
    #[default]
    All,
    Whitelist,
    Blacklist,
}

impl SplitMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Whitelist => "whitelist",
            Self::Blacklist => "blacklist",
        }
    }

    pub fn display_label(&self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Whitelist => "Whitelist",
            Self::Blacklist => "Blacklist",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HeaderVal {
    Int(i64),
    Str(String),
}

impl std::fmt::Display for HeaderVal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Int(n) => write!(f, "{n}"),
            Self::Str(s) => f.write_str(s),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwgVersion {
    V1_0,
    V1_5,
    V2,
    V3_1,
}

impl AwgVersion {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::V1_0 => "1.0",
            Self::V1_5 => "1.5",
            Self::V2 => "2",
            Self::V3_1 => "3.1",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::V1_0 => "AWG 1.0",
            Self::V1_5 => "AWG 1.5",
            Self::V2 => "AWG 2.0",
            Self::V3_1 => "AWG 3.1",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildResult {
    pub conf: String,
    pub postup: String,
    pub postdown: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub host: String,
    pub port: u16,
    #[serde(deserialize_with = "deserialize_dns")]
    pub dns: [String; 2],
    pub conf: String,
    pub raw: Value,

    pub mtu: u32,
    pub persistent_keepalive: u32,
    pub jc: Option<i64>,
    pub jmin: Option<i64>,
    pub jmax: Option<i64>,
    pub s1: Option<i64>,
    pub s2: Option<i64>,
    pub h1: Option<HeaderVal>,
    pub h2: Option<HeaderVal>,
    pub h3: Option<HeaderVal>,
    pub h4: Option<HeaderVal>,

    pub split_mode: SplitMode,
    pub split_list: String,
    pub kill_switch: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            host: String::new(),
            port: 51820,
            dns: [String::new(), String::new()],
            conf: String::new(),
            raw: Value::Object(serde_json::Map::new()),
            mtu: 0,
            persistent_keepalive: 0,
            jc: None,
            jmin: None,
            jmax: None,
            s1: None,
            s2: None,
            h1: None,
            h2: None,
            h3: None,
            h4: None,
            split_mode: SplitMode::All,
            split_list: String::new(),
            kill_switch: false,
        }
    }
}

impl Profile {
    pub fn host_port(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

fn deserialize_dns<'de, D>(deserializer: D) -> Result<[String; 2], D::Error>
where
    D: Deserializer<'de>,
{
    let items: Option<Vec<Option<String>>> = Option::deserialize(deserializer)?;
    let mut out = [String::new(), String::new()];
    if let Some(items) = items {
        for (idx, item) in items.into_iter().take(2).enumerate() {
            if let Some(val) = item {
                out[idx] = val;
            }
        }
    }
    Ok(out)
}
