use anyhow::{Context, Result};
use serde::Serialize;
use std::{env, path::PathBuf};

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub native_home: PathBuf,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformSnapshot {
    pub os: &'static str,
    pub architecture: &'static str,
    pub service_manager: &'static str,
    pub native_transport: &'static str,
    pub paths: ApplicationPaths,
}

pub fn application_paths() -> Result<ApplicationPaths> {
    let home = home_dir()?;
    let config_dir = if let Some(value) = env::var_os("XDG_CONFIG_HOME") {
        PathBuf::from(value).join("codexpilot")
    } else if cfg!(target_os = "windows") {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
            .join("CodexPilot")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/CodexPilot")
    } else {
        home.join(".config/codexpilot")
    };
    let data_dir = if let Some(value) = env::var_os("XDG_DATA_HOME") {
        PathBuf::from(value).join("codexpilot")
    } else if cfg!(target_os = "windows") {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Local"))
            .join("CodexPilot")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/CodexPilot")
    } else {
        home.join(".local/share/codexpilot")
    };
    let cache_dir = if let Some(value) = env::var_os("XDG_CACHE_HOME") {
        PathBuf::from(value).join("codexpilot")
    } else if cfg!(target_os = "windows") {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Local"))
            .join("CodexPilot/Cache")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Caches/CodexPilot")
    } else {
        home.join(".cache/codexpilot")
    };
    let native_home = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"));
    Ok(ApplicationPaths {
        config_dir,
        data_dir,
        cache_dir,
        native_home,
    })
}

pub fn default_config_path() -> Result<PathBuf> {
    Ok(application_paths()?.config_dir.join("config.json"))
}

pub fn default_native_endpoint() -> Result<PathBuf> {
    if let Some(value) = env::var_os("CODEXPILOT_NATIVE_ENDPOINT") {
        return Ok(PathBuf::from(value));
    }
    let paths = application_paths()?;
    if cfg!(target_os = "windows") {
        Ok(PathBuf::from(r"\\.\pipe\codex-app-server"))
    } else {
        Ok(paths
            .native_home
            .join("app-server-control/app-server-control.sock"))
    }
}

pub fn snapshot() -> Result<PlatformSnapshot> {
    Ok(PlatformSnapshot {
        os: env::consts::OS,
        architecture: env::consts::ARCH,
        service_manager: service_manager(),
        native_transport: crate::transport::kind(),
        paths: application_paths()?,
    })
}

fn service_manager() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows-service-or-user-process"
    } else if cfg!(target_os = "macos") {
        "launchd"
    } else {
        "systemd-user-or-user-process"
    }
}

fn home_dir() -> Result<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .context("HOME or USERPROFILE is required to resolve application paths")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_uses_current_target_metadata() {
        let value = snapshot().unwrap();
        assert!(!value.os.is_empty());
        assert!(!value.architecture.is_empty());
        assert!(!value.paths.config_dir.as_os_str().is_empty());
    }

    #[test]
    fn endpoint_override_is_not_empty() {
        let path = default_native_endpoint().unwrap();
        assert!(!path.as_os_str().is_empty());
    }
}
