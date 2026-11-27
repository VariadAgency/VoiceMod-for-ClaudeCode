//! Where Voice Mod keeps its files, and small facts about the system it runs on.

use std::path::PathBuf;
use std::sync::OnceLock;

pub struct Paths {
    pub cache: PathBuf,
    pub audio: PathBuf,
    pub config: PathBuf,
}

impl Paths {
    pub fn pidfile(&self) -> PathBuf {
        self.cache.join("player.pid")
    }
    pub fn player_lock(&self) -> PathBuf {
        self.cache.join("player.lock")
    }
    pub fn generate_lock(&self) -> PathBuf {
        self.cache.join("generate.lock")
    }
    pub fn usage(&self) -> PathBuf {
        self.cache.join("usage.json")
    }
    pub fn log(&self) -> PathBuf {
        self.cache.join("log.txt")
    }
    pub fn control(&self, pid: u32) -> PathBuf {
        self.cache.join(format!("player-{pid}.ctl"))
    }
    /// Locked by a player for as long as it runs.
    pub fn alive(&self, pid: u32) -> PathBuf {
        self.cache.join(format!("player-{pid}.alive"))
    }
    /// Written by a player once its sound has started.
    pub fn ready(&self, pid: u32) -> PathBuf {
        self.cache.join(format!("player-{pid}.ready"))
    }
}

pub fn home() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// macOS: ~/.cache and ~/.config. Windows: %LOCALAPPDATA% and %APPDATA%.
pub fn paths() -> &'static Paths {
    static PATHS: OnceLock<Paths> = OnceLock::new();
    PATHS.get_or_init(|| {
        let (cache, config_dir) = if cfg!(windows) {
            let local = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join("AppData").join("Local"));
            let roaming = std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join("AppData").join("Roaming"));
            (local.join("voice-mod"), roaming.join("voice-mod"))
        } else {
            (home().join(".cache").join("voice-mod"), home().join(".config").join("voice-mod"))
        };
        Paths { audio: cache.join("audio"), cache, config: config_dir.join("config.json") }
    })
}

/// The user name, as the password store keys entries by it.
pub fn account() -> String {
    let raw = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "user".into());
    raw.chars().filter(|c| c.is_alphanumeric() || matches!(c, '.' | '@' | '-' | '_')).collect()
}

pub const SYSTEM_NAME: &str = if cfg!(windows) {
    "Windows"
} else if cfg!(target_os = "macos") {
    "Mac"
} else {
    "System"
};

pub const PLATFORM: &str = if cfg!(windows) {
    "windows"
} else if cfg!(target_os = "macos") {
    "mac"
} else {
    "other"
};

/// The system language as a tag like "de-DE", from $LANG or the system settings.
pub fn system_language() -> String {
    if let Ok(lang) = std::env::var("LANG")
        && lang.len() >= 2
        && lang != "C"
        && lang != "POSIX"
    {
        return lang.replace('_', "-");
    }
    sys_locale::get_locale().unwrap_or_default()
}
