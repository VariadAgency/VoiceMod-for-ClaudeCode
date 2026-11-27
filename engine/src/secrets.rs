//! API keys in the system's own password store, and the clipboard for adding one.
//!
//! macOS: the login keychain, through `/usr/bin/security` (no access prompts, the key travels on stdin).
//! Windows: the Credential Manager, as a generic credential named after the service.

#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};

#[cfg(target_os = "macos")]
use std::io::Write;

pub fn available() -> bool {
    cfg!(any(target_os = "macos", windows))
}

#[cfg(target_os = "macos")]
pub fn get(service: &str) -> Option<String> {
    let out = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-a", &crate::paths::account(), "-s", service, "-w"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let key = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !key.is_empty()).then_some(key)
}

#[cfg(target_os = "macos")]
pub fn exists(service: &str) -> bool {
    Command::new("/usr/bin/security")
        .args(["find-generic-password", "-a", &crate::paths::account(), "-s", service])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "macos")]
pub fn set(service: &str, label: &str, value: &str) -> bool {
    // `security -i` reads the command from stdin, so the key never appears in a process list
    let command = format!(
        "add-generic-password -a \"{}\" -s \"{service}\" -l \"{label}\" -U -w \"{value}\"\n",
        crate::paths::account()
    );
    let Ok(mut child) = Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(command.as_bytes());
    }
    child.wait().is_ok_and(|s| s.success()) && get(service).as_deref() == Some(value)
}

#[cfg(target_os = "macos")]
#[cfg_attr(not(test), allow(dead_code))]
pub fn delete(service: &str) {
    let _ = Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-a", &crate::paths::account(), "-s", service])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub fn get(service: &str) -> Option<String> {
    use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
    let target = wide(service);
    let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: CredReadW fills `cred` on success; it is read once and released with CredFree.
    let blob = unsafe {
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) == 0 || cred.is_null() {
            return None;
        }
        let c = &*cred;
        let blob = if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
            Vec::new() // a credential without a password
        } else {
            std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
        };
        CredFree(cred as *const _);
        blob
    };
    // entries made in the Windows dialog are UTF-16; anything else is read as UTF-8
    let key = if blob.len() % 2 == 0 && blob.iter().skip(1).step_by(2).all(|b| *b == 0) {
        let units: Vec<u16> = blob.chunks(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&blob).to_string()
    };
    let key = key.trim().to_string();
    (!key.is_empty()).then_some(key)
}

#[cfg(windows)]
pub fn exists(service: &str) -> bool {
    get(service).is_some()
}

#[cfg(windows)]
pub fn set(service: &str, label: &str, value: &str) -> bool {
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW,
    };
    let mut target = wide(service);
    let mut comment = wide(label);
    let mut user = wide(&crate::paths::account());
    let mut blob: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let cred = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        Comment: comment.as_mut_ptr(),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: user.as_mut_ptr(),
        ..Default::default()
    };
    // SAFETY: every pointer in `cred` points into a buffer that lives until after the call.
    let ok = unsafe { CredWriteW(&cred, 0) } != 0;
    ok && get(service).as_deref() == Some(value)
}

#[cfg(windows)]
#[cfg_attr(not(test), allow(dead_code))]
pub fn delete(service: &str) {
    use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};
    let target = wide(service);
    // SAFETY: the target string is null-terminated and outlives the call.
    unsafe {
        CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0);
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn get(_service: &str) -> Option<String> {
    None
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn exists(_service: &str) -> bool {
    false
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn set(_service: &str, _label: &str, _value: &str) -> bool {
    false
}
#[cfg(not(any(target_os = "macos", windows)))]
#[allow(dead_code)]
pub fn delete(_service: &str) {}

// ---------- clipboard ----------

pub fn clipboard_get() -> String {
    #[cfg(target_os = "macos")]
    let out = Command::new("/usr/bin/pbpaste").output();
    #[cfg(windows)]
    let out = crate::providers::powershell("Get-Clipboard -Raw", None, std::time::Duration::from_secs(15));
    #[cfg(not(any(target_os = "macos", windows)))]
    let out: std::io::Result<std::process::Output> = Err(std::io::ErrorKind::Unsupported.into());
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim_start_matches('\u{feff}').to_string()).unwrap_or_default()
}

pub fn clipboard_clear() {
    #[cfg(target_os = "macos")]
    {
        if let Ok(mut child) = Command::new("/usr/bin/pbcopy").stdin(Stdio::piped()).spawn() {
            drop(child.stdin.take());
            let _ = child.wait();
        }
    }
    #[cfg(windows)]
    {
        let _ = crate::providers::powershell("Set-Clipboard -Value ' '", None, std::time::Duration::from_secs(15));
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes to the real password store; run with --ignored"]
    fn a_key_survives_a_round_trip() {
        let service = "voice-mod-selftest";
        assert!(set(service, "Voice Mod (test)", "voice-mod-selftest-value-42"));
        assert!(exists(service));
        assert_eq!(get(service).as_deref(), Some("voice-mod-selftest-value-42"));
        delete(service);
        assert!(!exists(service));
    }
}
