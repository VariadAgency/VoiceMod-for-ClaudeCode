# Voice Mod for Claude Code

Hear your Claude Code answers. Voice Mod adds a small bar above the prompt that reads the last answer, or any text you select, out loud. It works with ElevenLabs, OpenAI, a local model on your own machine, or the voices built into macOS and Windows.

```
0: ▶ Read aloud   m: Select: off   a: Auto: off   e: ⚙ Settings   ElevenLabs · today 1,204 credits · left 412,880 credits ≈ 1,876 min
```

While it works, the bar shows what is going on:

```
⏳ Generating answer … 45 % (0 cancels)
0: ■ Stop   9: ⏸ Pause   Playing 0:12 / 0:41 · selection · excerpt from cache
```

## Features

- **One key.** Press `0` in the empty prompt (or click the button) to hear the last answer. Press it again to stop, or to cancel while it is still being generated. `9` pauses and resumes.
- **Read a selection.** Select a line in the transcript and press `0`, or turn on *Select* and it is read as soon as you let go. If that passage belongs to an answer you already listened to, it is cut from the cached audio and costs nothing.
- **Live progress.** Real generation progress, playback time, and what it cost.
- **Usage at a glance.** Credits used today and, for ElevenLabs, the remaining balance in credits and minutes.
- **24-hour cache.** Replaying an answer is free, even one you cancelled. A double press never generates twice.
- **Speed control.** 0.75× to 2× without changing the pitch, at no extra cost.
- **Made for speech.** Markdown, tables, lists, file paths, dates and symbols are turned into natural sentences. Slash commands are spoken ("run /reload-plugins" becomes "run slash reload plugins"), and code blocks are read or skipped as you like: short commands only (default), all, or none.
- **macOS and Windows.** One small native program per system. Nothing else to install: no Python, no ffmpeg.
- **English and German** interface, picked from your system language.

## Providers

| Provider | Key needed | Cost | Notes |
| --- | --- | --- | --- |
| System (default) | no | free | The voices built into macOS or Windows, offline, works right away |
| ElevenLabs | yes | credits | Best quality, real progress, free excerpts from the cache |
| OpenAI | yes | per character | `gpt-4o-mini-tts` or `tts-1` |
| Local | no | free | Any OpenAI-compatible speech server, e.g. [Kokoro-FastAPI](https://github.com/remsky/Kokoro-FastAPI) |

Switch providers, voices and speed in the settings window (`e` in the bar, or `/speak settings`).

## Requirements

- macOS 11 or newer (Apple silicon or Intel), or Windows 10/11 (x64; Windows on ARM runs it emulated)
- Claude Code with support for plugin hooks modules (built and tested with 2.1.332)
- To read selected text: Claude Code's fullscreen interface (`"tui": "fullscreen"` in `~/.claude/settings.json`)

## Install

In Claude Code:

```
/plugin marketplace add VariadAgency/VoiceMod-for-ClaudeCode
/plugin install voice-mod@voice-mod
```

Then run `/reload-plugins` or start a new session. The bar appears above the prompt.

If you use an outgoing firewall such as LuLu or Little Snitch, allow `voice-mod` once when it asks. It only talks to the provider you chose.

The engine binaries are not code-signed by a developer certificate. Installed through Claude Code (a git checkout) they run as they are; if you download the repository as a ZIP in a browser, macOS Gatekeeper or Windows SmartScreen may ask before the first start.

## API keys

Keys are stored in the system's own password store, never in a file: the keychain on macOS, the Credential Manager on Windows.

1. Copy your key.
2. Open the settings (`e`) and pick the provider. The window shows a one-line command.
3. Close the window, paste that command into the prompt and press Enter.

The command takes the key from the clipboard, puts it into the password store without it ever showing up on a command line, and clears the clipboard.

By hand instead:

- **macOS:** `security add-generic-password -a "$USER" -s voice-mod-elevenlabs -U -w` asks for the key (`voice-mod-openai` for OpenAI).
- **Windows:** Control Panel → Credential Manager → Windows Credentials → *Add a generic credential*. Address `voice-mod-elevenlabs` (or `voice-mod-openai`), any user name, the key as password.

Without a stored key, `ELEVENLABS_API_KEY` or `OPENAI_API_KEY` from the environment is used.

For ElevenLabs, give the key the permissions **Text to Speech** (required), **Voices: read** (voice list) and **User: read** (remaining balance). Voices from the ElevenLabs voice library need a paid plan; the default voices work on every plan.

## Usage

| Key | Action |
| --- | --- |
| `0` | Read the selection or the last answer; stop while playing; cancel while generating |
| `9` | Pause / resume |
| `m` | Read on select on/off (off by default, so selecting text to copy it costs nothing) |
| `a` | Read every new answer automatically on/off |
| `e` | Settings |

`0` and `9` work straight from the empty prompt, so a prompt can't start with those two digits; type a space first if you need one. The letter keys work once the bar has focus (click it, or `Ctrl+X` then `Tab`); every button can also be clicked.

`0` reads your current selection if there is one, otherwise the last answer.

Slash command: `/speak` reads aloud, `/speak stop | pause | resume | auto | select | settings` does the rest. `/vorlesen` works as well.

Several Claude Code windows share one speaker: starting playback in one stops the other. Sessions without a person (`claude -p`, the SDK) never speak.

## Settings

The settings window covers provider, voice, speed, code blocks and a voice sample. Everything is stored in a small JSON file you can also edit by hand: `~/.config/voice-mod/config.json` on macOS, `%APPDATA%\voice-mod\config.json` on Windows.

```json
{
  "provider": "elevenlabs",
  "language": "en",
  "speed": 1.25,
  "max_chars": 3000,
  "code": "short",
  "elevenlabs": { "voice_id": "JBFqnCBsd6RMkjVDRZzb", "model_id": "eleven_v4_turbo", "language_code": "en" },
  "openai": { "model": "gpt-4o-mini-tts", "voice": "coral", "instructions": "Speak naturally and clearly." },
  "local": { "base_url": "http://localhost:8880/v1", "model": "kokoro", "voice": "af_heart" },
  "system": { "voice": "Samantha" }
}
```

`language` sets the interface and how symbols are spoken (`en` or `de`; empty follows the system). `max_chars` caps very long answers (up to 12,000 characters). `code` decides what happens to code blocks: `short` reads blocks of up to three lines, such as a command to run, and skips longer ones; `all` reads every block line by line; `skip` reads none.

More system voices: on macOS under System Settings → Accessibility → Spoken Content → System Voice → Manage Voices. On Windows, Voice Mod uses the desktop voices (such as David, Zira or Hedda); voices added under Settings → Time & language → Speech are not offered to desktop programs and don't show up.

## Local models

Run any server that speaks the OpenAI speech API on your machine, for example Kokoro-FastAPI:

```
docker run -p 8880:8880 ghcr.io/remsky/kokoro-fastapi-cpu:latest
```

Then choose **Local** in the settings. Another address can be set with `voice-mod --set local.base_url=http://host:port/v1`.

## Command line

The engine (`plugin/bin/voice-mod`, or `voice-mod.exe` on Windows) also works on its own:

```
echo "Hello there" | voice-mod
voice-mod --last                 # latest Claude Code answer
voice-mod --set provider=system --set speed=1.25
voice-mod --store-key openai     # key from the clipboard into the password store
voice-mod --help
```

## Privacy

- Text you read is sent to the provider you picked. With System or Local nothing leaves your machine.
- API keys stay in the system's password store. They are never logged or written to disk. Like any key in the login keychain or the Credential Manager, they can be read by programs running under your user account.
- On Windows, storing a key reads the clipboard through PowerShell. If your organisation records PowerShell transcripts, add the key by hand instead (see API keys).
- Generated audio and its text are cached for 24 hours, readable by your user only: `~/.cache/voice-mod` on macOS, `%LOCALAPPDATA%\voice-mod` on Windows. The log there holds counts only, never text.
- Read on select is off by default: with a cloud provider, every selection you let it read is sent and billed.

## Troubleshooting

| Symptom | Fix |
| --- | --- |
| Selecting text does nothing | Turn on the fullscreen interface (see Requirements). Then press `0`, or switch the bar to `Select: on`. |
| "is unreachable" or long waits | A firewall may be holding `voice-mod` back. Allow it. |
| "balance used up" | The message shows how many credits are left and how many were needed. Top up or wait for the next billing cycle. |
| "this voice needs a paid plan" | Library voices need a paid ElevenLabs plan. Pick a default voice. |
| Balance is not shown | Give the ElevenLabs key the permission **User: read**. |
| "No local server" | Start your speech server or change `local.base_url`. |

The engine writes a short diagnostic log, `log.txt`, into its cache folder.

## Development

The engine is a Rust program in `engine/`; the plugin in `plugin/` is a Claude Code hooks module.

```
cd engine && cargo test            # unit and end-to-end tests (silent)
scripts/build.sh                   # builds plugin/bin/voice-mod (macOS universal) and voice-mod.exe
claude plugin validate plugin
claude plugin test plugin
```

`scripts/build.sh` needs the Rust targets `aarch64-apple-darwin`, `x86_64-apple-darwin` and `x86_64-pc-windows-gnu`, and MinGW for the Windows build (`brew install mingw-w64`). The plugin tests run against stand-ins, so they never call a provider or play audio. Plugin hooks modules are an early-access part of Claude Code and may change between releases.

## License

[Apache License 2.0](LICENSE)

Voice Mod is an independent project and is not affiliated with or endorsed by Anthropic. Claude and Claude Code are trademarks of Anthropic.
