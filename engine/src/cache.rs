//! The 24-hour audio cache, usage counting and the diagnostic log.

use crate::config::Profile;
use crate::paths::paths;
use crate::text::normalized;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const KEEP: Duration = Duration::from_secs(24 * 3600);

/// What is stored next to each clip.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Meta {
    pub file: String,
    pub text: String,
    pub provider: String,
    pub voice: String,
    pub model: String,
    pub starts: Vec<f64>,
    pub ends: Vec<f64>,
    pub duration: f64,
    pub cost: u64,
    pub unit: String,
}

/// A part of a cached clip, in seconds.
pub struct Excerpt {
    pub path: PathBuf,
    pub from: f64,
    pub to: f64,
}

pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// Short diagnostics: counts and names only, never text or key material.
pub fn log(line: &str) {
    if cfg!(test) {
        return; // unit tests never touch the real log
    }
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(paths().log()) {
        let _ = writeln!(f, "{stamp} {line}");
    }
}

pub fn prune() {
    let now = SystemTime::now();
    let old = |path: &Path, age: Duration| {
        std::fs::metadata(path)
            .and_then(|m| m.modified())
            .map(|t| now.duration_since(t).unwrap_or_default() > age)
            .unwrap_or(false)
    };
    if let Ok(entries) = std::fs::read_dir(&paths().audio) {
        for entry in entries.flatten() {
            if old(&entry.path(), KEEP) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    // the log is kept short
    if std::fs::metadata(paths().log()).is_ok_and(|m| m.len() > 512 * 1024) {
        let _ = std::fs::rename(paths().log(), paths().cache.join("log.old.txt"));
    }
    if let Ok(entries) = std::fs::read_dir(&paths().cache) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            // leftovers of an interrupted system voice (on Windows the .txt holds the text)
            if name.starts_with("system-") && old(&entry.path(), Duration::from_secs(600)) {
                let _ = std::fs::remove_file(entry.path());
                continue;
            }
            if name.starts_with("player-") && name.ends_with(".ctl") && old(&entry.path(), Duration::from_secs(3600)) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

pub fn key(text: &str, prof: &Profile) -> String {
    let raw = [prof.provider.as_str(), &prof.voice, &prof.model, &prof.extra, text].join("|");
    Sha256::digest(raw.as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect()
}

fn read_meta(path: &Path) -> Option<Meta> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

pub fn lookup(text: &str, prof: &Profile) -> Option<(PathBuf, Meta)> {
    let meta = read_meta(&paths().audio.join(format!("{}.json", key(text, prof))))?;
    let path = paths().audio.join(&meta.file);
    path.is_file().then_some((path, meta))
}

pub fn store(text: &str, prof: &Profile, audio: &[u8], ext: &str, mut meta: Meta) -> std::io::Result<(PathBuf, Meta)> {
    std::fs::create_dir_all(&paths().audio)?;
    let key = key(text, prof);
    let path = paths().audio.join(format!("{key}.{ext}"));
    std::fs::write(&path, audio)?;
    if meta.duration <= 0.0 {
        meta.duration = crate::audio::duration(&path).unwrap_or(0.0);
    }
    meta.file = format!("{key}.{ext}");
    meta.provider = prof.provider.clone();
    meta.voice = prof.voice.clone();
    meta.model = prof.model.clone();
    write_atomic(&paths().audio.join(format!("{key}.json")), &serde_json::to_string(&meta).unwrap_or_default())?;
    Ok((path, meta))
}

/// Finds a selected passage in a cached answer that has timestamps.
pub fn excerpt(selection: &str, prof: &Profile) -> Option<Excerpt> {
    let (target, _) = normalized(selection);
    if target.len() < 6 {
        return None;
    }
    let mut metas: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(&paths().audio)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    metas.sort_by_key(|m| std::cmp::Reverse(m.0));
    for (_, meta_path) in metas {
        let Some(meta) = read_meta(&meta_path) else { continue };
        if meta.starts.is_empty()
            || meta.provider != prof.provider
            || meta.voice != prof.voice
            || meta.model != prof.model
        {
            continue;
        }
        let (whole, pos) = normalized(&meta.text);
        let Some(k) = whole.windows(target.len()).position(|w| w == target.as_slice()) else { continue };
        let (i, j) = (pos[k], pos[k + target.len() - 1]);
        if j >= meta.ends.len() || i >= meta.starts.len() {
            continue;
        }
        let chars: Vec<char> = meta.text.chars().collect();
        let mut to = meta.ends[j] + 0.15;
        if j + 1 < meta.ends.len() && chars.get(j + 1).is_some_and(|c| ".!?,:;".contains(*c)) {
            to = meta.ends[j + 1] + 0.15; // keep the closing punctuation
        }
        let path = paths().audio.join(&meta.file);
        if path.is_file() {
            return Some(Excerpt { path, from: (meta.starts[i] - 0.05).max(0.0), to: to.min(meta.duration) });
        }
    }
    None
}

pub fn cancel_marker(token: &str) -> PathBuf {
    let clean: String =
        token.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(64).collect();
    paths().audio.join(format!("cancel-{clean}"))
}

// ---------- usage ----------

type Usage = BTreeMap<String, BTreeMap<String, u64>>;

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn read_usage() -> Usage {
    std::fs::read_to_string(paths().usage()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn usage_today(provider: &str) -> u64 {
    read_usage().get(&today()).and_then(|d| d.get(provider)).copied().unwrap_or(0)
}

pub fn book_usage(provider: &str, amount: u64) {
    let mut data = read_usage();
    *data.entry(today()).or_default().entry(provider.to_string()).or_default() += amount;
    let oldest = (chrono::Local::now() - chrono::Duration::days(40)).format("%Y-%m-%d").to_string();
    data.retain(|day, _| *day >= oldest);
    let _ = write_atomic(&paths().usage(), &serde_json::to_string(&data).unwrap_or_default());
}

/// Cost per minute of speech, measured from the cached clips of a provider.
pub fn cost_per_minute(provider: &str) -> f64 {
    let (mut cost, mut seconds) = (0u64, 0f64);
    if let Ok(entries) = std::fs::read_dir(&paths().audio) {
        for e in entries.flatten() {
            if e.path().extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            if let Some(m) = read_meta(&e.path()).filter(|m| m.provider == provider) {
                cost += m.cost;
                seconds += m.duration;
            }
        }
    }
    if seconds > 20.0 {
        cost as f64 / seconds * 60.0
    } else if provider == "elevenlabs" {
        220.0
    } else {
        900.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_key_matches_earlier_versions() {
        // keys must stay stable, or every cached clip would be generated (and paid) again
        let prof = Profile { provider: "elevenlabs".into(), voice: "v".into(), model: "m".into(), extra: "de".into() };
        assert_eq!(key("Hallo", &prof), "409a96da2feb810decdbbc2b8df8aa6d");
    }
}
