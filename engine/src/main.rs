//! voice-mod: the speech engine behind the Voice Mod plugin for Claude Code.

mod audio;
mod cache;
mod config;
mod i18n;
mod out;
mod paths;
mod providers;
mod secrets;
mod text;

use crate::config::{active, profile, str_of};
use crate::i18n::{t, tf};
use crate::out::say;
use crate::paths::paths;
use serde_json::{Value, json};
use std::fs::TryLockError;
use std::io::Read;
use std::path::{Path, PathBuf};

const HELP: &str = "voice-mod: reads text aloud for the Voice Mod plugin for Claude Code.

Providers
  elevenlabs  ElevenLabs (real progress, excerpts from the cache)
  openai      OpenAI text-to-speech
  local       any OpenAI-compatible speech server on this machine (e.g. Kokoro-FastAPI)
  system      the voices built into macOS or Windows (free, offline)

Usage
  echo \"Hello\" | voice-mod            read text from stdin aloud
  voice-mod --last                    read the latest Claude Code answer
  voice-mod --selection               stdin is an excerpt: cut it from a cached answer if possible
  voice-mod --sample                  play a sample of the configured voice
  voice-mod --pause | --resume | --stop
  voice-mod --settings                providers, voices and speed as JSON
  voice-mod --set provider=system --set speed=1.25 --set voice=…  --set local.base_url=http://…
  voice-mod --account                 today's usage and the remaining balance as JSON
  voice-mod --store-key elevenlabs    store the API key from the clipboard in the system's password store

Options for the plugin
  --machine                           one protocol line per event: PROGRESS <percent|-1>
                                      | PLAYING <seconds> <source> <cost> <unit> <pid>
                                      | CANCELLED | BUSY | ERROR <message>
  --run=TOKEN / --cancel=TOKEN        name a generation / cancel it (it is cached, but not played)
  --pid=PID                           with --pause/--resume/--stop: only touch this player
  --transcript=PATH                   with --last: read this transcript
";

enum Stop {
    Fail(String),
    Cancelled,
    Busy,
}

impl From<String> for Stop {
    fn from(message: String) -> Self {
        Stop::Fail(message)
    }
}

struct Args(Vec<String>);

impl Args {
    fn has(&self, flag: &str) -> bool {
        self.0.iter().any(|a| a == flag)
    }
    /// `--name=value`
    fn value(&self, name: &str) -> Option<String> {
        let prefix = format!("--{name}=");
        self.0.iter().find_map(|a| a.strip_prefix(&prefix).map(str::to_string))
    }
    /// every `--name=value` and `--name value`
    fn values(&self, name: &str) -> Vec<String> {
        let flag = format!("--{name}");
        let prefix = format!("{flag}=");
        let mut found = Vec::new();
        for (i, a) in self.0.iter().enumerate() {
            if let Some(v) = a.strip_prefix(&prefix) {
                found.push(v.to_string());
            } else if *a == flag
                && let Some(v) = self.0.get(i + 1)
            {
                found.push(v.clone());
            }
        }
        found
    }
}

fn main() {
    #[cfg(unix)]
    // SAFETY: umask only changes the permission mask for files this process creates.
    unsafe {
        libc::umask(0o077); // cached answers and settings are for this user only
    }
    std::panic::set_hook(Box::new(|info| cache::log(&format!("panic: {info}"))));
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let _ = std::fs::create_dir_all(&paths().audio);

    if raw.first().map(String::as_str) == Some("--player") {
        let number = |i: usize| raw.get(i).and_then(|v| v.parse::<f64>().ok());
        let path = PathBuf::from(raw.get(1).cloned().unwrap_or_default());
        std::process::exit(audio::run_player(
            &path,
            number(2).unwrap_or(1.0),
            number(3).unwrap_or(-1.0),
            number(4).unwrap_or(-1.0),
        ));
    }

    let args = Args(raw);
    out::set_machine(args.has("--machine"));
    let cfg = config::load();
    let chosen = str_of(&cfg, "/language");
    i18n::set_language(if chosen.is_empty() { paths::system_language() } else { chosen.to_string() }.as_str());
    cache::prune();

    let result = std::panic::catch_unwind(|| run(&args))
        .unwrap_or_else(|_| Err(Stop::Fail(tf("unexpected", &[("kind", "panic")]))));
    let code = match result {
        Ok(()) => 0,
        Err(Stop::Cancelled) => {
            say("CANCELLED", t("cancelled"));
            0
        }
        Err(Stop::Busy) => {
            say("BUSY", t("busy"));
            3
        }
        Err(Stop::Fail(message)) => {
            say(&format!("ERROR {message}"), &message);
            1
        }
    };
    std::process::exit(code);
}

fn run(args: &Args) -> Result<(), Stop> {
    if args.has("--help") || args.has("-h") {
        print!("{HELP}");
        return Ok(());
    }
    if args.has("--version") {
        println!("voice-mod {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.has("--stop") {
        match our_player(args) {
            Some(pid) => {
                audio::control(pid, "stop");
                say("STOPPED", t("stopped"));
            }
            None => say("IDLE", t("idle")),
        }
        return Ok(());
    }
    if args.has("--pause") || args.has("--resume") {
        let pausing = args.has("--pause");
        match our_player(args) {
            Some(pid) => {
                audio::control(pid, if pausing { "pause" } else { "resume" });
                if pausing { say("PAUSED", t("paused")) } else { say("RESUMED", t("resumed")) }
            }
            None => say("IDLE", t("idle")),
        }
        return Ok(());
    }
    if let Some(token) = args.value("cancel") {
        let _ = std::fs::write(cache::cancel_marker(&token), "");
        say("CANCELLED", t("cancelled"));
        return Ok(());
    }
    if let Some(id) = args.values("store-key").first() {
        let message = providers::store_key(id)?;
        say("SAVED", &message);
        return Ok(());
    }
    let pairs = args.values("set");
    if !pairs.is_empty() {
        for pair in &pairs {
            config::set(pair)?;
        }
        say("SAVED", t("saved"));
        return Ok(());
    }
    if args.has("--settings") {
        println!("{}", settings_json(&config::load()));
        return Ok(());
    }
    if args.has("--account") {
        println!("{}", providers::account(&config::load()));
        return Ok(());
    }

    let raw = if args.has("--sample") {
        let prof = profile(&config::load());
        let lang = if text::is_english_voice(&prof.voice) { "en" } else { i18n::language() };
        i18n::text_in(lang, "sample").to_string()
    } else if args.has("--last") {
        text::last_answer(args.value("transcript").as_deref().map(Path::new))
    } else {
        let mut input = String::new();
        let _ = std::io::stdin().read_to_string(&mut input);
        input
    };
    read_aloud(args, &raw)
}

/// The playing player; with --pid only if it is that one (another session may be playing now).
fn our_player(args: &Args) -> Option<u32> {
    let pid = audio::current_player()?;
    match args.value("pid") {
        Some(wanted) if wanted != pid.to_string() => None,
        _ => Some(pid),
    }
}

fn read_aloud(args: &Args, raw: &str) -> Result<(), Stop> {
    let cfg = config::load();
    let prof = profile(&cfg);
    // very long input (a huge selection) is cut early: the text rules are not meant for megabytes
    let limit = config::max_chars(&cfg);
    let raw: String = raw.chars().take(limit * 4 + 2000).collect();
    let text = text::speakable(&raw, limit, config::code_mode(&cfg));
    let token = args.value("run").unwrap_or_default();
    cache::log(&format!(
        "read origin={} provider={} selection={} chars={}",
        args.value("origin").unwrap_or_else(|| "cli".into()),
        prof.provider,
        args.has("--selection"),
        text.chars().count()
    ));
    if text.is_empty() {
        return Err(Stop::Fail(t("nothing").into()));
    }
    let speed = config::speed(&cfg);
    let unit = active(&cfg).unit;
    let play =
        |path: &Path, seconds: f64, source: &str, cost: u64, from: f64, to: f64, human: String| -> Result<(), Stop> {
            let marker = cache::cancel_marker(&token);
            if !token.is_empty() && marker.exists() {
                let _ = std::fs::remove_file(marker);
                return Err(Stop::Cancelled);
            }
            let pid = audio::play(path, speed, from, to).map_err(|e| match e {
                audio::PlayError::NoOutput => Stop::Fail(t("no_audio_device").into()),
                audio::PlayError::Io(e) => Stop::Fail(tf("unexpected", &[("kind", &e.to_string())])),
            })?;
            say(&format!("PLAYING {:.2} {source} {cost} {unit} {pid}", seconds / speed), &human);
            Ok(())
        };
    let secs = |s: f64| format!("{}", (s / speed).round());

    // 1. this exact text is cached
    if let Some((path, meta)) = cache::lookup(&text, &prof) {
        let seconds = if meta.duration > 0.0 { meta.duration } else { audio::duration(&path).unwrap_or(0.0) };
        if seconds > 0.0 {
            return play(&path, seconds, "cache", 0, -1.0, -1.0, tf("cached", &[("sec", &secs(seconds))]));
        }
    }
    // 2. a passage of a cached answer
    if args.has("--selection")
        && let Some(part) = cache::excerpt(&text, &prof)
    {
        let seconds = part.to - part.from;
        return play(&part.path, seconds, "excerpt", 0, part.from, part.to, tf("excerpt", &[("sec", &secs(seconds))]));
    }
    // 3. generate, one at a time
    std::fs::create_dir_all(&paths().cache).map_err(|e| Stop::Fail(e.to_string()))?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(paths().generate_lock())
        .map_err(|e| Stop::Fail(e.to_string()))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(Stop::Busy),
        Err(TryLockError::Error(e)) => return Err(Stop::Fail(e.to_string())),
    }
    let generated = providers::generate(&text, &cfg, &prof)?;
    let (path, meta) = cache::store(&text, &prof, &generated.audio, generated.ext, generated.meta)
        .map_err(|e| Stop::Fail(e.to_string()))?;
    drop(lock);
    cache::log(&format!("generated {} chars={} cost={} {unit}", prof.provider, text.chars().count(), meta.cost));
    if meta.cost > 0 {
        cache::book_usage(&prof.provider, meta.cost);
    }
    if meta.duration <= 0.0 {
        return Err(Stop::Fail(t("bad_audio").into()));
    }
    let human = tf(
        "reading",
        &[
            ("chars", &text.chars().count().to_string()),
            ("sec", &secs(meta.duration)),
            ("cost", &meta.cost.to_string()),
            ("unit", unit),
        ],
    );
    play(&path, meta.duration, "new", meta.cost, -1.0, -1.0, human)
}

fn settings_json(cfg: &Value) -> Value {
    let prof = profile(cfg);
    let note = if prof.provider == "local" {
        if providers::local_server_up(cfg) {
            t("local_up").to_string()
        } else {
            tf("local_missing", &[("url", str_of(cfg, "/local/base_url"))])
        }
    } else {
        String::new()
    };
    let list: Vec<Value> = config::PROVIDERS
        .iter()
        .map(|p| {
            json!({
                "id": p.id, "name": p.name, "needs_key": !p.secret.is_empty(),
                "has_key": p.secret.is_empty() || providers::has_key(p), "key_command": providers::key_command(p),
            })
        })
        .collect();
    let mut voices = providers::voices(cfg);
    voices.truncate(40);
    json!({
        "language": i18n::language(), "provider": prof.provider, "platform": paths::PLATFORM, "providers": list,
        "speed": config::speed(cfg), "speeds": config::SPEEDS, "voice": prof.voice, "model": prof.model,
        "code": config::code_mode(cfg).name(), "codes": text::CodeMode::NAMES,
        "voices": voices, "note": note,
    })
}
