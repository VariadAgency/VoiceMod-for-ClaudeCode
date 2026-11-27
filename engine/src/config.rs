//! Settings: defaults, the user's config file, and what identifies a voice.

use crate::cache::write_atomic;
use crate::i18n::tf;
use crate::paths::{SYSTEM_NAME, paths};
use serde_json::{Map, Value, json};

pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    /// Entry in the password store; empty when the provider needs no key.
    pub secret: &'static str,
    pub env: &'static str,
    pub unit: &'static str,
    /// Longest text the provider accepts in one request.
    pub limit: usize,
    pub voice_field: &'static str,
    pub model_field: &'static str,
}

pub const PROVIDERS: [Provider; 4] = [
    Provider {
        id: "elevenlabs",
        name: "ElevenLabs",
        secret: "voice-mod-elevenlabs",
        env: "ELEVENLABS_API_KEY",
        unit: "credits",
        limit: 40_000,
        voice_field: "voice_id",
        model_field: "model_id",
    },
    Provider {
        id: "openai",
        name: "OpenAI",
        secret: "voice-mod-openai",
        env: "OPENAI_API_KEY",
        unit: "chars",
        limit: 4096,
        voice_field: "voice",
        model_field: "model",
    },
    Provider {
        id: "local",
        name: "Local",
        secret: "",
        env: "",
        unit: "chars",
        limit: 4096,
        voice_field: "voice",
        model_field: "model",
    },
    Provider {
        id: "system",
        name: SYSTEM_NAME,
        secret: "",
        env: "",
        unit: "chars",
        limit: 40_000,
        voice_field: "voice",
        model_field: "",
    },
];

pub fn provider(id: &str) -> &'static Provider {
    PROVIDERS.iter().find(|p| p.id == id).unwrap_or(&PROVIDERS[3])
}

pub const SPEEDS: [f64; 9] = [0.75, 0.85, 1.0, 1.1, 1.25, 1.4, 1.6, 1.8, 2.0];

pub fn defaults() -> Value {
    json!({
        "provider": "system",
        "speed": 1.0,
        "max_chars": 3000,
        "language": "",
        "code": "short",
        "elevenlabs": {"voice_id": "JBFqnCBsd6RMkjVDRZzb", "model_id": "eleven_v4_turbo", "language_code": ""},
        "openai": {"base_url": "https://api.openai.com/v1", "model": "gpt-4o-mini-tts", "voice": "coral",
                   "instructions": "Speak naturally, relaxed and clearly."},
        "local": {"base_url": "http://localhost:8880/v1", "model": "kokoro", "voice": "af_heart"},
        "system": {"voice": ""},
    })
}

/// The config file as the user wrote it (older names migrated).
pub fn raw_config() -> Map<String, Value> {
    let mut data = std::fs::read_to_string(&paths().config)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    if data.get("provider").and_then(Value::as_str) == Some("mac") {
        data.insert("provider".into(), json!("system"));
    }
    if !data.contains_key("system")
        && let Some(mac) = data.remove("mac")
    {
        data.insert("system".into(), mac);
    }
    data
}

/// Defaults overlaid with the user's settings.
pub fn load() -> Value {
    let mut cfg = defaults();
    let map = cfg.as_object_mut().expect("defaults are an object");
    for (key, value) in raw_config() {
        match (map.get_mut(&key), value) {
            (Some(Value::Object(base)), Value::Object(own)) => base.extend(own),
            (_, value) => {
                map.insert(key, value);
            }
        }
    }
    if !PROVIDERS.iter().any(|p| Some(p.id) == map.get("provider").and_then(Value::as_str)) {
        map.insert("provider".into(), json!("system"));
    }
    cfg
}

pub fn str_of<'a>(cfg: &'a Value, path: &str) -> &'a str {
    cfg.pointer(path).and_then(Value::as_str).unwrap_or("")
}

pub fn active(cfg: &Value) -> &'static Provider {
    provider(str_of(cfg, "/provider"))
}

pub fn speed(cfg: &Value) -> f64 {
    cfg.get("speed").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.5, 2.5)
}

pub fn code_mode(cfg: &Value) -> crate::text::CodeMode {
    crate::text::CodeMode::parse(str_of(cfg, "/code")).unwrap_or(crate::text::CodeMode::Short)
}

pub fn max_chars(cfg: &Value) -> usize {
    let own = cfg.get("max_chars").and_then(Value::as_u64).unwrap_or(3000).clamp(100, 12_000) as usize;
    own.min(active(cfg).limit)
}

/// What identifies a generated clip: provider, voice, model and anything else that changes the sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub provider: String,
    pub voice: String,
    pub model: String,
    pub extra: String,
}

pub fn profile(cfg: &Value) -> Profile {
    let p = active(cfg);
    let opts = |field: &str| str_of(cfg, &format!("/{}/{field}", p.id)).to_string();
    let extra = match p.id {
        "elevenlabs" => opts("language_code"),
        "openai" => opts("instructions"),
        "local" => opts("base_url"),
        _ => SYSTEM_NAME.to_string(),
    };
    Profile {
        provider: p.id.to_string(),
        voice: opts(p.voice_field),
        model: if p.model_field.is_empty() { String::new() } else { opts(p.model_field) },
        extra,
    }
}

/// Changes one setting: `provider=…`, `speed=…`, `voice=…`, `model=…`, `language=…`,
/// `max_chars=…` or `<provider>.<field>=…`.
pub fn set(pair: &str) -> Result<(), String> {
    let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
    let value = value.trim();
    let unknown = || tf("unknown_setting", &[("x", pair)]);
    let mut raw = raw_config();
    let current = active(&load());
    match key {
        "provider" => {
            let value = if value == "mac" { "system" } else { value };
            if !PROVIDERS.iter().any(|p| p.id == value) {
                return Err(tf("unknown_provider", &[("x", value)]));
            }
            raw.insert("provider".into(), json!(value));
        }
        "speed" => {
            let v: f64 = value.parse().map_err(|_| unknown())?;
            raw.insert("speed".into(), json!(v.clamp(0.5, 2.5)));
        }
        "max_chars" => {
            let v: u64 = value.parse().map_err(|_| unknown())?;
            raw.insert("max_chars".into(), json!(v.clamp(100, 12_000)));
        }
        "code" => {
            if crate::text::CodeMode::parse(value).is_none() {
                return Err(unknown());
            }
            raw.insert("code".into(), json!(value));
        }
        "language" => {
            if !matches!(value, "" | "de" | "en") {
                return Err(unknown());
            }
            raw.insert("language".into(), json!(value));
        }
        "voice" | "model" => {
            let field = if key == "voice" { current.voice_field } else { current.model_field };
            if field.is_empty() || value.is_empty() {
                return Err(tf("cannot_set", &[("what", key), ("provider", current.name)]));
            }
            set_field(&mut raw, current.id, field, value);
        }
        _ => {
            let (id, field) = key.split_once('.').ok_or_else(unknown)?;
            let known = defaults().pointer(&format!("/{id}/{field}")).is_some();
            if !known {
                return Err(unknown());
            }
            set_field(&mut raw, id, field, value);
        }
    }
    let text = serde_json::to_string_pretty(&Value::Object(raw)).unwrap_or_default() + "\n";
    write_atomic(&paths().config, &text).map_err(|e| e.to_string())
}

fn set_field(raw: &mut Map<String, Value>, provider: &str, field: &str, value: &str) {
    let entry = raw.entry(provider.to_string()).or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    entry.as_object_mut().expect("object").insert(field.into(), json!(value));
}
