//! Admin-defined placeholders: one tag, a different text per language.
//!
//! `/lang placeholder add training pt_br Treinamento` makes `{training}` turn into
//! "Treinamento" for players whose language is Portuguese (Brazil), and into whatever the
//! admin set for everyone else. Placeholders work inside every translated message and,
//! through the IPC `format` op, inside any text another plugin hands to SimpleLang.
//!
//! Stored in `placeholders.json` as `{ "training": { "en_us": "Training", "pt_br": "Treinamento" } }`.

use std::collections::BTreeMap;

/// tag -> (language code -> text)
pub type Map = BTreeMap<String, BTreeMap<String, String>>;

pub const MAX_TAG_LEN: usize = 48;
pub const MAX_TEXT_LEN: usize = 512;
/// How many times a placeholder's text may itself contain placeholders.
const MAX_DEPTH: u8 = 4;

/// Commands that print their text straight away, so expanding when it is typed is right.
/// Commands that STORE text (an NPC's dialogue, a sign, a motd) are deliberately not here: they
/// must keep `{tag}` so their plugin can expand it with the IPC `format` op for each viewer.
pub const DEFAULT_COMMANDS: &[&str] = &["say", "me", "msg", "tell", "w", "teammsg", "tm", "title"];

pub fn default_commands() -> Vec<String> {
    DEFAULT_COMMANDS.iter().map(|s| s.to_string()).collect()
}

/// The command name of a typed line: `/Minecraft:Say hi` -> `say`.
pub fn command_name(line: &str) -> String {
    let first = line.trim().trim_start_matches('/').split_whitespace().next().unwrap_or("");
    let first = first.rsplit(':').next().unwrap_or(first);
    first.to_ascii_lowercase()
}

/// For `/msg Bob text` (also `tell`, `w`): the name of the one player who will read it.
/// Selectors such as `@a` have no single reader, so they give `None`.
pub fn direct_target(line: &str) -> Option<String> {
    let mut words = line.trim().trim_start_matches('/').split_whitespace();
    if !matches!(command_name(words.next()?).as_str(), "msg" | "tell" | "w") {
        return None;
    }
    let target = words.next()?;
    (!target.starts_with('@')).then(|| target.to_string())
}

/// Which delimiters are recognised. Set from `config.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Syntax {
    /// `{tag}`
    pub braces: bool,
    /// `%tag%` (PlaceholderAPI style)
    pub percent: bool,
}

impl Default for Syntax {
    fn default() -> Self {
        Self {
            braces: true,
            percent: false,
        }
    }
}

/// Lowercases a tag and checks it. Letters, digits, `_`, `-` and `.` only, and not purely
/// digits (`{0}`, `{1}` are message arguments).
pub fn clean_tag(raw: &str) -> Result<String, String> {
    let tag = raw.trim().trim_start_matches('{').trim_end_matches('}');
    let tag = tag.trim_matches('%').to_ascii_lowercase();
    if tag.is_empty() {
        return Err("the tag is empty".to_string());
    }
    if tag.len() > MAX_TAG_LEN {
        return Err(format!("the tag is longer than {MAX_TAG_LEN} characters"));
    }
    if !tag
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.'))
    {
        return Err("tags may only contain letters, digits, _ - and .".to_string());
    }
    if tag.chars().all(|c| c.is_ascii_digit()) {
        return Err("a tag can't be only digits ({0}, {1}... are message arguments)".to_string());
    }
    Ok(tag)
}

/// What to do with `{tags}` that players type in chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ChatMode {
    /// Leave chat alone (the default).
    #[default]
    Off,
    /// Expand once, in the sender's language, and let the normal chat pipeline carry on.
    Sender,
    /// Send each player their own version. Only used for messages that contain a placeholder.
    EachPlayer,
}

impl ChatMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "off" | "false" | "none" => Some(Self::Off),
            "sender" => Some(Self::Sender),
            "each_player" | "per_player" | "each" => Some(Self::EachPlayer),
            _ => None,
        }
    }
}

pub struct Placeholders {
    map: Map,
    syntax: Syntax,
    chat: ChatMode,
    /// Lower-case names of the commands whose text gets expanded. Empty = none.
    commands: Vec<String>,
}

impl Default for Placeholders {
    fn default() -> Self {
        Self {
            map: Map::new(),
            syntax: Syntax::default(),
            chat: ChatMode::default(),
            commands: default_commands(),
        }
    }
}

impl Placeholders {
    pub fn set_all(&mut self, map: Map) {
        self.map = map;
    }

    pub fn all(&self) -> &Map {
        &self.map
    }

    pub fn set_syntax(&mut self, syntax: Syntax) {
        self.syntax = syntax;
    }

    pub fn syntax(&self) -> Syntax {
        self.syntax
    }

    pub fn set_chat(&mut self, mode: ChatMode) {
        self.chat = mode;
    }

    pub fn chat(&self) -> ChatMode {
        self.chat
    }

    pub fn set_commands(&mut self, names: Vec<String>) {
        self.commands = names.iter().map(|n| command_name(n)).collect();
    }

    /// Is this typed command line one whose text should be expanded?
    pub fn expands_command(&self, line: &str) -> bool {
        let name = command_name(line);
        !name.is_empty() && self.commands.iter().any(|c| *c == name)
    }

    /// Sets the text of `tag` in `lang` (already a normalised language code).
    /// Returns `true` if it replaced an existing text.
    pub fn add(&mut self, tag: &str, lang: &str, text: &str) -> bool {
        self.map
            .entry(tag.to_string())
            .or_default()
            .insert(lang.to_string(), text.to_string())
            .is_some()
    }

    /// Removes one language of a tag, or the whole tag when `lang` is `None`.
    /// A tag with no languages left disappears. Returns whether anything was removed.
    pub fn remove(&mut self, tag: &str, lang: Option<&str>) -> bool {
        match lang {
            None => self.map.remove(tag).is_some(),
            Some(lang) => {
                let Some(langs) = self.map.get_mut(tag) else {
                    return false;
                };
                let removed = langs.remove(lang).is_some();
                if langs.is_empty() {
                    self.map.remove(tag);
                }
                removed
            }
        }
    }

    pub fn get(&self, tag: &str) -> Option<&BTreeMap<String, String>> {
        self.map.get(tag)
    }

    /// The text of `tag`: the first language in `chain` that has one, else any language
    /// that has one (a Portuguese name beats a raw `{tag}` showing up in chat).
    fn value(&self, tag: &str, chain: &[String]) -> Option<&str> {
        let langs = self.map.get(tag)?;
        chain
            .iter()
            .find_map(|l| langs.get(l))
            .or_else(|| langs.values().next())
            .map(String::as_str)
    }

    /// Replaces every known placeholder in `text`. `chain` is the player's language
    /// fallback order (`Store::chain`). Unknown placeholders are left exactly as written.
    pub fn apply(&self, text: &str, chain: &[String]) -> String {
        if self.map.is_empty() || !(self.syntax.braces || self.syntax.percent) {
            return text.to_string();
        }
        self.expand(text, chain, 0)
    }

    fn expand(&self, text: &str, chain: &[String], depth: u8) -> String {
        let (braces, percent) = (self.syntax.braces, self.syntax.percent);
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(pos) = rest.find(|c| (c == '{' && braces) || (c == '%' && percent)) {
            out.push_str(&rest[..pos]);
            let open = rest.as_bytes()[pos] as char;
            let close = if open == '{' { '}' } else { '%' };
            let after = &rest[pos + 1..];
            if let Some(end) = after.find(close) {
                let name = &after[..end];
                if name.len() <= MAX_TAG_LEN {
                    if let Some(value) = self.value(&name.to_ascii_lowercase(), chain) {
                        if depth < MAX_DEPTH {
                            out.push_str(&self.expand(value, chain, depth + 1));
                        } else {
                            out.push_str(value);
                        }
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
            // Not a placeholder: keep the delimiter and look again right after it, so
            // "50% of %name%" still finds `%name%`.
            out.push(open);
            rest = after;
        }
        out.push_str(rest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|s| s.to_string()).collect()
    }

    fn sample() -> Placeholders {
        let mut p = Placeholders::default();
        p.add("training", "en_us", "Training");
        p.add("training", "pt_br", "Treinamento");
        p
    }

    #[test]
    fn picks_the_players_language() {
        let p = sample();
        assert_eq!(p.apply("Talk to {training}", &chain(&["pt_br", "en_us"])), "Talk to Treinamento");
        assert_eq!(p.apply("Talk to {training}", &chain(&["de_de", "en_us"])), "Talk to Training");
    }

    #[test]
    fn falls_back_to_any_language_rather_than_showing_the_tag() {
        let mut p = Placeholders::default();
        p.add("npc", "pt_br", "Guarda");
        assert_eq!(p.apply("{npc}", &chain(&["en_us"])), "Guarda");
    }

    #[test]
    fn unknown_and_numeric_tags_are_left_alone() {
        let p = sample();
        assert_eq!(p.apply("{nope} {0} {", &chain(&["en_us"])), "{nope} {0} {");
    }

    #[test]
    fn percent_style_is_opt_in() {
        let mut p = sample();
        assert_eq!(p.apply("%training%", &chain(&["en_us"])), "%training%");
        p.set_syntax(Syntax { braces: false, percent: true });
        assert_eq!(p.apply("%training% {training}", &chain(&["en_us"])), "Training {training}");
        assert_eq!(p.apply("50% of %training%", &chain(&["pt_br"])), "50% of Treinamento");
    }

    #[test]
    fn tags_are_case_insensitive() {
        assert_eq!(sample().apply("{Training}", &chain(&["en_us"])), "Training");
    }

    #[test]
    fn nesting_works_and_loops_stop() {
        let mut p = Placeholders::default();
        p.add("a", "en_us", "[{b}]");
        p.add("b", "en_us", "x");
        assert_eq!(p.apply("{a}", &chain(&["en_us"])), "[x]");
        p.add("loop", "en_us", "{loop}");
        assert_eq!(p.apply("{loop}", &chain(&["en_us"])), "{loop}");
    }

    #[test]
    fn remove_language_then_tag() {
        let mut p = sample();
        assert!(p.remove("training", Some("pt_br")));
        assert!(!p.remove("training", Some("pt_br")));
        assert!(p.remove("training", Some("en_us")));
        assert!(p.get("training").is_none());
        p.add("x", "en_us", "1");
        assert!(p.remove("x", None));
    }

    #[test]
    fn only_listed_commands_are_expanded() {
        let mut p = Placeholders::default();
        assert!(p.expands_command("say {hello}"));
        assert!(p.expands_command("/Minecraft:SAY {hello}"));
        assert!(!p.expands_command("npc dialogue set {hello}"));
        assert!(!p.expands_command(""));
        p.set_commands(vec!["/Announce".to_string()]);
        assert!(p.expands_command("announce hi"));
        assert!(!p.expands_command("say hi"));
        p.set_commands(Vec::new());
        assert!(!p.expands_command("say hi"));
    }

    #[test]
    fn direct_commands_name_their_reader() {
        assert_eq!(direct_target("msg Bob hi {hello}").as_deref(), Some("Bob"));
        assert_eq!(direct_target("/Minecraft:TELL Ana hi").as_deref(), Some("Ana"));
        assert_eq!(direct_target("w Bob").as_deref(), Some("Bob"));
        assert_eq!(direct_target("msg @a hi"), None);
        assert_eq!(direct_target("say hi"), None);
        assert_eq!(direct_target("msg"), None);
    }

    #[test]
    fn chat_mode_parses() {
        assert_eq!(ChatMode::parse("each_player"), Some(ChatMode::EachPlayer));
        assert_eq!(ChatMode::parse("Sender"), Some(ChatMode::Sender));
        assert_eq!(ChatMode::parse("off"), Some(ChatMode::Off));
        assert_eq!(ChatMode::parse("??"), None);
    }

    #[test]
    fn tag_validation() {
        assert_eq!(clean_tag("{Hello}").as_deref(), Ok("hello"));
        assert_eq!(clean_tag("%npc.name%").as_deref(), Ok("npc.name"));
        assert!(clean_tag("12").is_err());
        assert!(clean_tag("a b").is_err());
        assert!(clean_tag("").is_err());
    }

    #[test]
    fn non_ascii_text_is_fine() {
        let mut p = Placeholders::default();
        p.add("hello", "pt_br", "olá");
        assert_eq!(p.apply("é {hello} ü", &chain(&["pt_br"])), "é olá ü");
    }
}
