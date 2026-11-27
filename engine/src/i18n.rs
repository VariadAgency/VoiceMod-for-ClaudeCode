//! Interface texts in English and German.

use std::sync::OnceLock;

static LANG: OnceLock<&'static str> = OnceLock::new();

/// Sets the language once, from the settings or the system ("de" or "en").
pub fn set_language(code: &str) {
    let lang = if code.to_lowercase().starts_with("de") { "de" } else { "en" };
    let _ = LANG.set(lang);
}

pub fn language() -> &'static str {
    LANG.get().copied().unwrap_or("en")
}

const EN: &[(&str, &str)] = &[
    ("busy", "Something is already being generated."),
    ("nothing", "Nothing to read."),
    ("no_key", "No {name} key stored. Open the settings to see how to add one."),
    ("quota", "ElevenLabs balance used up.{rest}"),
    ("quota_rest", " {left} credits left, {need} needed."),
    ("bad_key", "{name} key is invalid or expired (401)."),
    ("paid_voice", "ElevenLabs: this voice needs a paid plan."),
    ("limit", "{name}: rate limit or balance reached (429). {msg}"),
    ("http", "{name} error {code}: {msg}"),
    ("unreachable", "{name} is unreachable: {reason}"),
    ("local_down", "No local server at {url}. Start it or change the address in the settings."),
    ("no_audio", "{name} returned no audio."),
    ("voice_failed", "The {system} voice \u{201c}{voice}\u{201d} did not work."),
    ("no_system_voice", "This system has no built-in voice that Voice Mod can use."),
    ("no_audio_device", "No audio output found."),
    ("bad_audio", "The audio could not be read."),
    ("cached", "Playing from the cache ({sec} s, free)."),
    ("excerpt", "Playing an excerpt from the cache ({sec} s, free)."),
    ("reading", "Reading {chars} characters ({sec} s, {cost} {unit})."),
    ("cancelled", "Cancelled. The audio is cached, playing it later is free."),
    ("stopped", "Stopped."),
    ("idle", "Nothing was playing."),
    ("paused", "Paused."),
    ("resumed", "Resumed."),
    ("saved", "Saved."),
    ("unknown_setting", "Unknown setting: {x}"),
    ("unknown_provider", "Unknown provider: {x}"),
    ("cannot_set", "{what} cannot be set for {provider}."),
    ("local_up", "Local server is running."),
    ("local_missing", "No server at {url}, e.g. start Kokoro-FastAPI."),
    ("key_saved", "{name} key saved in the {store}. The clipboard was cleared."),
    ("key_empty", "The clipboard holds no key. Copy your {name} key first."),
    ("key_failed", "The key could not be saved in the {store}."),
    ("no_store", "This system has no password store Voice Mod can use. Set {env} instead."),
    ("no_secret", "{name} needs no key."),
    ("unexpected", "Something went wrong: {kind}"),
    ("code", "Code block skipped."),
    ("cut", "\u{2026} rest shortened."),
    ("link", "link"),
    ("to", "to"),
    ("until", "to"),
    ("and", "and"),
    ("plus", "plus"),
    ("slash", "slash"),
    ("store", "keychain"),
    ("store_windows", "Windows Credential Manager"),
    ("sample", "Hi! This is how I sound when I read your Claude Code answers."),
];

const DE: &[(&str, &str)] = &[
    ("busy", "Es wird gerade schon etwas erzeugt."),
    ("nothing", "Nichts zum Vorlesen gefunden."),
    ("no_key", "Kein {name}-Key hinterlegt. In den Einstellungen steht, wie du ihn hinzufügst."),
    ("quota", "ElevenLabs-Guthaben aufgebraucht.{rest}"),
    ("quota_rest", " Noch {left} Credits, nötig wären {need}."),
    ("bad_key", "{name}-Key ungültig oder abgelaufen (401)."),
    ("paid_voice", "ElevenLabs: Diese Stimme braucht ein bezahltes Abo."),
    ("limit", "{name}: Limit oder Guthaben erreicht (429). {msg}"),
    ("http", "{name}-Fehler {code}: {msg}"),
    ("unreachable", "{name} nicht erreichbar: {reason}"),
    ("local_down", "Kein lokaler Server unter {url}. Server starten oder Adresse in den Einstellungen ändern."),
    ("no_audio", "{name} hat kein Audio geliefert."),
    ("voice_failed", "Die {system}-Stimme \u{201e}{voice}\u{201c} ging nicht."),
    ("no_system_voice", "Auf diesem System gibt es keine eingebaute Stimme, die Voice Mod nutzen kann."),
    ("no_audio_device", "Keine Audioausgabe gefunden."),
    ("bad_audio", "Das Audio ließ sich nicht lesen."),
    ("cached", "Aus dem Speicher ({sec} s, kostenlos)."),
    ("excerpt", "Ausschnitt aus dem Speicher ({sec} s, kostenlos)."),
    ("reading", "Lese {chars} Zeichen vor ({sec} s, {cost} {unit})."),
    ("cancelled", "Abgebrochen. Das Audio ist gespeichert, später abspielen kostet nichts."),
    ("stopped", "Gestoppt."),
    ("idle", "Es lief nichts."),
    ("paused", "Pausiert."),
    ("resumed", "Weiter."),
    ("saved", "Gespeichert."),
    ("unknown_setting", "Unbekannte Einstellung: {x}"),
    ("unknown_provider", "Unbekannter Anbieter: {x}"),
    ("cannot_set", "{what} lässt sich bei {provider} nicht einstellen."),
    ("local_up", "Lokaler Server läuft."),
    ("local_missing", "Kein Server unter {url}, z. B. Kokoro-FastAPI starten."),
    ("key_saved", "{name}-Key in der {store} gespeichert. Die Zwischenablage wurde geleert."),
    ("key_empty", "In der Zwischenablage liegt kein Key. Erst den {name}-Key kopieren."),
    ("key_failed", "Der Key ließ sich nicht in der {store} speichern."),
    ("no_store", "Auf diesem System gibt es keinen Passwortspeicher für Voice Mod. Setz stattdessen {env}."),
    ("no_secret", "{name} braucht keinen Key."),
    ("unexpected", "Da ging etwas schief: {kind}"),
    ("code", "Codeblock ausgelassen."),
    ("cut", "\u{2026} Rest gekürzt."),
    ("link", "Link"),
    ("to", "zu"),
    ("until", "bis"),
    ("and", "und"),
    ("plus", "plus"),
    ("slash", "Slash"),
    ("store", "Schlüsselbund"),
    ("store_windows", "Windows-Anmeldeinformationsverwaltung"),
    ("sample", "Hallo! So klinge ich, wenn ich dir deine Claude-Code-Antworten vorlese."),
];

/// The text for `key` in the current language.
pub fn t(key: &str) -> &'static str {
    text_in(language(), key)
}

pub fn text_in(lang: &str, key: &str) -> &'static str {
    let table = if lang == "de" { DE } else { EN };
    table.iter().chain(EN.iter()).find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or("")
}

/// The text for `key` with `{name}` style placeholders filled in.
pub fn tf(key: &str, args: &[(&str, &str)]) -> String {
    let mut s = t(key).to_string();
    for (name, value) in args {
        s = s.replace(&format!("{{{name}}}"), value);
    }
    s
}

/// The name of the password store on this system.
pub fn store_name() -> &'static str {
    if cfg!(windows) { t("store_windows") } else { t("store") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_german_text_has_an_english_one() {
        for (key, _) in DE {
            assert!(EN.iter().any(|(k, _)| k == key), "missing English text for {key}");
        }
        for (key, _) in EN {
            assert!(DE.iter().any(|(k, _)| k == key), "missing German text for {key}");
        }
    }

    #[test]
    fn placeholders_are_filled() {
        assert_eq!(text_in("de", "stopped"), "Gestoppt.");
        let s = EN.iter().find(|(k, _)| *k == "bad_key").unwrap().1.replace("{name}", "OpenAI");
        assert_eq!(s, "OpenAI key is invalid or expired (401).");
    }
}
