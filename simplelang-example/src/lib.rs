//! # SimpleLang example: using SimpleLang as an OPTIONAL dependency
//!
//! This plugin has one command, `/langtest`, which replies with a sentence in
//! the player's own language, as chosen with SimpleLang's `/lang` command.
//!
//! The point of this file is the pattern. If you write a plugin and want it to
//! support extra languages *when the server owner has SimpleLang installed*,
//! but still work perfectly when they don't, do exactly this:
//!
//! 1. **Don't declare SimpleLang in `PluginMetadata::dependencies`.**
//!    Declaring it makes your plugin refuse to load without it. Leaving it out
//!    keeps SimpleLang optional; the server owner chooses.
//! 2. **Talk to SimpleLang over IPC** with JSON messages (`call_simplelang`).
//!    If SimpleLang isn't installed, the call fails cleanly and you get
//!    `SimpleLangError::NotAvailable`.
//! 3. **Keep a built-in English text** (`ENGLISH`) for every message. When
//!    SimpleLang is missing, send that yourself. Your plugin never depends on
//!    SimpleLang to say something.
//! 4. **Register your strings** with SimpleLang (`ensure_registered`), under
//!    your own namespace so they can't collide with other plugins.
//! 5. **Ask SimpleLang to deliver** the message (`send_with_simplelang`). It
//!    picks the player's language, falls back to English per key if a
//!    translation is missing, and sends it.
//!
//! 6. **Admin-written text** (`/langnote`): text a server admin types, which may contain
//!    SimpleLang placeholders like `{hello}`. Store it EXACTLY as typed and let SimpleLang
//!    expand it, per player, when you show it: `send` with `"text"` for a player,
//!    `format` for anything else (like the console). See the `/langnote` section below.
//!
//! ## Load order caveat
//! Without a declared dependency, Pumpkin doesn't promise SimpleLang loads
//! before your plugin. So registration in `on_load` may fail even though
//! SimpleLang IS installed. That's why `ensure_registered` is retried every
//! time a message is about to be sent, until it succeeds once.
//!
//! ## Try it
//! `/langtest`, then `/lang portugues`, `/langtest`, `/lang german`, `/langtest`.
//! Placeholders: `/lang placeholder add hello en_us Hello`, `... pt_br Olá`, then
//! `/langnote set {hello}, {0}!` and `/langnote show`; change `/lang` and show it again.
//! Remove SimpleLang from `plugins/` and `/langtest` still works, in English.

use pumpkin_plugin_api::{
    Context, Plugin, PluginMetadata, Server, ipc,
    command::{
        Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs,
        StringType,
    },
    commands::CommandHandler,
    permission::{Permission, PermissionDefault},
    text::TextComponent,
};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::{info, warn};

// ---- configuration -------------------------------------------------------

/// SimpleLang's plugin id, which is the target of every IPC call.
const SIMPLELANG: &str = "simplelang";

/// Your plugin's namespace in SimpleLang. Lowercase letters, digits, `_` and
/// `-` only. Use something unique to your plugin. ("simplelang" is reserved.)
const NAMESPACE: &str = "langexample";

/// The key as SimpleLang knows it: `<namespace>.<key you registered>`.
/// Below we register the entry "fox", so the full key is "langexample.fox".
const KEY: &str = "langexample.fox";

/// Permission nodes MUST start with your plugin's own name (see `metadata`).
const PERM: &str = "simplelang-example:command.langtest";
const PERM_NOTE: &str = "simplelang-example:command.langnote";

/// Step 3: the built-in English text. This is what players see if SimpleLang
/// isn't installed, and it's also registered as the `en_us` translation.
const ENGLISH: &str = "Testing the lang file! The quick brown fox jumps over the lazy dog.";

/// Step 4: your translations: (language code, text). Codes look like `en_us`,
/// `pt_br`, `de_de`. Players whose language isn't listed here get English.
/// Placeholders like `{0}` and `{1}` are filled from the `args` you send.
const STRINGS: &[(&str, &str)] = &[
    ("en_us", ENGLISH),
    (
        "pt_br",
        "Testando o arquivo de idioma! A rápida raposa marrom pula sobre o cão preguiçoso.",
    ),
    (
        "de_de",
        "Teste der Sprachdatei! Der schnelle braune Fuchs springt über den faulen Hund.",
    ),
];

// ---- talking to SimpleLang (step 2) --------------------------------------

/// Why a SimpleLang call didn't work. The distinction matters: "not installed"
/// is normal and silent; "failed" means something is actually wrong.
enum SimpleLangError {
    /// SimpleLang isn't installed (or isn't loaded yet). Not an error.
    NotAvailable,
    /// SimpleLang is there but rejected or garbled the request.
    Failed(String),
}

/// Remembers that registration already succeeded, so we only do it once.
static REGISTERED: AtomicBool = AtomicBool::new(false);

/// Send one JSON request to SimpleLang and return its JSON reply.
///
/// `ipc::send_ipc_message` returns a NESTED result:
///  - outer `Err(())`  -> the call never reached a plugin (SimpleLang missing)
///  - inner `Err(msg)` -> SimpleLang received it and returned an error
///
/// Every SimpleLang reply has `"ok": true|false`; `false` becomes `Failed`.
async fn call_simplelang(request: &Value) -> Result<Value, SimpleLangError> {
    let bytes =
        serde_json::to_vec(request).map_err(|e| SimpleLangError::Failed(e.to_string()))?;

    let reply = ipc::send_ipc_message(SIMPLELANG.to_string(), bytes)
        .await
        .map_err(|_| SimpleLangError::NotAvailable)?
        .map_err(SimpleLangError::Failed)?;

    let reply: Value = serde_json::from_slice(&reply)
        .map_err(|e| SimpleLangError::Failed(format!("bad reply from SimpleLang: {e}")))?;

    if reply["ok"] == true {
        Ok(reply)
    } else {
        Err(SimpleLangError::Failed(reply.to_string()))
    }
}

/// Step 4: give SimpleLang our strings, once per language. Safe to call
/// repeatedly: after the first success it returns immediately.
///
/// The `register` operation:
///   { "op": "register", "namespace": "...", "lang": "de_de",
///     "entries": { "fox": "..." } }
/// Entry keys become `<namespace>.<key>`.
async fn ensure_registered() -> Result<(), SimpleLangError> {
    if REGISTERED.load(Ordering::Relaxed) {
        return Ok(());
    }
    for (lang, text) in STRINGS {
        call_simplelang(&json!({
            "op": "register",
            "namespace": NAMESPACE,
            "lang": lang,
            "entries": { "fox": text },
        }))
        .await?;
    }
    REGISTERED.store(true, Ordering::Relaxed);
    Ok(())
}

/// Step 5: ask SimpleLang to deliver `KEY` to one player, in their language.
///
/// The `send` operation:
///   { "op": "send", "to": "<player name>", "key": "...", "args": [...],
///     "channel": "chat" | "actionbar" | "title" }
/// (`"title"` also accepts an optional `"subtitle_key"`.)
///
/// There's also `"op": "broadcast"` (same fields, no `"to"`): everyone online
/// gets the message, each in their own language.
///
/// Need the translated string itself instead (to build your own title, GUI
/// text, etc.)? Use `"op": "translate"` with `"key"`, `"args"` and
/// `"player"` / `"client_locale"`; the reply has `"text"`. See SimpleLang's README.
async fn send_with_simplelang(player_name: &str) -> Result<(), SimpleLangError> {
    ensure_registered().await?;
    call_simplelang(&json!({
        "op": "send",
        "to": player_name,
        "key": KEY,
        "args": [],
        "channel": "chat",
    }))
    .await?;
    Ok(())
}

// ---- admin-written text: /langnote (step 6) -----------------------------

/// The note an admin set with `/langnote set`, kept EXACTLY as typed, `{hello}` and all.
/// Never expand it when saving: expand it when you SHOW it, once per viewer, so each player
/// sees their own language even if they change language later. (A real plugin would save
/// this to a file; a static is enough for the demo.)
static NOTE: Mutex<String> = Mutex::new(String::new());

/// Show `text` to one player. SimpleLang expands the server's `{placeholders}` for THAT
/// player's language, fills `{0}` from `args`, and delivers it.
///
///   { "op": "send", "to": "<player>", "text": "...", "args": ["<player>"], "channel": "chat" }
///
/// Give EITHER "key" (a registered string, as in `/langtest`) OR "text" (free text like this).
async fn send_text_with_simplelang(player: &str, text: &str) -> Result<(), SimpleLangError> {
    call_simplelang(&json!({
        "op": "send",
        "to": player,
        "text": text,
        "args": [player],
        "channel": "chat",
    }))
    .await?;
    Ok(())
}

/// Same, for everybody online: each player gets it in their own language.
/// (`args` are the same for everyone, so none here.)
async fn broadcast_text_with_simplelang(text: &str) -> Result<usize, SimpleLangError> {
    let reply = call_simplelang(&json!({ "op": "broadcast", "text": text })).await?;
    Ok(reply["delivered"].as_u64().unwrap_or(0) as usize)
}

/// When you want the finished string instead (to style it yourself, or because the viewer
/// is not a player, like the console), ask for it with `format`. Leave `player` out and you
/// get the server's default language; add `"player"` and `"client_locale"` for a player's.
async fn format_with_simplelang(text: &str) -> Result<String, SimpleLangError> {
    let reply = call_simplelang(&json!({ "op": "format", "text": text })).await?;
    Ok(reply["text"].as_str().unwrap_or(text).to_string())
}

/// What to show if SimpleLang isn't installed: the text as typed, with `{0}` filled in.
/// (`{hello}` stays as it is: without SimpleLang there is nothing to expand it.)
fn plain(text: &str, name: &str) -> String {
    text.replace("{0}", name)
}

fn fail_with(msg: &str) -> CommandError {
    CommandError::CommandFailed(TextComponent::text(msg))
}

fn current_note() -> Result<String, CommandError> {
    let note = NOTE.lock().map(|n| n.clone()).unwrap_or_default();
    if note.is_empty() {
        Err(fail_with("No note yet. Use /langnote set <text>, for example: /langnote set {hello}, {0}!"))
    } else {
        Ok(note)
    }
}

/// `/langnote set <text>`: save the text untouched.
struct NoteSet;
impl CommandHandler for NoteSet {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let (Arg::Msg(text) | Arg::Simple(text)) = args.get_value("text") else {
            return Err(fail_with("Expected some text"));
        };
        if let Ok(mut note) = NOTE.lock() {
            *note = text.clone();
        }
        sender.send_message(TextComponent::text(&format!("Saved the note as typed: {text}")));
        Ok(1)
    }
}

/// `/langnote show`: show the note to whoever ran the command, in THEIR language.
struct NoteShow;
impl CommandHandler for NoteShow {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let note = current_note()?;
        match sender.as_player() {
            // A player: let SimpleLang expand and deliver it for them.
            Some(player) => {
                let name = player.get_name();
                if let Err(e) = send_text_with_simplelang(&name, &note).await {
                    if let SimpleLangError::Failed(why) = e {
                        warn!("simplelang-example: send failed: {why}");
                    }
                    sender.send_message(TextComponent::text(&plain(&note, &name)));
                }
            }
            // The console has no player, so ask for the string and print it ourselves.
            None => {
                let text = format_with_simplelang(&note)
                    .await
                    .unwrap_or_else(|_| note.clone());
                sender.send_message(TextComponent::text(&plain(&text, "Console")));
            }
        }
        Ok(1)
    }
}

/// `/langnote all`: show the note to everyone online, each in their own language.
struct NoteAll;
impl CommandHandler for NoteAll {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let note = current_note()?;
        match broadcast_text_with_simplelang(&note).await {
            Ok(n) => sender.send_message(TextComponent::text(&format!("Sent to {n} player(s)."))),
            Err(_) => sender.send_message(TextComponent::text(
                "SimpleLang isn't available, so nothing was translated.",
            )),
        }
        Ok(1)
    }
}

// ---- the command ---------------------------------------------------------

struct LangTestCommand;

impl CommandHandler for LangTestCommand {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let Some(player) = sender.as_player() else {
            return Err(CommandError::CommandFailed(TextComponent::text(
                "Only players can run /langtest.",
            )));
        };

        match send_with_simplelang(&player.get_name()).await {
            // SimpleLang delivered the message in the player's language.
            Ok(()) => {}

            // SimpleLang isn't installed: perfectly fine. Say it in English ourselves.
            Err(SimpleLangError::NotAvailable) => {
                sender.send_message(TextComponent::text(ENGLISH));
            }

            // SimpleLang is installed but something went wrong. Log it for the
            // server owner, and still give the player a message.
            Err(SimpleLangError::Failed(why)) => {
                warn!("simplelang-example: SimpleLang call failed: {why}");
                sender.send_message(TextComponent::text(ENGLISH));
            }
        }
        Ok(1)
    }
}

// ---- plugin --------------------------------------------------------------

struct SimpleLangExample;

impl Plugin for SimpleLangExample {
    fn new() -> Self {
        SimpleLangExample
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "simplelang-example".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["SimpleLang".into()],
            description: "Example of using SimpleLang as an optional dependency".into(),
            // Step 1: intentionally EMPTY. Putting "simplelang" here would make
            // it mandatory: the server owner couldn't run this plugin without it.
            dependencies: vec![],
            permissions: vec![],
        }
    }

    async fn on_load(&self, context: Context) -> pumpkin_plugin_api::Result<()> {
        // Try to register now. It's fine if this fails: see "Load order caveat"
        // at the top of the file. We retry before every message.
        match ensure_registered().await {
            Ok(()) => info!("simplelang-example: SimpleLang found, strings registered"),
            Err(SimpleLangError::NotAvailable) => info!(
                "simplelang-example: SimpleLang not found (not installed, or not loaded yet); \
                 using built-in English and retrying on first use"
            ),
            Err(SimpleLangError::Failed(why)) => {
                warn!("simplelang-example: SimpleLang is there but registration failed: {why}")
            }
        }

        context.register_permission(&Permission {
            node: PERM.to_string(),
            description: "Allows /langtest".to_string(),
            default: PermissionDefault::Allow,
            children: Vec::new(),
        })?;

        let names = ["langtest".to_string()];
        let command = Command::new(&names, "Show a sentence in your SimpleLang language")
            .execute(LangTestCommand);
        context.register_command(command, PERM.to_string()).await;

        context.register_permission(&Permission {
            node: PERM_NOTE.to_string(),
            description: "Allows /langnote (a real plugin would restrict `set` to admins)"
                .to_string(),
            default: PermissionDefault::Allow,
            children: Vec::new(),
        })?;

        let note_names = ["langnote".to_string()];
        let note = Command::new(&note_names, "Admin-written text shown in each player's language")
            .then(
                CommandNode::literal("set").then(
                    CommandNode::argument("text", &ArgumentType::String(StringType::Greedy))
                        .execute(NoteSet),
                ),
            )
            .then(CommandNode::literal("show").execute(NoteShow))
            .then(CommandNode::literal("all").execute(NoteAll));
        context.register_command(note, PERM_NOTE.to_string()).await;

        info!("simplelang-example: registered /langtest and /langnote");
        Ok(())
    }
}

pumpkin_plugin_api::register_plugin!(SimpleLangExample);
