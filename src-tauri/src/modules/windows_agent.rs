use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSnapshot {
    pub os: &'static str,
    pub arch: &'static str,
    pub family: &'static str,
    pub data_dir: String,
    pub db_path: String,
}

/// Safe read-only Windows system boundary.
/// Arbitrary shell execution is intentionally absent in Milestone 1.
pub struct WindowsAgent;

impl WindowsAgent {
    pub fn snapshot(data_dir: &str, db_path: &str) -> SystemSnapshot {
        SystemSnapshot {
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            family: std::env::consts::FAMILY,
            data_dir: data_dir.to_string(),
            db_path: db_path.to_string(),
        }
    }
}
