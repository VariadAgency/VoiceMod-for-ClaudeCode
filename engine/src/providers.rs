//! Speech providers: ElevenLabs, OpenAI, a local OpenAI-compatible server, and the system voices.

use crate::cache::{Meta, log};
use crate::config::{Profile, Provider, provider, str_of};
use crate::i18n::{language, t, tf};
use crate::out::say;
use crate::paths::{SYSTEM_NAME, paths, system_language};
use base64::Engine as _;
use fancy_regex::Regex;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

pub struct Generated {
    pub audio: Vec<u8>,
    pub ext: &'static str,
    pub meta: Meta,
}

const OPENAI_VOICES: [&str; 11] =
    ["alloy", "ash", "ballad", "coral", "echo", "fable", "nova", "onyx", "sage", "shimmer", "verse"];
const KOKORO_VOICES: [&str; 8] =
    ["af_heart", "af_bella", "af_nicole", "am_michael", "am_fenrir", "bf_emma", "bm_george", "bm_fable"];
const MAC_NOVELTY: [&str; 15] = [
    "Albert",
    "Bad News",
    "Bahh",
    "Bells",
    "Boing",
    "Bubbles",
    "Cellos",
    "Good News",
    "Jester",
    "Organ",
    "Superstar",
    "Trinoids",
    "Whisper",
    "Wobble",
    "Zarvox",
];

fn agent(read_timeout: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(concat!("voice-mod/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(read_timeout))
        .build()
}

/// Ends a child process that runs longer than `limit`; dropping the guard disarms it.
struct Watchdog(#[allow(dead_code)] std::sync::mpsc::Sender<()>);

fn watchdog(pid: u32, limit: Duration, what: &'static str) -> Watchdog {
    let (done, wait) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        if wait.recv_timeout(limit) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            log(&format!("timeout {what}"));
            crate::audio::kill_child(pid);
        }
    });
    Watchdog(done)
}

/// How long a system voice may take for a text before it counts as stuck.
fn speech_limit(text: &str) -> Duration {
    Duration::from_secs(60) + Duration::from_millis(40) * text.chars().count() as u32
}

// ---------- keys ----------

pub fn api_key(p: &Provider) -> Option<String> {
    if !p.secret.is_empty()
        && let Some(key) = crate::secrets::get(p.secret)
    {
        return Some(key);
    }
    if p.env.is_empty() {
        return None;
    }
    std::env::var(p.env).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

pub fn has_key(p: &Provider) -> bool {
    (!p.secret.is_empty() && crate::secrets::exists(p.secret))
        || (!p.env.is_empty() && std::env::var(p.env).is_ok_and(|k| !k.trim().is_empty()))
}

/// The line to paste into the Claude Code prompt to store a key (`!` runs a shell, also on Windows).
pub fn key_command(p: &Provider) -> String {
    if p.secret.is_empty() || !crate::secrets::available() {
        return String::new();
    }
    let exe = std::env::current_exe().map(|e| e.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    format!("! \"{exe}\" --store-key {}", p.id)
}

pub fn store_key(id: &str) -> Result<String, String> {
    let p = crate::config::PROVIDERS.iter().find(|p| p.id == id && !p.secret.is_empty());
    let Some(p) = p else {
        return Err(tf("no_secret", &[("name", id)]));
    };
    if !crate::secrets::available() {
        return Err(tf("no_store", &[("env", p.env)]));
    }
    let key = crate::secrets::clipboard_get().trim().to_string();
    let valid = (16..=512).contains(&key.len())
        && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !valid {
        return Err(tf("key_empty", &[("name", p.name)]));
    }
    if !crate::secrets::set(p.secret, &format!("Voice Mod ({})", p.name), &key) {
        return Err(tf("key_failed", &[("store", crate::i18n::store_name())]));
    }
    crate::secrets::clipboard_clear();
    Ok(tf("key_saved", &[("name", p.name), ("store", crate::i18n::store_name())]))
}

// ---------- errors ----------

fn http_failure(p: &Provider, code: u16, body: &str) -> String {
    let data: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let short = |s: &str| s.chars().take(200).collect::<String>();
    if p.id == "elevenlabs" {
        let detail = data.get("detail").cloned().unwrap_or(Value::Null);
        let message = detail
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| detail.as_str().map(str::to_string).unwrap_or_else(|| short(body)));
        let status = detail.get("status").and_then(Value::as_str).unwrap_or("");
        let kind = detail.get("code").and_then(Value::as_str).unwrap_or(status);
        log(&format!("http {code} elevenlabs {kind}"));
        if kind == "quota_exceeded" {
            let re = Regex::new(r"(\d+) credits remaining, while (\d+) credits are required").expect("valid");
            let rest = match re.captures(message.as_str()).ok().flatten() {
                Some(c) => {
                    let g = |i: usize| c.get(i).map_or("", |m| m.as_str()).to_string();
                    tf("quota_rest", &[("left", &g(1)), ("need", &g(2))])
                }
                None => String::new(),
            };
            return tf("quota", &[("rest", &rest)]);
        }
        if code == 401 && status == "invalid_api_key" {
            return tf("bad_key", &[("name", p.name)]);
        }
        if code == 402 {
            return t("paid_voice").to_string();
        }
        return tf("http", &[("name", p.name), ("code", &code.to_string()), ("msg", &message)]);
    }
    let message =
        data.pointer("/error/message").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| short(body));
    log(&format!("http {code} {}", p.id));
    match code {
        401 => tf("bad_key", &[("name", p.name)]),
        429 => tf("limit", &[("name", p.name), ("msg", &message)]).trim().to_string(),
        _ => tf("http", &[("name", p.name), ("code", &code.to_string()), ("msg", &message)]),
    }
}

fn transport_failure(p: &Provider, cfg: &Value, kind: &str) -> String {
    log(&format!("network {} {kind}", p.id));
    if p.id == "local" {
        return tf("local_down", &[("url", str_of(cfg, "/local/base_url"))]);
    }
    tf("unreachable", &[("name", p.name), ("reason", kind)])
}

fn post(
    p: &Provider,
    cfg: &Value,
    url: &str,
    headers: &[(&str, &str)],
    body: &Value,
) -> Result<ureq::Response, String> {
    let mut request = agent(180).post(url);
    for (name, value) in headers {
        request = request.set(name, value);
    }
    match request.send_json(body) {
        Ok(response) => Ok(response),
        Err(ureq::Error::Status(code, response)) => {
            Err(http_failure(p, code, &response.into_string().unwrap_or_default()))
        }
        Err(ureq::Error::Transport(e)) => Err(transport_failure(p, cfg, &e.kind().to_string())),
    }
}

// ---------- generation ----------

pub fn generate(text: &str, cfg: &Value, prof: &Profile) -> Result<Generated, String> {
    let p = provider(&prof.provider);
    let generated = match p.id {
        "elevenlabs" => elevenlabs(text, cfg, p)?,
        "openai" | "local" => openai(text, cfg, p)?,
        _ => system(text, &prof.voice)?,
    };
    if generated.audio.is_empty() {
        return Err(tf("no_audio", &[("name", p.name)]));
    }
    Ok(generated)
}

fn elevenlabs(text: &str, cfg: &Value, p: &Provider) -> Result<Generated, String> {
    let key = api_key(p).ok_or_else(|| tf("no_key", &[("name", p.name)]))?;
    let voice = str_of(cfg, "/elevenlabs/voice_id");
    let mut body = json!({"text": text, "model_id": str_of(cfg, "/elevenlabs/model_id")});
    let language_code = str_of(cfg, "/elevenlabs/language_code");
    if !language_code.is_empty() {
        body["language_code"] = json!(language_code);
    }
    let url = format!(
        "https://api.elevenlabs.io/v1/text-to-speech/{voice}/stream/with-timestamps?output_format=mp3_44100_128"
    );
    let response = post(p, cfg, &url, &[("xi-api-key", &key)], &body)?;
    let cost: u64 = response.header("character-cost").and_then(|c| c.parse().ok()).unwrap_or(0);
    let total = text.chars().count().max(1);
    let (mut audio, mut chars, mut starts, mut ends) = (Vec::new(), String::new(), Vec::new(), Vec::new());
    let mut shown: i64 = -1;
    say("PROGRESS 0", "0 %");
    for line in BufReader::new(response.into_reader()).lines() {
        let line = line.map_err(|e| transport_failure(p, cfg, &e.kind().to_string()))?;
        if line.trim().is_empty() {
            continue;
        }
        let chunk: Value = serde_json::from_str(&line).map_err(|_| transport_failure(p, cfg, "bad data"))?;
        if let Some(b64) = chunk.get("audio_base64").and_then(Value::as_str) {
            audio.extend(base64::engine::general_purpose::STANDARD.decode(b64).unwrap_or_default());
        }
        if let Some(a) = chunk.get("alignment").filter(|a| a.is_object()) {
            let list = |k: &str| a.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
            chars.extend(list("characters").iter().filter_map(Value::as_str));
            starts.extend(list("character_start_times_seconds").iter().filter_map(Value::as_f64));
            ends.extend(list("character_end_times_seconds").iter().filter_map(Value::as_f64));
        }
        let percent = (100 * chars.chars().count() / total).min(99) as i64;
        if percent >= shown + 5 {
            shown = percent;
            say(&format!("PROGRESS {percent}"), &format!("{percent} %"));
        }
    }
    let duration = ends.last().copied().unwrap_or(0.0);
    let matches = chars.chars().count() == starts.len() && starts.len() == ends.len();
    let spoken = if matches { chars } else { text.to_string() };
    if !matches {
        starts.clear();
        ends.clear();
    }
    Ok(Generated {
        audio,
        ext: "mp3",
        meta: Meta { text: spoken, starts, ends, duration, cost, unit: p.unit.into(), ..Default::default() },
    })
}

fn openai(text: &str, cfg: &Value, p: &Provider) -> Result<Generated, String> {
    let key = if p.id == "openai" { Some(api_key(p).ok_or_else(|| tf("no_key", &[("name", p.name)]))?) } else { None };
    let opt = |f: &str| str_of(cfg, &format!("/{}/{f}", p.id)).to_string();
    let mut body = json!({"model": opt("model"), "voice": opt("voice"), "input": text, "response_format": "mp3"});
    if !opt("instructions").is_empty() && opt("model").contains("gpt-4o") {
        body["instructions"] = json!(opt("instructions"));
    }
    let auth = key.map(|k| format!("Bearer {k}"));
    let headers: Vec<(&str, &str)> = auth.as_deref().map(|a| vec![("Authorization", a)]).unwrap_or_default();
    say("PROGRESS -1", "…");
    let url = format!("{}/audio/speech", opt("base_url").trim_end_matches('/'));
    let response = post(p, cfg, &url, &headers, &body)?;
    let mut audio = Vec::new();
    response.into_reader().read_to_end(&mut audio).map_err(|e| transport_failure(p, cfg, &e.kind().to_string()))?;
    let cost = if p.id == "openai" { text.chars().count() as u64 } else { 0 };
    Ok(Generated {
        audio,
        ext: "mp3",
        meta: Meta { text: text.into(), cost, unit: p.unit.into(), ..Default::default() },
    })
}

fn voice_failed(voice: &str) -> String {
    let voice = if voice.is_empty() { "default" } else { voice };
    tf("voice_failed", &[("system", SYSTEM_NAME), ("voice", voice)])
}

fn temp_path(ext: &str) -> std::path::PathBuf {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    paths().cache.join(format!("system-{}-{stamp}.{ext}", std::process::id()))
}

#[cfg(target_os = "macos")]
fn system(text: &str, voice: &str) -> Result<Generated, String> {
    use std::io::Write;
    let wav = temp_path("wav");
    let mut cmd = Command::new("/usr/bin/say");
    if !voice.is_empty() {
        cmd.args(["-v", voice]);
    }
    cmd.args(["--progress", "--file-format=WAVE", "--data-format=LEI16@22050", "-o"])
        .arg(&wav)
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| voice_failed(voice))?;
    let _guard = watchdog(child.id(), speech_limit(text), "say");
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    say("PROGRESS 0", "0 %");
    if let Some(mut stderr) = child.stderr.take() {
        let percent = Regex::new(r"(\d+(?:\.\d+)?)%").expect("valid");
        let (mut buf, mut shown) = ([0u8; 512], -1i64);
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 {
                break;
            }
            let chunk = String::from_utf8_lossy(&buf[..n]);
            let last = percent
                .captures_iter(&*chunk)
                .flatten()
                .last()
                .and_then(|c| c.get(1).and_then(|m| m.as_str().parse::<f64>().ok()));
            if let Some(p) = last.map(|v| (v as i64).min(99))
                && p >= shown + 5
            {
                shown = p;
                say(&format!("PROGRESS {p}"), &format!("{p} %"));
            }
        }
    }
    let ok = child.wait().is_ok_and(|s| s.success());
    let audio = std::fs::read(&wav).unwrap_or_default();
    let _ = std::fs::remove_file(&wav);
    if !ok || audio.len() < 64 {
        return Err(voice_failed(voice));
    }
    Ok(Generated { audio, ext: "wav", meta: Meta { text: text.into(), unit: "chars".into(), ..Default::default() } })
}

#[cfg(windows)]
fn system(text: &str, voice: &str) -> Result<Generated, String> {
    let wav = temp_path("wav");
    let input = temp_path("txt");
    std::fs::write(&input, text).map_err(|_| voice_failed(voice))?;
    let select = if voice.is_empty() { String::new() } else { format!("$s.SelectVoice({});", ps_quote(voice)) };
    let script = format!(
        "try{{Add-Type -AssemblyName System.Speech;$s=New-Object System.Speech.Synthesis.SpeechSynthesizer;{select}\
         $s.SetOutputToWaveFile({});$s.Speak([IO.File]::ReadAllText({},[Text.Encoding]::UTF8));$s.Dispose()}}catch{{exit 1}}",
        ps_quote(&wav.to_string_lossy()),
        ps_quote(&input.to_string_lossy())
    );
    say("PROGRESS -1", "…");
    let result = powershell(&script, None, speech_limit(text));
    let audio = std::fs::read(&wav).unwrap_or_default();
    let _ = std::fs::remove_file(&wav);
    let _ = std::fs::remove_file(&input);
    if !result.is_ok_and(|o| o.status.success()) || audio.len() < 64 {
        log("system voice failed");
        return Err(voice_failed(voice));
    }
    Ok(Generated { audio, ext: "wav", meta: Meta { text: text.into(), unit: "chars".into(), ..Default::default() } })
}

#[cfg(not(any(target_os = "macos", windows)))]
fn system(_text: &str, _voice: &str) -> Result<Generated, String> {
    Err(t("no_system_voice").to_string())
}

// ---------- Windows PowerShell ----------

#[cfg_attr(not(windows), allow(dead_code))]
pub fn ps_quote(value: &str) -> String {
    // PowerShell also treats ‘ ’ ‚ ‛ as single quotes
    let mut quoted = String::from("'");
    for c in value.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            quoted.push(c);
        }
        quoted.push(c);
    }
    quoted.push('\'');
    quoted
}

/// Runs a PowerShell script without a window; output is UTF-8.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn powershell(script: &str, stdin: Option<&str>, limit: Duration) -> std::io::Result<Output> {
    let exe = std::env::var("SystemRoot")
        .map(|root| format!(r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe"))
        .unwrap_or_else(|_| "powershell".into());
    let mut cmd = Command::new(exe);
    cmd.args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding $false;{script}"))
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn()?;
    let _guard = watchdog(child.id(), limit, "powershell");
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        use std::io::Write;
        let _ = pipe.write_all(text.as_bytes());
    }
    child.wait_with_output()
}

// ---------- voices ----------

pub fn voices(cfg: &Value) -> Vec<Value> {
    let p = crate::config::active(cfg);
    let simple = |names: &[&str]| -> Vec<Value> {
        names.iter().map(|n| json!({"id": n, "name": capitalize(n), "info": ""})).collect()
    };
    match p.id {
        "elevenlabs" => elevenlabs_voices(p),
        "openai" => simple(&OPENAI_VOICES),
        "local" => {
            let url = format!("{}/audio/voices", str_of(cfg, "/local/base_url").trim_end_matches('/'));
            let found: Option<Vec<Value>> =
                agent(2).get(&url).call().ok().and_then(|r| r.into_json::<Value>().ok()).map(|d| {
                    let list = d.get("voices").cloned().unwrap_or(d);
                    list.as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .take(40)
                                .map(|n| json!({"id": n, "name": n, "info": ""}))
                                .collect()
                        })
                        .unwrap_or_default()
                });
            found
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| KOKORO_VOICES.iter().map(|n| json!({"id": n, "name": n, "info": ""})).collect())
        }
        _ => system_voices(),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn elevenlabs_voices(p: &Provider) -> Vec<Value> {
    let cached = paths().cache.join(format!("voices-elevenlabs-{}.json", language()));
    let fresh = std::fs::metadata(&cached)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().unwrap_or_default() < crate::cache::KEEP);
    if fresh && let Some(list) = std::fs::read_to_string(&cached).ok().and_then(|s| serde_json::from_str(&s).ok()) {
        return list;
    }
    let Some(key) = api_key(p) else { return Vec::new() };
    let Ok(data) = agent(10).get("https://api.elevenlabs.io/v1/voices").set("xi-api-key", &key).call() else {
        return Vec::new();
    };
    let all = data.into_json::<Value>().ok().and_then(|d| d.get("voices").cloned()).and_then(|v| v.as_array().cloned());
    let all = all.unwrap_or_default();
    let own: Vec<&Value> = all
        .iter()
        .filter(|v| {
            v.pointer("/labels/language").and_then(Value::as_str) == Some(language())
                || v.get("category").and_then(Value::as_str) == Some("cloned")
        })
        .collect();
    let chosen: Vec<&Value> = if own.is_empty() { all.iter().collect() } else { own };
    let list: Vec<Value> = chosen
        .iter()
        .map(|v| {
            let full = v.get("name").and_then(Value::as_str).unwrap_or("");
            let (name, info) = full.split_once(" - ").unwrap_or((full, ""));
            let info = if info.is_empty() { v.get("category").and_then(Value::as_str).unwrap_or("") } else { info };
            json!({"id": v.get("voice_id").and_then(Value::as_str).unwrap_or(""), "name": name.trim(), "info": info.trim()})
        })
        .collect();
    let _ = crate::cache::write_atomic(&cached, &serde_json::to_string(&list).unwrap_or_default());
    list
}

/// The voices built into the system, own language first.
pub fn system_voices() -> Vec<Value> {
    let mut found: Vec<(String, String, String)> = Vec::new(); // id, short name, culture like "de-DE"
    #[cfg(target_os = "macos")]
    if let Ok(out) = Command::new("/usr/bin/say").args(["-v", "?"]).output() {
        let line_re = Regex::new(r"^(.+?)\s+([a-z]{2})_([A-Z]{2})\s+#").expect("valid");
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if let Ok(Some(c)) = line_re.captures(line) {
                let g = |i: usize| c.get(i).map_or("", |m| m.as_str()).to_string();
                let full = g(1).trim().to_string();
                let short = full.split(" (").next().unwrap_or(&full).to_string();
                found.push((full, short, format!("{}-{}", g(2), g(3))));
            }
        }
    }
    #[cfg(windows)]
    {
        let script = "Add-Type -AssemblyName System.Speech;$s=New-Object System.Speech.Synthesis.SpeechSynthesizer;\
                      $s.GetInstalledVoices()|Where-Object{$_.Enabled}|ForEach-Object{$_.VoiceInfo.Name+'|'+$_.VoiceInfo.Culture.Name}";
        if let Ok(out) = powershell(script, None, Duration::from_secs(20)) {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some((name, culture)) = line.trim().trim_start_matches('\u{feff}').split_once('|') {
                    let short = name.trim_start_matches("Microsoft ").trim_end_matches(" Desktop").to_string();
                    found.push((name.to_string(), short, culture.to_string()));
                }
            }
        }
    }
    let own_culture = system_language();
    let label = |culture: &str| -> Option<String> {
        match culture {
            "en-US" => Some("English US".into()),
            "en-GB" => Some("English UK".into()),
            c if c.starts_with("de") => Some("Deutsch".into()),
            c if own_culture.starts_with(c) => Some(c.to_string()),
            _ => None,
        }
    };
    let mut seen = std::collections::HashSet::new();
    let mut list: Vec<(String, String, String)> = found
        .into_iter()
        .filter(|(full, short, _)| !MAC_NOVELTY.contains(&short.as_str()) && seen.insert(full.clone()))
        .filter_map(|(full, short, culture)| label(&culture).map(|l| (full, short, l)))
        .collect();
    let first = if language() == "de" { "Deutsch" } else { "English US" };
    list.sort_by_key(|(_, short, info)| {
        (info != first, !info.to_lowercase().starts_with(language()), info.clone(), short.clone())
    });
    list.into_iter().map(|(id, name, info)| json!({"id": id, "name": name, "info": info})).collect()
}

pub fn local_server_up(cfg: &Value) -> bool {
    let url = format!("{}/models", str_of(cfg, "/local/base_url").trim_end_matches('/'));
    match agent(1).get(&url).call() {
        Ok(_) | Err(ureq::Error::Status(..)) => true, // it answers, the path does not matter
        Err(ureq::Error::Transport(_)) => false,
    }
}

// ---------- account ----------

pub fn account(cfg: &Value) -> Value {
    let p = crate::config::active(cfg);
    let mut out = json!({
        "provider": p.id, "name": p.name, "unit": p.unit, "today": crate::cache::usage_today(p.id),
        "left": -1, "minutes": -1, "free": matches!(p.id, "local" | "system"), "missing": "",
    });
    if p.id != "elevenlabs" {
        return out;
    }
    let Some(key) = api_key(p) else {
        out["missing"] = json!("key");
        return out;
    };
    match agent(20).get("https://api.elevenlabs.io/v1/user/subscription").set("xi-api-key", &key).call() {
        Ok(response) => {
            let d: Value = response.into_json().unwrap_or(Value::Null);
            let n = |k: &str| d.get(k).and_then(Value::as_i64).unwrap_or(0);
            let left = (n("character_limit") - n("character_count")).max(0);
            out["left"] = json!(left);
            out["minutes"] = json!((left as f64 / crate::cache::cost_per_minute(p.id).max(1.0)).round() as i64);
        }
        Err(ureq::Error::Status(code, response)) => {
            let d: Value = response.into_json().unwrap_or(Value::Null);
            let status = d.pointer("/detail/status").and_then(Value::as_str).unwrap_or("");
            out["missing"] =
                json!(if status == "missing_permissions" { "permission".to_string() } else { format!("http {code}") });
        }
        Err(ureq::Error::Transport(e)) => {
            log(&format!("network account {}", e.kind()));
            out["missing"] = json!("network");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevenlabs_errors_read_well() {
        crate::i18n::set_language("en");
        let p = provider("elevenlabs");
        let quota = r#"{"detail":{"status":"quota_exceeded","code":"quota_exceeded","message":"This request exceeds your quota of 30000. You have 13 credits remaining, while 87 credits are required for this request."}}"#;
        assert_eq!(http_failure(p, 401, quota), "ElevenLabs balance used up. 13 credits left, 87 needed.");
        let bad = r#"{"detail":{"status":"invalid_api_key","message":"Invalid API key"}}"#;
        assert_eq!(http_failure(p, 401, bad), "ElevenLabs key is invalid or expired (401).");
        assert_eq!(http_failure(p, 402, "{}"), "ElevenLabs: this voice needs a paid plan.");
        assert_eq!(http_failure(p, 500, "<html>oops</html>"), "ElevenLabs error 500: <html>oops</html>");
    }

    #[test]
    fn openai_errors_read_well() {
        crate::i18n::set_language("en");
        let p = provider("openai");
        assert_eq!(http_failure(p, 401, "{}"), "OpenAI key is invalid or expired (401).");
        let limit = r#"{"error":{"message":"You exceeded your current quota."}}"#;
        assert_eq!(
            http_failure(p, 429, limit),
            "OpenAI: rate limit or balance reached (429). You exceeded your current quota."
        );
    }

    #[test]
    fn powershell_strings_are_quoted() {
        assert_eq!(ps_quote("it's C:\\x"), "'it''s C:\\x'");
        assert_eq!(ps_quote("Mia\u{2019}s"), "'Mia\u{2019}\u{2019}s'");
    }
}
