//! End-to-end tests of the voice-mod program, each in its own home folder and without sound.

use serde_json::Value;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("voice-mod-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Home(dir)
    }

    fn cache(&self) -> PathBuf {
        if cfg!(windows) { self.0.join("local").join("voice-mod") } else { self.0.join(".cache").join("voice-mod") }
    }

    fn run(&self, args: &[&str], input: &str) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_voice-mod"));
        cmd.args(args)
            .env("HOME", &self.0)
            .env("USERPROFILE", &self.0)
            .env("LOCALAPPDATA", self.0.join("local"))
            .env("APPDATA", self.0.join("roaming"))
            .env("LANG", "en_US.UTF-8")
            .env("VOICE_MOD_SILENT", "1")
            .env_remove("ELEVENLABS_API_KEY")
            .env_remove("OPENAI_API_KEY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }

    fn lines(&self, args: &[&str], input: &str) -> Vec<String> {
        let out = self.run(args, input);
        String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect()
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_slice(&self.run(args, "").stdout).unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = self.run(&["--stop"], "");
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn playing(lines: &[String]) -> Option<(f64, String, u32)> {
    let line = lines.iter().find(|l| l.starts_with("PLAYING "))?;
    let parts: Vec<&str> = line.split(' ').collect();
    Some((parts[1].parse().ok()?, parts[2].to_string(), parts[5].parse().ok()?))
}

fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    return Command::new("kill").args(["-0", &pid.to_string()]).status().is_ok_and(|s| s.success());
    #[cfg(windows)]
    return String::from_utf8_lossy(
        &Command::new("tasklist").args(["/FI", &format!("PID eq {pid}")]).output().unwrap().stdout,
    )
    .contains(&pid.to_string());
}

fn wait_until_gone(pid: u32) -> bool {
    for _ in 0..50 {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

#[test]
fn help_and_version() {
    let home = Home::new("help");
    let out = home.run(&["--help"], "");
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("--store-key"));
    assert!(String::from_utf8_lossy(&home.run(&["--version"], "").stdout).starts_with("voice-mod "));
}

#[test]
fn settings_start_with_the_free_system_voice() {
    let home = Home::new("settings");
    let s = home.json(&["--settings"]);
    assert_eq!(s["provider"], "system");
    assert_eq!(s["language"], "en");
    assert_eq!(s["speed"], 1.0);
    let ids: Vec<&str> = s["providers"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["elevenlabs", "openai", "local", "system"]);
    let eleven = &s["providers"][0];
    assert_eq!(eleven["needs_key"], true);
    assert!(eleven["key_command"].as_str().unwrap().contains("--store-key elevenlabs"));
    if cfg!(any(target_os = "macos", windows)) {
        assert!(!s["voices"].as_array().unwrap().is_empty(), "no system voices listed");
    }
}

#[test]
fn settings_are_saved_and_checked() {
    let home = Home::new("set");
    assert_eq!(home.lines(&["--machine", "--set", "speed=1.25", "--set", "provider=openai"], ""), ["SAVED"]);
    let s = home.json(&["--settings"]);
    assert_eq!(s["provider"], "openai");
    assert_eq!(s["speed"], 1.25);
    assert_eq!(s["voices"][0]["id"], "alloy");
    assert_eq!(s["code"], "short");
    assert_eq!(home.lines(&["--machine", "--set", "code=all"], ""), ["SAVED"]);
    assert_eq!(home.json(&["--settings"])["code"], "all");
    assert!(home.lines(&["--machine", "--set", "code=loud"], "")[0].starts_with("ERROR"));
    let out = home.run(&["--machine", "--set", "colour=blue"], "");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("ERROR Unknown setting"));
    // older config files said "mac"
    std::fs::write(home.0.join(".config/voice-mod/config.json"), r#"{"provider":"mac","mac":{"voice":"Anna"}}"#).ok();
    if !cfg!(windows) {
        let s = home.json(&["--settings"]);
        assert_eq!(s["provider"], "system");
        assert_eq!(s["voice"], "Anna");
    }
}

#[test]
fn a_missing_key_is_explained() {
    let home = Home::new("nokey");
    home.run(&["--set", "provider=openai"], "");
    let has_real_key = home.json(&["--settings"])["providers"][1]["has_key"] == true;
    if has_real_key {
        return; // this machine has an OpenAI key in its password store; don't spend it
    }
    let lines = home.lines(&["--machine"], "Hello there");
    assert!(lines.last().unwrap().starts_with("ERROR No OpenAI key stored"), "{lines:?}");
    let account = home.json(&["--account"]);
    assert_eq!(account["provider"], "openai");
    assert_eq!(account["free"], false);
}

#[test]
fn an_unreachable_local_server_is_explained() {
    let home = Home::new("local");
    home.run(&["--set", "provider=local", "--set", "local.base_url=http://127.0.0.1:9/v1"], "");
    let lines = home.lines(&["--machine"], "Hello there");
    assert!(lines.last().unwrap().starts_with("ERROR No local server at http://127.0.0.1:9/v1"), "{lines:?}");
    assert!(home.json(&["--settings"])["note"].as_str().unwrap().starts_with("No server at"));
}

#[test]
fn nothing_to_read() {
    let home = Home::new("empty");
    let out = home.run(&["--machine"], "```\nonly code\n```");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("PLAYING") || text.contains("ERROR"), "{text}");
    let out = home.run(&["--machine"], "   ");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "ERROR Nothing to read.");
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn the_system_voice_reads_caches_pauses_and_stops() {
    let home = Home::new("system");
    let first = home.lines(&["--machine", "--origin=test"], "Voice Mod test, one two three.");
    assert!(first.iter().any(|l| l.starts_with("PROGRESS")), "{first:?}");
    let (seconds, source, pid) = playing(&first).expect("playing");
    assert_eq!(source, "new");
    assert!(seconds > 0.5 && seconds < 10.0, "{seconds}");
    assert!(alive(pid));

    // the same text again comes from the cache, and replaces the running player
    let second = home.lines(&["--machine"], "Voice Mod test, one two three.");
    let (_, source, pid2) = playing(&second).expect("playing again");
    assert_eq!(source, "cache");
    assert!(wait_until_gone(pid), "the first player kept running");

    assert_eq!(home.lines(&["--machine", "--pause", &format!("--pid={pid2}")], ""), ["PAUSED"]);
    assert_eq!(home.lines(&["--machine", "--resume", &format!("--pid={pid2}")], ""), ["RESUMED"]);
    assert_eq!(home.lines(&["--machine", "--stop", "--pid=1"], ""), ["IDLE"], "a foreign pid must not stop it");
    assert!(alive(pid2));
    assert_eq!(home.lines(&["--machine", "--stop", &format!("--pid={pid2}")], ""), ["STOPPED"]);
    assert!(wait_until_gone(pid2));
    assert_eq!(home.lines(&["--machine", "--stop"], ""), ["IDLE"]);
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn speed_changes_the_playing_time() {
    let home = Home::new("speed");
    let normal = playing(&home.lines(&["--machine"], "Testing the speed setting of the voice.")).unwrap().0;
    home.run(&["--set", "speed=2"], "");
    let fast = playing(&home.lines(&["--machine"], "Testing the speed setting of the voice.")).unwrap();
    assert_eq!(fast.1, "cache");
    assert!((fast.0 - normal / 2.0).abs() < 0.05, "{normal} at 2x became {}", fast.0);
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_cancelled_generation_is_cached_but_not_played() {
    let home = Home::new("cancel");
    assert_eq!(home.lines(&["--machine", "--cancel=r1x1"], ""), ["CANCELLED"]);
    let lines = home.lines(&["--machine", "--run=r1x1"], "Cancel me, please.");
    assert_eq!(lines.last().unwrap(), "CANCELLED", "{lines:?}");
    assert!(playing(&lines).is_none());
    let again = home.lines(&["--machine", "--run=r1x2"], "Cancel me, please.");
    assert_eq!(playing(&again).unwrap().1, "cache");
}

#[test]
fn a_second_generation_waits_its_turn() {
    let home = Home::new("busy");
    std::fs::create_dir_all(home.cache()).unwrap();
    let lock = std::fs::File::create(home.cache().join("generate.lock")).unwrap();
    lock.lock().unwrap();
    let out = home.run(&["--machine"], "A text that is not cached yet.");
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "BUSY");
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_selection_is_cut_from_a_cached_answer() {
    let home = Home::new("excerpt");
    // a cached answer: real audio, with made-up timestamps of one character per 0.05 s
    let full = "First part of the answer. Second part follows here.";
    let first = home.lines(&["--machine"], full);
    assert!(playing(&first).is_some(), "{first:?}");
    home.run(&["--stop"], "");
    let audio = home.cache().join("audio");
    let meta_path = std::fs::read_dir(&audio)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .unwrap();
    let mut meta: Value = serde_json::from_str(&std::fs::read_to_string(&meta_path).unwrap()).unwrap();
    let n = full.chars().count();
    meta["starts"] = (0..n).map(|i| i as f64 * 0.05).collect();
    meta["ends"] = (0..n).map(|i| i as f64 * 0.05 + 0.05).collect();
    meta["duration"] = Value::from(n as f64 * 0.05 + 0.2);
    std::fs::write(&meta_path, meta.to_string()).unwrap();

    let lines = home.lines(&["--machine", "--selection"], "**Second part** follows");
    let (seconds, source, _) = playing(&lines).expect("excerpt");
    assert_eq!(source, "excerpt");
    // "Second part follows" is 19 characters, plus a little room
    assert!(seconds > 0.9 && seconds < 1.3, "{seconds}");
}

#[test]
fn the_last_answer_of_a_transcript() {
    let home = Home::new("last");
    let transcript = home.0.join("t.jsonl");
    std::fs::write(
        &transcript,
        "{\"type\":\"user\",\"message\":{\"content\":\"hi\"}}\n{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"\"}]}}\n",
    )
    .unwrap();
    let out = home.run(&["--machine", "--last", &format!("--transcript={}", transcript.display())], "");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "ERROR Nothing to read.");
}

#[test]
fn the_cache_and_settings_are_private() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let home = Home::new("private");
        home.run(&["--set", "speed=1.1"], "");
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&home.0.join(".config/voice-mod/config.json")), 0o600);
        assert_eq!(mode(&home.cache()), 0o700);
    }
}

#[test]
fn a_stale_pid_file_never_stops_another_process() {
    let home = Home::new("stale");
    std::fs::create_dir_all(home.cache()).unwrap();
    // a pid file left by a crashed player, now pointing at an unrelated process (this test)
    std::fs::write(home.cache().join("player.pid"), std::process::id().to_string()).unwrap();
    assert_eq!(home.lines(&["--machine", "--stop"], ""), ["IDLE"]);
    assert_eq!(home.lines(&["--machine", "--pause"], ""), ["IDLE"]);
    assert!(!home.cache().join("player.pid").exists(), "the stale pid file is cleaned up");
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn playing_is_reported_once_the_player_is_ready() {
    let home = Home::new("ready");
    let lines = home.lines(&["--machine"], "Ready check, one sentence.");
    let (_, _, pid) = playing(&lines).expect("playing");
    // the player holds its alive lock while it runs, and has said it is ready
    assert!(home.cache().join(format!("player-{pid}.alive")).exists());
    assert!(home.cache().join(format!("player-{pid}.ready")).exists());
    assert_eq!(home.lines(&["--machine", "--stop", &format!("--pid={pid}")], ""), ["STOPPED"]);
    assert!(wait_until_gone(pid));
    assert!(!home.cache().join(format!("player-{pid}.alive")).exists());
}
