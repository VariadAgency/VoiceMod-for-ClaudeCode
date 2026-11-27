//! Decoding, speed change without pitch change, and the player process.

use crate::paths::paths;
use rodio::{Decoder, OutputStream, Sink, Source, buffer::SamplesBuffer};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub struct Pcm {
    pub samples: Vec<f32>,
    pub channels: u16,
    pub rate: u32,
}

impl Pcm {
    pub fn seconds(&self) -> f64 {
        let frames = self.samples.len() / self.channels.max(1) as usize;
        frames as f64 / self.rate.max(1) as f64
    }

    /// The part between two points in seconds.
    pub fn slice(mut self, from: f64, to: f64) -> Pcm {
        let ch = self.channels.max(1) as usize;
        let frame = |s: f64| ((s.max(0.0) * self.rate as f64) as usize).min(self.samples.len() / ch);
        let (a, b) = (frame(from), frame(to));
        if b > a {
            self.samples = self.samples[a * ch..b * ch].to_vec();
        }
        self
    }
}

pub fn decode(path: &Path) -> Result<Pcm, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let decoder = Decoder::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let (channels, rate) = (decoder.channels(), decoder.sample_rate());
    let samples: Vec<f32> = decoder.convert_samples::<f32>().collect();
    if samples.is_empty() || channels == 0 || rate == 0 {
        return Err("empty audio".into());
    }
    Ok(Pcm { samples, channels, rate })
}

pub fn duration(path: &Path) -> Option<f64> {
    decode(path).ok().map(|p| p.seconds())
}

/// Plays `samples` faster or slower without changing the pitch (WSOLA: overlapping windows,
/// each placed where it continues the previous one best).
pub fn stretch(samples: &[f32], channels: u16, rate: u32, speed: f64) -> Vec<f32> {
    let ch = channels.max(1) as usize;
    let frames = samples.len() / ch;
    let n = ((f64::from(rate) * 0.030) as usize).max(64) & !1; // 30 ms window
    if (speed - 1.0).abs() < 0.01 || frames < 2 * n {
        return samples.to_vec();
    }
    let mono: Vec<f32> = (0..frames).map(|f| samples[f * ch..f * ch + ch].iter().sum::<f32>() / ch as f32).collect();
    let hop_out = n / 2;
    let hop_in = hop_out as f64 * speed;
    let tolerance = (f64::from(rate) * 0.012) as isize; // search ±12 ms
    let window: Vec<f32> =
        (0..n).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos()).collect();
    let out_frames = (frames as f64 / speed) as usize + n;
    let mut out = vec![0f32; out_frames * ch];
    let mut weight = vec![0f32; out_frames];
    let mut previous = 0usize;
    let mut k = 0usize;
    loop {
        let nominal = (k as f64 * hop_in).round() as usize;
        let out_pos = k * hop_out;
        if nominal + n >= frames || out_pos + n > out_frames {
            break;
        }
        let start = if k == 0 {
            0
        } else {
            let natural = previous + hop_out; // what would follow the last window seamlessly
            let score = |c: usize, stride: usize| {
                let (mut dot, mut energy) = (0f32, 1e-9f32);
                let mut i = 0;
                while i < n {
                    dot += mono[natural + i] * mono[c + i];
                    energy += mono[c + i] * mono[c + i];
                    i += stride;
                }
                dot / energy.sqrt()
            };
            let fits = |c: isize| c >= 0 && (c as usize) + n < frames && natural + n < frames;
            // coarse search over the whole range, then a fine one around the best spot
            let (mut best, mut best_score) = (nominal, f32::MIN);
            let mut offset = -tolerance;
            while offset <= tolerance {
                let c = nominal as isize + offset;
                if fits(c) {
                    let v = score(c as usize, 8);
                    if v > best_score {
                        (best, best_score) = (c as usize, v);
                    }
                }
                offset += 8;
            }
            let coarse = best as isize;
            best_score = f32::MIN;
            for c in coarse - 7..=coarse + 7 {
                if fits(c) {
                    let v = score(c as usize, 4);
                    if v > best_score {
                        (best, best_score) = (c as usize, v);
                    }
                }
            }
            best
        };
        for i in 0..n {
            let w = window[i];
            let src = (start + i) * ch;
            let dst = (out_pos + i) * ch;
            for c in 0..ch {
                out[dst + c] += w * samples[src + c];
            }
            weight[out_pos + i] += w;
        }
        previous = start;
        k += 1;
    }
    let written = (k * hop_out + n).min(out_frames);
    for f in 0..written {
        if weight[f] > 1e-3 {
            for c in 0..ch {
                out[f * ch + c] /= weight[f];
            }
        }
    }
    out.truncate(written * ch);
    out
}

// ---------- the player process ----------

/// How long a paused player waits before it gives up.
const MAX_PAUSE: Duration = Duration::from_secs(30 * 60);

/// Runs as its own process: holds its alive lock, plays, reports when the sound starts,
/// follows the control file (pause, resume, stop) and exits.
pub fn run_player(path: &Path, speed: f64, from: f64, to: f64) -> i32 {
    let pid = std::process::id();
    let control = paths().control(pid);
    // held for the whole run: proves to other processes that this pid is still our player
    let alive = open_lock(&paths().alive(pid)).and_then(|f| f.lock().map(|()| f));
    let result = (|| -> Result<(), String> {
        let mut pcm = decode(path)?;
        if to > from && from >= 0.0 {
            pcm = pcm.slice(from, to);
        }
        let samples = stretch(&pcm.samples, pcm.channels, pcm.rate, speed);
        let seconds = samples.len() as f64 / f64::from(pcm.channels) / f64::from(pcm.rate);
        if std::env::var_os("VOICE_MOD_SILENT").is_some() {
            // for tests and machines without sound: keep time, follow the control file
            let _ = std::fs::write(paths().ready(pid), "");
            return follow_control(&control, seconds, |_| {}, || false);
        }
        let (_stream, handle) = OutputStream::try_default().map_err(|e| format!("no audio output: {e}"))?;
        let sink = Sink::try_new(&handle).map_err(|e| format!("no audio output: {e}"))?;
        sink.append(SamplesBuffer::new(pcm.channels, pcm.rate, samples));
        let _ = std::fs::write(paths().ready(pid), "");
        follow_control(
            &control,
            seconds + 2.0,
            |action| match action {
                "pause" => sink.pause(),
                "resume" => sink.play(),
                _ => {}
            },
            || sink.empty(),
        )
    })();
    let _ = std::fs::remove_file(&control);
    let _ = std::fs::remove_file(paths().ready(pid));
    if read_pid(&paths().pidfile()) == Some(pid) {
        let _ = std::fs::remove_file(paths().pidfile());
    }
    drop(alive);
    let _ = std::fs::remove_file(paths().alive(pid));
    if let Err(e) = result {
        crate::cache::log(&format!("player failed: {e}"));
        return 1;
    }
    0
}

fn follow_control(
    control: &Path,
    seconds: f64,
    mut act: impl FnMut(&str),
    finished: impl Fn() -> bool,
) -> Result<(), String> {
    let mut left = Duration::from_secs_f64(seconds.max(0.0));
    let mut paused_since: Option<Instant> = None;
    let mut last = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(40));
        let now = Instant::now();
        if paused_since.is_none() {
            left = left.saturating_sub(now - last);
        }
        last = now;
        if let Ok(action) = std::fs::read_to_string(control) {
            let _ = std::fs::remove_file(control);
            match action.trim() {
                "stop" => return Ok(()),
                "pause" if paused_since.is_none() => {
                    paused_since = Some(now);
                    act("pause");
                }
                "resume" if paused_since.is_some() => {
                    paused_since = None;
                    act("resume");
                }
                _ => {}
            }
        }
        if paused_since.is_some_and(|since| now - since > MAX_PAUSE) {
            return Ok(()); // nobody came back for it
        }
        if (paused_since.is_none() && finished()) || left.is_zero() {
            return Ok(());
        }
    }
}

/// Opens (never truncates) a file used as a lock.
fn open_lock(path: &Path) -> std::io::Result<File> {
    std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path)
}

fn read_pid(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Starts the player as a separate process that outlives this one.
pub fn spawn_player(path: &Path, speed: f64, from: f64, to: f64) -> std::io::Result<u32> {
    let exe = std::env::current_exe()?;
    let mut cmd = Command::new(exe);
    cmd.arg("--player")
        .arg(path)
        .arg(format!("{speed:.3}"))
        .arg(format!("{from:.3}"))
        .arg(format!("{to:.3}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
        use windows_sys::Win32::System::Console::{
            GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        };
        use windows_sys::Win32::System::Threading::{
            CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS,
        };
        // The player must not inherit this process's pipes from Claude Code, or Claude Code
        // would wait for the clip to end before it sees this process finish.
        for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: GetStdHandle returns this process's own handle (or null), which stays valid.
            unsafe {
                let handle = GetStdHandle(which);
                if !handle.is_null() && handle as isize != -1 {
                    SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
                }
            }
        }
        let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
        cmd.creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB);
        if let Ok(child) = cmd.spawn() {
            return Ok(child.id());
        }
        cmd.creation_flags(flags); // the job may forbid breaking away
    }
    Ok(cmd.spawn()?.id())
}

// ---------- processes ----------

/// Whether `pid` is a player that is still running: it holds its alive lock.
/// A pid file left behind by a crashed player, or a pid the system reused, never counts.
fn is_live_player(pid: u32) -> bool {
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    let Ok(file) = std::fs::OpenOptions::new().write(true).open(paths().alive(pid)) else {
        return false;
    };
    match file.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => true,
        _ => {
            drop(file);
            let _ = std::fs::remove_file(paths().alive(pid));
            false
        }
    }
}

/// Whether a process with this pid exists at all. Never signals it.
#[cfg(unix)]
fn process_exists(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else { return false };
    // SAFETY: signal 0 only checks that the process exists.
    pid > 0
        && (unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}

#[cfg(windows)]
fn process_exists(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: the handle is checked before use and closed.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let alive = GetExitCodeProcess(handle, &mut code) != 0 && code == STILL_ACTIVE as u32;
        CloseHandle(handle);
        alive
    }
}

/// Ends a child process this program started itself (a speech process that stopped answering).
pub fn kill_child(pid: u32) {
    if pid == 0 || pid == std::process::id() {
        return;
    }
    #[cfg(unix)]
    // SAFETY: plain signal to our own child process.
    unsafe {
        libc::kill(pid as i32, libc::SIGKILL);
    }
    #[cfg(windows)]
    terminate(pid);
}

/// Ends a process. Only ever called for a pid proven to be a live player, or our own child.
fn terminate(pid: u32) {
    if pid == 0 || pid == std::process::id() {
        return;
    }
    #[cfg(unix)]
    // SAFETY: plain signal to a pid that holds our player's alive lock.
    unsafe {
        libc::kill(pid as i32, libc::SIGTERM);
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
        // SAFETY: the handle is checked before use and closed.
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !handle.is_null() {
                TerminateProcess(handle, 1);
                CloseHandle(handle);
            }
        }
    }
}

/// The pid of the playing Voice Mod player, if any.
pub fn current_player() -> Option<u32> {
    let pid = read_pid(&paths().pidfile())?;
    if is_live_player(pid) {
        Some(pid)
    } else {
        let _ = std::fs::remove_file(paths().pidfile());
        let _ = std::fs::remove_file(paths().control(pid));
        None
    }
}

/// pause, resume or stop a live player.
pub fn control(pid: u32, action: &str) {
    if !is_live_player(pid) {
        return;
    }
    let _ = crate::cache::write_atomic(&paths().control(pid), action);
    if action != "stop" {
        return;
    }
    let deadline = Instant::now() + Duration::from_millis(400);
    while Instant::now() < deadline && is_live_player(pid) {
        std::thread::sleep(Duration::from_millis(20));
    }
    if is_live_player(pid) {
        terminate(pid);
    }
    let _ = std::fs::remove_file(paths().control(pid));
    if read_pid(&paths().pidfile()) == Some(pid) {
        let _ = std::fs::remove_file(paths().pidfile());
    }
}

pub enum PlayError {
    /// The player could not open a sound output (or read the audio).
    NoOutput,
    Io(std::io::Error),
}

/// Stops what plays, starts `path` and waits until the sound starts; returns the player's pid.
pub fn play(path: &Path, speed: f64, from: f64, to: f64) -> Result<u32, PlayError> {
    std::fs::create_dir_all(&paths().cache).map_err(PlayError::Io)?;
    let lock = open_lock(&paths().player_lock()).map_err(PlayError::Io)?;
    lock.lock().map_err(PlayError::Io)?;
    if let Some(old) = current_player() {
        control(old, "stop");
    }
    let pid = spawn_player(path, speed, from, to).map_err(PlayError::Io)?;
    crate::cache::write_atomic(&paths().pidfile(), &pid.to_string()).map_err(PlayError::Io)?;
    // decoding and the speed change take a moment for long clips; report only once it sounds
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if paths().ready(pid).exists() {
            return Ok(pid);
        }
        if !process_exists(pid) {
            return Err(PlayError::NoOutput);
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    Ok(pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(seconds: f64, rate: u32) -> Vec<f32> {
        (0..(seconds * rate as f64) as usize)
            .map(|i| (2.0 * std::f32::consts::PI * 220.0 * i as f32 / rate as f32).sin() * 0.5)
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn faster_playback_is_shorter_and_keeps_the_level() {
        let input = tone(3.0, 22050);
        for speed in [0.75, 1.25, 1.5, 2.0] {
            let out = stretch(&input, 1, 22050, speed);
            let ratio = out.len() as f64 / input.len() as f64;
            assert!((ratio - 1.0 / speed).abs() < 0.05, "speed {speed}: ratio {ratio}");
            assert!(out.iter().all(|v| v.is_finite()));
            let level = rms(&out[2000..out.len() - 2000]) / rms(&input);
            assert!((0.85..1.15).contains(&level), "speed {speed}: level {level}");
        }
    }

    #[test]
    fn normal_speed_leaves_the_audio_alone() {
        let input = tone(0.5, 22050);
        assert_eq!(stretch(&input, 1, 22050, 1.0), input);
    }

    #[test]
    fn the_pitch_stays_the_same() {
        // count zero crossings per second: the frequency must not change with the speed
        let rate = 22050;
        let input = tone(2.0, rate);
        let out = stretch(&input, 1, rate, 1.5);
        let crossings = |x: &[f32]| x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64;
        let f_in = crossings(&input) / (input.len() as f64 / rate as f64);
        let f_out = crossings(&out) / (out.len() as f64 / rate as f64);
        assert!((f_out / f_in - 1.0).abs() < 0.05, "{f_in} Hz became {f_out} Hz");
    }

    #[test]
    fn stereo_is_stretched_per_channel() {
        let mono = tone(2.0, 16000);
        let stereo: Vec<f32> = mono.iter().flat_map(|v| [*v, -*v]).collect();
        let out = stretch(&stereo, 2, 16000, 1.25);
        assert_eq!(out.len() % 2, 0);
        assert!(out.chunks(2).skip(100).take(1000).all(|f| (f[0] + f[1]).abs() < 1e-4));
    }
}
