//! Everything that talks to the Pumpkin host lives here, so if the API shifts
//! under a new Pumpkin release this is the only file you should need to touch.
//!
//! Verified against pumpkin-plugin-api 0.2.0+26.3-26.51 (docs.rs):
//!   CommandSender::{as_player, get_locale, send_message, has_permission, is_console}
//!   CommandNode::{literal, argument, then, execute}, ConsumedArgs::get_value -> Arg
//!   Arg::{Simple, Msg}, CommandError::CommandFailed(TextComponent)
//!   Context::{register_command, register_permission, get_data_folder}
//!
//! NOT verified (couldn't read the WIT source) - if the compiler complains,
//! it will be about one of these, and each is a one-line fix:
//!   [A] ArgumentType::String(StringType::SingleWord)   (shape of the enum)
//!   [B] PermissionDefault::Deny                        (variant name)
//!   [C] format!("{:?}", player.get_id()) as a stable id (uuid type is opaque)
//!   [H] TextComponent::click_event_run_command(&str) (the click-event method name)
//!   [E] TextComponent::text(..).color_named(NamedColor::Green) chaining
//!   [D] format!("{:?}", sender.get_locale()) -> language code

use crate::lang::{AUTO, LangSource, normalize_debug_locale};
use crate::lang::Part;
use crate::{placeholders, state, storage};
use pumpkin_plugin_api::{
    Context, Player, Server,
    command::{
        Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs,
        StringType,
    },
    command_wit::PermissionLevel,
    commands::CommandHandler,
    permission::{Permission, PermissionDefault},
    text::{NamedColor, TextComponent},
};
use tracing::warn;

const PERM_USE: &str = "simplelang:command.lang";
const PERM_RELOAD: &str = "simplelang:reload";
/// Manage placeholders (and everything else admin-only).
pub const PERM_ADMIN: &str = "simplelang:admin";
/// Use `{tags}` in chat and in commands. Denied by default, so players don't find out they can
/// expand a whole text with one word. Admins always can.
pub const PERM_PLACEHOLDERS: &str = "simplelang:placeholders.use";

// ---- small helpers -------------------------------------------------------

// Colours. Everything the plugin says is gold; filled-in values (language names, tags,
// player-supplied text) are light blue ("aqua", §b). Failures stay red.
const COLOR_TEXT: NamedColor = NamedColor::Gold;
const COLOR_VAR: NamedColor = NamedColor::Aqua;
const COLOR_ERROR: NamedColor = NamedColor::Red;

/// A message from text/variable pieces: an empty root with one coloured child per piece, so a
/// click or hover set on the root covers the whole message.
fn rich(parts: &[Part], text_color: NamedColor) -> TextComponent {
    parts.iter().fold(TextComponent::text(""), |root, part| {
        root.add_child(match part {
            Part::Text(s) => TextComponent::text(s).color_named(text_color),
            Part::Var(s) => TextComponent::text(s).color_named(COLOR_VAR),
        })
    })
}

fn error(s: &str) -> TextComponent {
    rich(&[Part::Text(s.to_string())], COLOR_ERROR)
}

/// [H] Make a message clickable: clicking it runs `command` (e.g. "/lang list").
/// UNVERIFIED API CALL: the method name is a guess. If the compiler says there's no
/// such method, look at the `click*` methods on `TextComponent` in the API docs (or
/// the compiler's "similar name" hint) and fix just this line. Every message that
/// uses this also tells players the plain command, so it still works if clicking doesn't.
fn clickable(tc: TextComponent, command: &str) -> TextComponent {
    tc.click_run_command(command)
}

/// [C] Stable per-player key used in players.json and over IPC.
pub fn player_key(player: &Player) -> String {
    format!("{:?}", player.get_id())
}

/// [D] The sender's client language, normalised to `xx_yy`.
fn client_locale(sender: &CommandSender) -> String {
    normalize_debug_locale(&format!("{:?}", sender.get_locale()))
}

fn sender_id(sender: &CommandSender) -> Option<String> {
    sender.as_player().map(|p| player_key(&p))
}

/// Translate `key` for whoever ran the command. Guard is dropped before return.
fn tr_parts(sender: &CommandSender, key: &str, args: &[String]) -> Vec<Part> {
    let id = sender_id(sender);
    let locale = client_locale(sender);
    let st = state::read();
    let lang = st.store.resolve_lang(id.as_deref(), Some(&locale));
    st.store.translate_parts(&lang, key, args)
}

fn say(sender: &CommandSender, key: &str, args: &[String]) {
    sender.send_message(rich(&tr_parts(sender, key, args), COLOR_TEXT));
}

fn say_click(sender: &CommandSender, key: &str, args: &[String], command: &str) {
    let msg = rich(&tr_parts(sender, key, args), COLOR_TEXT);
    sender.send_message(clickable(msg, command));
}

fn fail(sender: &CommandSender, key: &str, args: &[String]) -> CommandError {
    CommandError::CommandFailed(rich(&tr_parts(sender, key, args), COLOR_ERROR))
}

fn fail_click(sender: &CommandSender, key: &str, args: &[String], command: &str) -> CommandError {
    let msg = rich(&tr_parts(sender, key, args), COLOR_ERROR);
    CommandError::CommandFailed(clickable(msg, command))
}

// ---- /lang ---------------------------------------------------------------

/// `/lang` - show the current language and how to change it.
struct Show;
impl CommandHandler for Show {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let id = sender_id(&sender);
        let locale = client_locale(&sender);
        let (lang, source, restricted_list) = {
            let st = state::read();
            let lang = st.store.resolve_lang(id.as_deref(), Some(&locale));
            // A curated list is short enough to show right here.
            let list = st.store.is_restricted().then(|| st.store.describe().join(", "));
            (lang, st.store.source(id.as_deref()), list)
        };
        // "(detected from your game settings)" is only true when we really followed them;
        // for a chosen language or the server's default, just state the language.
        let key = if source == LangSource::Auto {
            "simplelang.current.auto"
        } else {
            "simplelang.current.set"
        };
        say(&sender, key, &[lang]);
        match restricted_list {
            Some(list) => say(&sender, "simplelang.available", &[list]),
            // Otherwise don't dump 100+ languages into chat: point at `/lang list` instead.
            None => say_click(&sender, "simplelang.available.hint", &[], "/lang list"),
        }
        say(&sender, "simplelang.usage", &[]);
        Ok(1)
    }
}

/// `/lang list` - the languages players can choose: every translated language, or the
/// server's own supported list if the owner set one.
struct List;
impl CommandHandler for List {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let available = state::read().store.describe().join(", ");
        say(&sender, "simplelang.available", &[available]);
        Ok(1)
    }
}

/// `/lang <code>` - choose a language.
struct SetLang;
impl CommandHandler for SetLang {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Some(player) = sender.as_player() else {
            return Err(fail(&sender, "simplelang.set.players_only", &[]));
        };
        let raw = match args.get_value("language") {
            Arg::Simple(s) | Arg::Msg(s) => s,
            _ => return Err(CommandError::CommandFailed(error("Expected a language code"))),
        };
        let id = player_key(&player);

        let outcome = {
            let mut st = state::write();
            // What they typed -> a language code -> one this server supports (if it limits them).
            let resolved = st
                .store
                .resolve_code(&raw)
                .and_then(|code| st.store.map_to_supported(&code));
            match resolved {
                Some(code) => {
                    st.store.set_pref(&id, &code);
                    let label = st.store.label(&code);
                    // Selectable (Minecraft lists it) but no strings yet?
                    let untranslated = !st.store.is_translated(&code);
                    Ok((st.dir.clone(), st.store.prefs().clone(), label, untranslated))
                }
                None => Err(()),
            }
        };

        match outcome {
            Ok((dir, prefs, label, untranslated)) => {
                if let Err(e) = storage::save_prefs(&dir, &prefs) {
                    warn!("could not save players.json: {e}");
                }
                say(&sender, "simplelang.set.ok", &[label.clone()]);
                if untranslated {
                    say(&sender, "simplelang.set.untranslated", &[label]);
                }
                Ok(1)
            }
            // {1} is only used by language files from v0.1.0 ("Available: {1}"); new ones ignore it.
            Err(()) => Err(fail_click(
                &sender,
                "simplelang.set.unknown",
                &[raw, "/lang list".to_string()],
                "/lang list",
            )),
        }
    }
}

/// `/lang auto` - follow the game's language setting (even if the server has a default).
struct Auto;
impl CommandHandler for Auto {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Some(player) = sender.as_player() else {
            return Err(fail(&sender, "simplelang.set.players_only", &[]));
        };
        let key = player_key(&player);
        let locale = client_locale(&sender);
        let (dir, prefs, effective) = {
            let mut st = state::write();
            st.store.set_pref(&key, AUTO);
            // The language they'll actually see (their game's, or the closest supported one).
            let effective = st.store.resolve_lang(Some(&key), Some(&locale));
            (st.dir.clone(), st.store.prefs().clone(), effective)
        };
        if let Err(e) = storage::save_prefs(&dir, &prefs) {
            warn!("could not save players.json: {e}");
        }
        say(&sender, "simplelang.auto.ok", &[effective]);
        Ok(1)
    }
}

/// `/lang reload` - re-read `lang/*.json` without restarting the server.
struct Reload;
impl CommandHandler for Reload {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        if !(is_admin(&sender).await || sender.has_permission(PERM_RELOAD.to_string()).await) {
            return Err(fail(&sender, "simplelang.reload.denied", &[]));
        }
        let dir = state::read().dir.clone();
        let files = storage::load_files(&dir);
        let count = files.len();
        let config = storage::load_config(&dir);
        let problems = {
            let mut st = state::write();
            st.store.set_files(files);
            st.store.set_aliases(storage::load_aliases(&dir));
            st.store
                .placeholders_mut()
                .set_all(storage::load_placeholders(&dir));
            storage::apply_config(&mut st.store, &config)
        };
        for problem in &problems {
            warn!("config.json: {problem}");
        }
        say(&sender, "simplelang.reload.ok", &[count.to_string()]);
        Ok(1)
    }
}

// ---- /lang placeholder ---------------------------------------------------
//
// Messages use the `simplelang.ph.*` keys so they follow the admin's language too.

/// Console, `simplelang:admin`, or (only if `ops_can_admin` is on in config.json) a full op.
async fn is_admin(sender: &CommandSender) -> bool {
    if sender.is_console() || sender.has_permission(PERM_ADMIN.to_string()).await {
        return true;
    }
    let ops_allowed = state::read().store.ops_can_admin();
    ops_allowed && sender.has_permission_level(PermissionLevel::Four)
}

fn text_arg(args: &ConsumedArgs, name: &str) -> Option<String> {
    match args.get_value(name) {
        Arg::Simple(s) | Arg::Msg(s) => Some(s),
        _ => None,
    }
}

/// Turn what the admin typed ("pt_br", "portugues"...) into a language code.
fn language_arg(sender: &CommandSender, args: &ConsumedArgs) -> Result<String, CommandError> {
    let raw = text_arg(args, "plang")
        .ok_or_else(|| CommandError::CommandFailed(error("Expected a language")))?;
    let found = state::read().store.resolve_code(&raw);
    found.ok_or_else(|| fail(sender, "simplelang.ph.unknown_lang", &[raw]))
}

fn tag_arg(sender: &CommandSender, args: &ConsumedArgs) -> Result<String, CommandError> {
    let raw = text_arg(args, "tag")
        .ok_or_else(|| CommandError::CommandFailed(error("Expected a placeholder tag")))?;
    placeholders::clean_tag(&raw)
        .map_err(|e| fail(sender, "simplelang.ph.bad_tag", &[e]))
}

/// Write placeholders.json from a snapshot taken under the lock (the lock is already dropped).
fn persist_placeholders(dir: &std::path::Path, map: &placeholders::Map) {
    if let Err(e) = storage::save_placeholders(dir, map) {
        warn!("could not save placeholders.json: {e}");
    }
}

/// How a tag is written in chat, following the configured style.
fn shown(tag: &str) -> String {
    if state::read().store.placeholders().syntax().braces {
        format!("{{{tag}}}")
    } else {
        format!("%{tag}%")
    }
}

/// `/lang placeholder add <tag> <language> <text>`
struct PlaceholderAdd;
impl CommandHandler for PlaceholderAdd {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        if !is_admin(&sender).await {
            return Err(fail(&sender, "simplelang.ph.denied", &[]));
        }
        let tag = tag_arg(&sender, &args)?;
        let lang = language_arg(&sender, &args)?;
        let text = text_arg(&args, "text")
            .ok_or_else(|| CommandError::CommandFailed(error("Expected the text")))?;
        let text = text.trim().to_string();
        if text.is_empty() {
            return Err(fail(&sender, "simplelang.ph.text_empty", &[]));
        }
        if text.chars().count() > placeholders::MAX_TEXT_LEN {
            return Err(fail(
                &sender,
                "simplelang.ph.text_long",
                &[placeholders::MAX_TEXT_LEN.to_string()],
            ));
        }

        let (dir, snapshot, replaced, label) = {
            let mut st = state::write();
            let replaced = st.store.placeholders_mut().add(&tag, &lang, &text);
            let label = st.store.label(&lang);
            (st.dir.clone(), st.store.placeholders().all().clone(), replaced, label)
        };
        persist_placeholders(&dir, &snapshot);

        let key = if replaced { "simplelang.ph.updated" } else { "simplelang.ph.added" };
        say(&sender, key, &[shown(&tag), label, text]);
        Ok(1)
    }
}

/// `/lang placeholder delete <tag> [language]`
struct PlaceholderDelete;
impl CommandHandler for PlaceholderDelete {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        if !is_admin(&sender).await {
            return Err(fail(&sender, "simplelang.ph.denied", &[]));
        }
        let tag = tag_arg(&sender, &args)?;
        let lang = if text_arg(&args, "plang").is_some() {
            Some(language_arg(&sender, &args)?)
        } else {
            None
        };

        let (dir, snapshot, removed) = {
            let mut st = state::write();
            let removed = st.store.placeholders_mut().remove(&tag, lang.as_deref());
            (st.dir.clone(), st.store.placeholders().all().clone(), removed)
        };
        if !removed {
            return Err(match &lang {
                Some(l) => fail(&sender, "simplelang.ph.no_text", &[shown(&tag), l.clone()]),
                None => fail(&sender, "simplelang.ph.no_tag", &[shown(&tag)]),
            });
        }
        persist_placeholders(&dir, &snapshot);

        match &lang {
            Some(l) => say(&sender, "simplelang.ph.removed_lang", &[l.clone(), shown(&tag)]),
            None => say(&sender, "simplelang.ph.removed_tag", &[shown(&tag)]),
        }
        Ok(1)
    }
}

/// `/lang placeholder list [tag]`
struct PlaceholderList;
impl CommandHandler for PlaceholderList {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        if !is_admin(&sender).await {
            return Err(fail(&sender, "simplelang.ph.denied", &[]));
        }
        let wanted = if text_arg(&args, "tag").is_some() {
            Some(tag_arg(&sender, &args)?)
        } else {
            None
        };

        // Build every line under the lock, then send after dropping it.
        let lines: Vec<Vec<Part>> = {
            let st = state::read();
            let ph = st.store.placeholders();
            match &wanted {
                Some(tag) => match ph.get(tag) {
                    Some(langs) => langs
                        .iter()
                        .map(|(l, t)| {
                            vec![Part::Text(format!("  {l}: ")), Part::Var(t.clone())]
                        })
                        .collect(),
                    None => Vec::new(),
                },
                None => ph
                    .all()
                    .iter()
                    .map(|(tag, langs)| {
                        vec![
                            Part::Text("  ".to_string()),
                            Part::Var(tag.clone()),
                            Part::Text(format!(
                                " ({})",
                                langs.keys().cloned().collect::<Vec<_>>().join(", ")
                            )),
                        ]
                    })
                    .collect(),
            }
        };

        if lines.is_empty() {
            match &wanted {
                Some(tag) => say(&sender, "simplelang.ph.no_tag", &[shown(tag)]),
                None => say(&sender, "simplelang.ph.list_empty", &[]),
            }
            return Ok(1);
        }
        match &wanted {
            Some(tag) => sender.send_message(rich(
                &[Part::Var(shown(tag)), Part::Text(":".to_string())],
                COLOR_TEXT,
            )),
            None => say(&sender, "simplelang.ph.list_head", &[]),
        }
        for line in lines {
            sender.send_message(rich(&line, COLOR_TEXT));
        }
        Ok(1)
    }
}

// ---- registration --------------------------------------------------------

pub async fn register(context: &Context) -> pumpkin_plugin_api::Result<()> {
    context.register_permission(&Permission {
        node: PERM_USE.to_string(),
        description: "Allows using /lang to choose a language".to_string(),
        default: PermissionDefault::Allow,
        children: Vec::new(),
    })?;
    context.register_permission(&Permission {
        node: PERM_RELOAD.to_string(),
        description: "Allows /lang reload".to_string(),
        default: PermissionDefault::Deny, // [B]
        children: Vec::new(),
    })?;

    context.register_permission(&Permission {
        node: PERM_ADMIN.to_string(),
        description: "Allows managing placeholders with /lang placeholder".to_string(),
        default: PermissionDefault::Deny,
        children: Vec::new(),
    })?;

    context.register_permission(&Permission {
        node: PERM_PLACEHOLDERS.to_string(),
        description: "Allows using placeholders like {tag} in chat and commands".to_string(),
        default: PermissionDefault::Deny,
        children: Vec::new(),
    })?;

    let word = || ArgumentType::String(StringType::SingleWord);
    let placeholder = CommandNode::literal("placeholder")
        .then(
            CommandNode::literal("add").then(
                CommandNode::argument("tag", &word()).then(
                    CommandNode::argument("plang", &word()).then(
                        CommandNode::argument("text", &ArgumentType::String(StringType::Greedy))
                            .execute(PlaceholderAdd),
                    ),
                ),
            ),
        )
        .then(
            CommandNode::literal("delete").then(
                CommandNode::argument("tag", &word())
                    .execute(PlaceholderDelete)
                    .then(CommandNode::argument("plang", &word()).execute(PlaceholderDelete)),
            ),
        )
        .then(
            CommandNode::literal("list").execute(PlaceholderList).then(
                CommandNode::argument("tag", &word()).execute(PlaceholderList),
            ),
        );

    let names = ["lang".to_string()];
    let command = Command::new(&names, "Choose the language used for server messages")
        .execute(Show)
        .then(CommandNode::literal("auto").execute(Auto))
        .then(CommandNode::literal("list").execute(List))
        .then(CommandNode::literal("reload").execute(Reload))
        .then(placeholder)
        .then(
            CommandNode::argument("language", &ArgumentType::String(StringType::SingleWord)) // [A]
                .execute(SetLang),
        );

    context.register_command(command, PERM_USE.to_string()).await;
    Ok(())
}
