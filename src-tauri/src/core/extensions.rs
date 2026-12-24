//! Admission policy for compiled-in source extensions. Manifests are metadata,
//! never file names, downloadable programs, command lines or grants of authority.
use crate::domain::Res;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    Builtin,
    Manual,
    Reserved,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Permissions {
    network: String,
    database: bool,
    personal_profile: bool,
    model: bool,
    application: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    api_version: u8,
    pub mode: Mode,
    runtime: String,
    capabilities: Vec<String>,
    permissions: Permissions,
    timeout_seconds: u64,
    summary: String,
}

impl Manifest {
    pub fn parse(raw: &str, id: &str, expected: Mode) -> Res<Self> {
        let m: Self = serde_json::from_str(raw).map_err(|_| format!("{id} 扩展声明无效"))?;
        let p = &m.permissions;
        let valid = m.api_version == 1
            && m.id == id
            && m.mode == expected
            && !m.name.trim().is_empty()
            && !m.version.trim().is_empty()
            && !p.database
            && !p.personal_profile
            && !p.model
            && !p.application;
        let policy = match expected {
            Mode::Builtin => {
                m.runtime == "native-page"
                    && m.capabilities.len() == 1
                    && m.capabilities[0] == "jobs.page.read"
                    && p.network == "public-same-origin"
                    && (1..=95).contains(&m.timeout_seconds)
            }
            Mode::Manual | Mode::Reserved => {
                m.runtime == "none"
                    && m.capabilities.is_empty()
                    && p.network == "none"
                    && m.timeout_seconds == 0
            }
        };
        if !valid || !policy {
            return Err(format!("{id} 的版本、能力或权限不符合宿主要求，已停用"));
        }
        Ok(m)
    }

    pub fn page_timeout(&self) -> Res<std::time::Duration> {
        if self.mode != Mode::Builtin {
            return Err("该来源没有自动采集权限，请人工核查".into());
        }
        Ok(std::time::Duration::from_secs(self.timeout_seconds))
    }
}
