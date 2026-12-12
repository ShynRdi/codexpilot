use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::process::Child;

use super::config::ProcessOwnership;

#[derive(Clone, Default)]
pub struct ProcessSupervisor {
    children: Arc<Mutex<HashMap<String, Child>>>,
}

impl ProcessSupervisor {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn insert(
        &self,
        resource_id: String,
        child: Child,
        executable: &str,
        args: &[String],
    ) -> anyhow::Result<ProcessOwnership> {
        let pid = child
            .id()
            .ok_or_else(|| anyhow::anyhow!("owned provider process has no PID"))?;
        let ownership = ProcessOwnership {
            owner_token: random_token()?,
            pid,
            start_identity: process_start_identity(pid)?,
            executable: executable.to_owned(),
            args: args.to_vec(),
        };
        self.children
            .lock()
            .map_err(|_| anyhow::anyhow!("connectivity supervisor unavailable"))?
            .insert(resource_id, child);
        Ok(ownership)
    }
    pub async fn stop(&self, resource_id: &str) -> anyhow::Result<bool> {
        let mut child = self
            .children
            .lock()
            .map_err(|_| anyhow::anyhow!("connectivity supervisor unavailable"))?
            .remove(resource_id);
        if let Some(ref mut child) = child {
            child.kill().await?;
            let _ = child.wait().await;
            return Ok(true);
        }
        Ok(false)
    }

    pub async fn stop_owned(&self, ownership: &ProcessOwnership) -> anyhow::Result<bool> {
        let mut matched = false;
        for _ in 0..10 {
            if matches_process(ownership).unwrap_or(false) {
                matched = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        if !matched {
            return Ok(false);
        }
        terminate_process(ownership).await
    }
}

fn random_token() -> anyhow::Result<String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|error| anyhow::anyhow!("OS randomness failed: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn process_start_identity(pid: u32) -> anyhow::Result<String> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let fields = stat
        .rsplit_once(')')
        .map(|(_, rest)| rest.split_whitespace().collect::<Vec<_>>())
        .ok_or_else(|| anyhow::anyhow!("invalid process stat for {pid}"))?;
    fields
        .get(19)
        .map(|value| (*value).to_owned())
        .ok_or_else(|| anyhow::anyhow!("process start identity unavailable for {pid}"))
}

#[cfg(target_os = "macos")]
fn process_start_identity(pid: u32) -> anyhow::Result<String> {
    let output = std::process::Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "lstart="])
        .output()?;
    if !output.status.success() {
        anyhow::bail!("could not inspect process {pid}");
    }
    let identity = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if identity.is_empty() {
        anyhow::bail!("process start identity unavailable for {pid}");
    }
    Ok(identity)
}

#[cfg(windows)]
fn process_start_identity(pid: u32) -> anyhow::Result<String> {
    use std::mem::MaybeUninit;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    let mut created = MaybeUninit::<FILETIME>::uninit();
    let mut exited = MaybeUninit::<FILETIME>::uninit();
    let mut kernel = MaybeUninit::<FILETIME>::uninit();
    let mut user = MaybeUninit::<FILETIME>::uninit();
    let result = unsafe {
        GetProcessTimes(
            handle,
            created.as_mut_ptr(),
            exited.as_mut_ptr(),
            kernel.as_mut_ptr(),
            user.as_mut_ptr(),
        )
    };
    if result == 0 {
        unsafe { CloseHandle(handle) };
        return Err(std::io::Error::last_os_error().into());
    }
    let value = unsafe { created.assume_init() };
    unsafe { CloseHandle(handle) };
    Ok(format!("{}:{}", value.dwHighDateTime, value.dwLowDateTime))
}

#[cfg(not(any(unix, windows)))]
fn process_start_identity(_pid: u32) -> anyhow::Result<String> {
    anyhow::bail!("process creation identity is unsupported on this platform")
}

#[cfg(all(unix, not(target_os = "macos")))]
fn matches_process(ownership: &ProcessOwnership) -> anyhow::Result<bool> {
    if process_start_identity(ownership.pid)? != ownership.start_identity {
        return Ok(false);
    }
    let cmdline = std::fs::read(format!("/proc/{}/cmdline", ownership.pid))?;
    let command = cmdline
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect::<Vec<_>>();
    let executable_matches = command.first().is_some_and(|value| {
        std::path::Path::new(value).file_name()
            == std::path::Path::new(&ownership.executable).file_name()
    });
    Ok(executable_matches && command.get(1..) == Some(ownership.args.as_slice()))
}

#[cfg(target_os = "macos")]
fn matches_process(ownership: &ProcessOwnership) -> anyhow::Result<bool> {
    if process_start_identity(ownership.pid)? != ownership.start_identity {
        return Ok(false);
    }
    let output = std::process::Command::new("ps")
        .args(["-p", &ownership.pid.to_string(), "-o", "command="])
        .output()?;
    if !output.status.success() {
        return Ok(false);
    }
    let command = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let mut parts = command.split_whitespace();
    let executable = parts.next().unwrap_or_default();
    let executable_matches = std::path::Path::new(executable).file_name()
        == std::path::Path::new(&ownership.executable).file_name();
    let args = parts.map(str::to_owned).collect::<Vec<_>>();
    Ok(executable_matches && args == ownership.args)
}

#[cfg(windows)]
fn matches_process(ownership: &ProcessOwnership) -> anyhow::Result<bool> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    };
    if process_start_identity(ownership.pid)? != ownership.start_identity {
        return Ok(false);
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, ownership.pid) };
    if handle.is_null() {
        return Ok(false);
    }
    let mut buffer = vec![0_u16; 32_768];
    let mut length = buffer.len() as u32;
    let result = unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length) };
    let image = (result != 0).then(|| OsString::from_wide(&buffer[..length as usize]));
    unsafe { CloseHandle(handle) };
    Ok(image.is_some_and(|value| {
        std::path::Path::new(&value).file_name()
            == std::path::Path::new(&ownership.executable).file_name()
    }))
}

#[cfg(not(any(unix, windows)))]
fn matches_process(_ownership: &ProcessOwnership) -> anyhow::Result<bool> {
    Ok(false)
}

#[cfg(unix)]
async fn terminate_process(ownership: &ProcessOwnership) -> anyhow::Result<bool> {
    let status = tokio::process::Command::new("kill")
        .args(["-TERM", &ownership.pid.to_string()])
        .status()
        .await?;
    if !status.success() {
        return Ok(false);
    }
    for _ in 0..50 {
        if !matches_process(ownership).unwrap_or(false) {
            return Ok(true);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Ok(false)
}

#[cfg(windows)]
async fn terminate_process(ownership: &ProcessOwnership) -> anyhow::Result<bool> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::{
            OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        },
    };
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
            0,
            ownership.pid,
        )
    };
    if handle.is_null() || !matches_process(ownership)? {
        if !handle.is_null() {
            unsafe { CloseHandle(handle) };
        }
        return Ok(false);
    }
    let terminated = unsafe { TerminateProcess(handle, 1) } != 0;
    let waited = if terminated {
        unsafe { WaitForSingleObject(handle, 5_000) == WAIT_OBJECT_0 }
    } else {
        false
    };
    unsafe { CloseHandle(handle) };
    Ok(terminated && waited)
}

#[cfg(not(any(unix, windows)))]
async fn terminate_process(_ownership: &ProcessOwnership) -> anyhow::Result<bool> {
    Ok(false)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn later_manager_can_stop_only_the_verified_owned_process() {
        let child = tokio::process::Command::new("sleep")
            .arg("30")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let first = ProcessSupervisor::new();
        let owner = first
            .insert(
                "cloudflare-fixture".to_owned(),
                child,
                "sleep",
                &["30".to_owned()],
            )
            .unwrap();
        drop(first);

        let later = ProcessSupervisor::new();
        assert!(later.stop_owned(&owner).await.unwrap());
        assert!(!later.stop_owned(&owner).await.unwrap());
    }
}
