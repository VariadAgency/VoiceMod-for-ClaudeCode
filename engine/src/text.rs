//! Turning Claude Code answers into text that sounds natural when spoken.

use crate::i18n::{language, t};
use fancy_regex::{Captures, Regex};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

macro_rules! re {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect($pattern));
    };
}

re!(CODE_BLOCK, r"(?s)```[^\n]*\n?(.*?)(```|$)");
re!(TAG, r"<[^>\n]+>");
re!(LINK, r"!?\[([^\]]+)\]\([^)]+\)");
re!(URL, r"https?://\S+");
re!(TABLE_RULE, r"(?m)^[ \t]*\|?[ \t]*:?-{3,}[^\n]*$");
re!(TABLE_START, r"(?m)^[ \t]*\|");
re!(TABLE_END, r"(?m)\|[ \t]*$");
re!(TABLE_CELL, r"[ \t]*\|[ \t]*");
re!(HEADING, r"(?m)^[ \t]{0,3}#{1,6}[ \t]*");
re!(LIST_MARK, r"(?m)^[ \t]*(?:[-*+•]|\d+[.)])[ \t]+");
re!(EMPHASIS, r"(\*\*|__|~~|`)");
re!(LONE_MARK, r"(?<!\w)[*_](?=\S)|(?<=\S)[*_](?!\w)");
// a slash command like /reload-plugins, but not a path (/usr/bin, ~/x, a/b, ./file.txt)
re!(SLASH_COMMAND, r"(?<![\w/.~:-])/([A-Za-z][\w-]*)(?![\w/]|\.\w)");
re!(ISO_DATE, r"\b(\d{4})-(\d{2})-(\d{2})\b");
re!(RANGE, r"(?<=\d)\s*[-–]\s*(?=\d)");
re!(SPACED_DASH, r"\s+[-–—]+\s+");
re!(WIN_PATH, r"[A-Za-z]:\\(?:[\w.@+-]+\\)*([\w.@+-]+)\\?");
re!(ABS_PATH, r"(?:~|\.{1,2})?/(?:[\w.@+-]+/)+([\w.@+-]+)/?");
re!(REL_PATH, r"\b(?:[\w.@+-]+/){2,}([\w.@+-]+)/?");
re!(SHORT_PATH, r"(?:~|\.{1,2})/([\w.@+-]+)");
re!(SLASH, r"(?<=\w)/(?=\w)");
re!(HYPHEN, r"(?<=[^\W\d_])-(?=[^\W\d_])");
re!(PLUS, r"(?<=\w)\s*\+\s*(?=\w)");
re!(SYMBOLS, r"[#@~^=<>{}\[\]/*]");
re!(PICTOGRAPHS, r"[\p{So}\p{Sk}\p{Co}]");
re!(TRAILING_SPACE, r"[ \t]+\n");
re!(LINE_END, r"(?<=[^\s.!?:;,])\n+");
re!(WHITESPACE, r"[ \t\n]+");
re!(SPACE_BEFORE_MARK, r"\s+([,.!?:;])");
re!(COMMAS, r"(,\s*){2,}");
re!(DOUBLE_DOT, r"\.\s*\.");

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// How code blocks are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeMode {
    /// Every code block is replaced by "Code block skipped."
    Skip,
    /// Short blocks (commands: up to 3 lines, 200 characters) are read, longer ones skipped.
    Short,
    /// Every code block is read, line by line.
    All,
}

impl CodeMode {
    pub const NAMES: [&'static str; 3] = ["skip", "short", "all"];

    pub fn parse(name: &str) -> Option<CodeMode> {
        match name {
            "skip" => Some(CodeMode::Skip),
            "short" => Some(CodeMode::Short),
            "all" => Some(CodeMode::All),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            CodeMode::Skip => "skip",
            CodeMode::Short => "short",
            CodeMode::All => "all",
        }
    }
}

/// A code block as it is spoken: its lines (without a shell prompt), or the skip notice.
fn code_block(c: &Captures<'_, str>, mode: CodeMode) -> String {
    let body = c.get(1).map_or("", |m| m.as_str());
    let lines: Vec<&str> = body
        .lines()
        .map(|l| l.trim().trim_start_matches("$ ").trim_start_matches("> ").trim())
        .filter(|l| !l.is_empty())
        .collect();
    let read = match mode {
        CodeMode::Skip => false,
        CodeMode::Short => lines.len() <= 3 && body.chars().count() <= 200,
        CodeMode::All => true,
    };
    if read && !lines.is_empty() { format!("\n{}\n", lines.join("\n")) } else { format!("\n{}\n", t("code")) }
}

fn sub(re: &Regex, text: &str, with: &str) -> String {
    re.replace_all(text, |_: &Captures<'_, str>| with.to_string()).into_owned()
}

fn keep_group(re: &Regex, text: &str) -> String {
    re.replace_all(text, |c: &Captures<'_, str>| c.get(1).map_or("", |m| m.as_str()).to_string()).into_owned()
}

fn iso_date(c: &Captures<'_, str>) -> String {
    let n = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<u32>().ok()).unwrap_or(0);
    let (year, month, day) = (n(1), n(2), n(3));
    if !(1..=12).contains(&month) {
        return c.get(0).map_or(String::new(), |m| m.as_str().to_string());
    }
    if language() == "de" {
        format!("{day}.{month}.{year}")
    } else {
        format!("{} {day}, {year}", MONTHS[month as usize - 1])
    }
}

/// Markdown and symbols to sentences; long text is cut at a sentence end before `max_chars`.
pub fn speakable(text: &str, max_chars: usize, code: CodeMode) -> String {
    // the rules are made for answers, not megabytes: cut very long input first
    let text: String = text.chars().take(max_chars.saturating_mul(4) + 2000).collect();
    let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\u{feff}', "");
    let mut s = CODE_BLOCK.replace_all(&text, |c: &Captures<'_, str>| code_block(c, code)).into_owned();
    s = sub(&TAG, &s, " ");
    s = keep_group(&LINK, &s);
    s = sub(&URL, &s, t("link"));
    s = sub(&TABLE_RULE, &s, "");
    s = sub(&TABLE_START, &s, "");
    s = sub(&TABLE_END, &s, "");
    s = sub(&TABLE_CELL, &s, ", ");
    s = sub(&HEADING, &s, "");
    s = sub(&LIST_MARK, &s, "");
    s = sub(&EMPHASIS, &s, "");
    s = sub(&LONE_MARK, &s, "");
    s = SLASH_COMMAND
        .replace_all(&s, |c: &Captures<'_, str>| format!(" {} {} ", t("slash"), c.get(1).map_or("", |m| m.as_str())))
        .into_owned();
    s = s.replace('→', &format!(" {} ", t("to"))).replace('←', " ").replace(['·', '•'], ", ");
    s = ISO_DATE.replace_all(&s, iso_date).into_owned();
    s = sub(&RANGE, &s, &format!(" {} ", t("until")));
    s = sub(&SPACED_DASH, &s, ", ");
    s = s.replace(['–', '—'], ", ");
    s = keep_group(&WIN_PATH, &s);
    s = keep_group(&ABS_PATH, &s);
    s = keep_group(&REL_PATH, &s);
    s = keep_group(&SHORT_PATH, &s);
    s = sub(&SLASH, &s, " ");
    s = sub(&HYPHEN, &s, " ");
    s = s.replace('&', &format!(" {} ", t("and"))).replace(['_', '\\'], " ");
    s = sub(&PLUS, &s, &format!(" {} ", t("plus")));
    s = sub(&SYMBOLS, &s, " ");
    s = sub(&PICTOGRAPHS, &s, "");
    s = sub(&TRAILING_SPACE, &s, "\n");
    s = sub(&LINE_END, &s, ". ");
    s = sub(&WHITESPACE, &s, " ");
    s = SPACE_BEFORE_MARK
        .replace_all(&s, |c: &Captures<'_, str>| c.get(1).map_or("", |m| m.as_str()).to_string())
        .into_owned();
    s = sub(&COMMAS, &s, ", ");
    s = sub(&DOUBLE_DOT, &s, ".");
    let s = s.trim_matches(|c| c == ' ' || c == ',').to_string();
    shorten(s, max_chars)
}

fn shorten(s: String, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s;
    }
    let cut = t("cut");
    let keep = max_chars.saturating_sub(cut.chars().count() + 1).max(1);
    let head: String = s.chars().take(keep).collect();
    let end = [". ", "! ", "? "].iter().filter_map(|p| head.rfind(p)).max();
    let head = match end {
        Some(i) if i > head.len() / 2 => head[..=i].to_string(),
        _ => head,
    };
    format!("{head} {cut}")
}

/// Letters and digits only, lower case, with the character index of each in the original text.
pub fn normalized(text: &str) -> (Vec<char>, Vec<usize>) {
    let mut chars = Vec::new();
    let mut pos = Vec::new();
    for (i, c) in text.chars().enumerate() {
        if c.is_alphanumeric() {
            let mut lower = c.to_lowercase();
            let first = lower.next().unwrap_or(c);
            chars.push(if lower.next().is_none() { first } else { c });
            pos.push(i);
        }
    }
    (chars, pos)
}

/// Whether a voice name or id points at an English voice (for the right sample sentence).
pub fn is_english_voice(voice: &str) -> bool {
    static NAMES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[ab][fm]_|English|Englisch|en[-_][A-Z]{2}|\b(Samantha|Daniel|Fred|Kathy|Ralph|Junior|David|Zira|Mark|Hazel|George|Susan)\b")
            .unwrap()
    });
    NAMES.is_match(voice).unwrap_or(false)
}

/// The latest assistant answer of a transcript; without one, of the most recently changed transcript.
pub fn last_answer(transcript: Option<&Path>) -> String {
    // a given transcript is never swapped for another session's
    let path = match transcript {
        Some(p) => p.to_path_buf(),
        None => match newest_transcript() {
            Some(p) => p,
            None => return String::new(),
        },
    };
    let Ok(content) = std::fs::read_to_string(&path) else {
        return String::new();
    };
    let mut parts: Vec<String> = Vec::new();
    for line in content.lines() {
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if entry.get("isSidechain").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let content = entry.pointer("/message/content");
        match entry.get("type").and_then(|v| v.as_str()) {
            Some("user") => {
                if entry.get("isMeta").and_then(serde_json::Value::as_bool).unwrap_or(false) || is_command(content) {
                    continue; // a slash command or its output is not a new question
                }
                let is_prompt = match content {
                    Some(serde_json::Value::String(_)) => true,
                    Some(serde_json::Value::Array(blocks)) => {
                        blocks.iter().any(|b| b.get("type").and_then(|v| v.as_str()) == Some("text"))
                    }
                    _ => false,
                };
                if is_prompt {
                    parts.clear(); // a real prompt starts a new answer; tool results do not
                }
            }
            Some("assistant") => {
                if let Some(serde_json::Value::Array(blocks)) = content {
                    for b in blocks {
                        if b.get("type").and_then(|v| v.as_str()) == Some("text")
                            && let Some(text) = b.get("text").and_then(|v| v.as_str())
                            && !text.trim().is_empty()
                        {
                            parts.push(text.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    parts.pop().unwrap_or_default()
}

/// Logged slash commands and their output (`<command-name>`, `<local-command-stdout>`, …).
fn is_command(content: Option<&serde_json::Value>) -> bool {
    let text = match content {
        Some(serde_json::Value::String(s)) => s.as_str(),
        Some(serde_json::Value::Array(blocks)) => {
            blocks.iter().find_map(|b| b.get("text").and_then(serde_json::Value::as_str)).unwrap_or("")
        }
        _ => "",
    };
    let text = text.trim_start();
    text.starts_with("<command-") || text.starts_with("<local-command-")
}

fn newest_transcript() -> Option<PathBuf> {
    let base = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::paths::home().join(".claude"))
        .join("projects");
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for project in std::fs::read_dir(base).ok()?.flatten() {
        let Ok(files) = std::fs::read_dir(project.path()) else { continue };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            if let Ok(modified) = file.metadata().and_then(|m| m.modified())
                && newest.as_ref().is_none_or(|(t, _)| modified > *t)
            {
                newest = Some((modified, path));
            }
        }
    }
    newest.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speak_en(text: &str) -> String {
        crate::i18n::set_language("en");
        speakable(text, 3000, CodeMode::Skip)
    }

    #[test]
    fn slash_commands_are_spoken_but_paths_are_not() {
        assert_eq!(speak_en("Run `/reload-plugins` now."), "Run slash reload plugins now.");
        assert_eq!(speak_en("Type /speak settings, then /stop."), "Type slash speak settings, then slash stop.");
        assert_eq!(speak_en("It is in /usr/local/bin and a/b."), "It is in bin and a b.");
    }

    #[test]
    fn code_blocks_follow_the_setting() {
        crate::i18n::set_language("en");
        let short = "Install it:\n```bash\n$ npm install\n```\nDone.";
        let long = "Code:\n```rust\nfn a() {}\nfn b() {}\nfn c() {}\nfn d() {}\n```\nDone.";
        assert_eq!(speakable(short, 3000, CodeMode::Skip), "Install it: Code block skipped. Done.");
        assert_eq!(speakable(short, 3000, CodeMode::Short), "Install it: npm install. Done.");
        assert_eq!(speakable(long, 3000, CodeMode::Short), "Code: Code block skipped. Done.");
        assert_eq!(speakable(long, 3000, CodeMode::All), "Code: fn a(). fn b(). fn c(). fn d(). Done.");
        assert_eq!(CodeMode::parse("all"), Some(CodeMode::All));
        assert_eq!(CodeMode::parse("loud"), None);
    }

    #[test]
    fn markdown_becomes_sentences() {
        let text = "## Result\n\n- **Key** works → [docs](https://x.y)\n- `~/bin/test` runs\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```bash\nls -la\n```\nDone.";
        assert_eq!(speak_en(text), "Result. Key works to docs. test runs. A, B. 1, 2. Code block skipped. Done.");
    }

    #[test]
    fn symbols_paths_and_dates_are_spoken_naturally() {
        assert_eq!(speak_en("Sketch/Feedback - Year - Month - Day"), "Sketch Feedback, Year, Month, Day");
        assert_eq!(speak_en("On 2026-11-27, pages 10-15"), "On November 27, 2026, pages 10 to 15");
        assert_eq!(speak_en(r"see C:\Users\me\notes.md and ~/a/b/c.txt"), "see notes.md and c.txt");
        assert_eq!(speak_en("ready ✅ to go 🚀"), "ready to go");
        assert_eq!(speak_en("cats & dogs, a + b"), "cats and dogs, a plus b");
    }

    #[test]
    fn windows_line_ends_still_make_pauses() {
        assert_eq!(speak_en("Title\r\n- first item\r\n- second item\r\nDone"), "Title. first item. second item. Done");
    }

    #[test]
    fn huge_input_does_not_break_the_rules() {
        crate::i18n::set_language("en");
        let text = "word ".repeat(40_000);
        assert!(speakable(&text, 3000, CodeMode::Skip).ends_with("rest shortened."));
    }

    #[test]
    fn long_text_is_cut_at_a_sentence() {
        crate::i18n::set_language("en");
        let text = "One sentence here. ".repeat(50);
        let out = speakable(&text, 100, CodeMode::Skip);
        assert!(out.chars().count() <= 100, "{out}");
        assert!(out.ends_with("rest shortened."));
        assert!(out.contains("here. "));
    }

    #[test]
    fn normalized_keeps_positions() {
        let (chars, pos) = normalized("Hi, İx!");
        assert_eq!(chars.iter().collect::<String>(), "hiİx");
        assert_eq!(pos, vec![0, 1, 4, 5]);
    }

    #[test]
    fn english_voices_are_recognised() {
        assert!(is_english_voice("af_heart"));
        assert!(is_english_voice("Microsoft Zira Desktop"));
        assert!(is_english_voice("Eddy (Englisch (UK))"));
        assert!(!is_english_voice("Anna (Deutsch (Deutschland))"));
    }

    #[test]
    fn the_last_answer_follows_the_last_prompt() {
        let dir = std::env::temp_dir().join(format!("voice-mod-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("t.jsonl");
        let lines = [
            r#"{"type":"user","message":{"content":"first question"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"old answer"}]}}"#,
            r#"{"type":"user","message":{"content":"second question"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"working on it"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"ok"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"final answer"}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"subagent"}]}}"#,
        ];
        let mut lines = lines.to_vec();
        lines.push(r#"{"type":"user","message":{"content":"<command-name>/speak</command-name>"}}"#);
        lines.push(r#"{"type":"user","isMeta":true,"message":{"content":"Caveat: local command"}}"#);
        lines.push(
            r#"{"type":"user","message":{"content":"<local-command-stdout>Reading aloud.</local-command-stdout>"}}"#,
        );
        std::fs::write(&file, lines.join("\n")).unwrap();
        assert_eq!(last_answer(Some(&file)), "final answer");
        assert_eq!(last_answer(Some(&dir.join("missing.jsonl"))), "", "never another session's answer");
        std::fs::remove_dir_all(dir).ok();
    }
}
