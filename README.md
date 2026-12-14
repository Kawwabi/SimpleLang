<p align="center">
  <img src="SimpleLang.png" width="256" height="256" alt="SimpleLang icon">
</p>

<h1 align="center">SimpleLang</h1>

Per-player language support for [Pumpkin](https://pumpkinmc.org) Minecraft servers.

Players pick a language with `/lang`; plugins that use SimpleLang show their messages
in each player's language, falling back to English when a translation is missing.
It's also a small API: other plugins can register their own translations and have
SimpleLang deliver messages per player, over Pumpkin's plugin IPC.

## Features

- `/lang`: choose a language by code (`pt_br`) or by name (`english`, `portugues`, `deutsch`);
  `/lang auto` follows the player's game language setting.
- **Server default language**: set `default_language` in `config.json` (for example `"pt_br"`) and
  everyone who hasn't chosen sees that, instead of following their game's language.
- **Supported languages**: not every server translates everything. List the languages you support in
  `supported_languages` and players can only choose those; plugins then always get one of them.
- Falls back **per message** to English, so partial translations still work.
- **Every Minecraft language is selectable**, by code or name (`/lang tlh_aa`, `/lang francais`),
  even if nobody has translated SimpleLang into it yet. Those players see English wherever
  a translation is missing. (146 languages are built in.)
- Language files are plain JSON you can edit and hot-reload with `/lang reload`.
  Many languages are already translated (see [TRANSLATIONS.md](TRANSLATIONS.md)); more are welcome.
- A send bridge: other plugins ask SimpleLang to deliver a message to one player or to
  everyone, each in their own language (chat, action bar or title).
- **Colours**: plugin messages are gold, with filled-in values (language names, tags) in light blue.
- **Placeholders**: admins define a tag once and give it a different text per language, then use
  it in messages and other plugins. See [Placeholders](#placeholders).
- **Optional for plugin authors**: plugins can use it when present and keep working
  when it isn't. See the example plugin.

## Placeholders

Define a tag with a text per language; players see the text for their own language.

```
/lang placeholder add training en_us Training
/lang placeholder add training pt_br Treinamento
```

Now `{training}` becomes "Treinamento" for Brazilian Portuguese players and "Training" for everyone
else. Languages can be given by code or name (`pt_br`, `portugues`). If a language has no text, SimpleLang
tries related languages, then English, then any language that has one.

| Command | What it does |
|---|---|
| `/lang placeholder add <tag> <language> <text>` | Add or replace one language's text |
| `/lang placeholder delete <tag> [language]` | Remove one language, or the whole tag |
| `/lang placeholder list [tag]` | List tags, or show one tag's texts |

Tags use letters, digits, `_`, `-` and `.` (not digits only). Data is in `placeholders.json`
(editable, then `/lang reload`).

**Where they work:**
- **Plugins that use SimpleLang (the main way).** A plugin sends SimpleLang its text and SimpleLang
  returns or delivers it in each player's language, with your placeholders filled in. See
  [Showing admin-written text](#showing-admin-written-text-from-your-plugin).
- **Every SimpleLang message** (language files, `translate`, `send`, `broadcast`).
- **Vanilla commands that print text right away**, from players and the console: by default `say`,
  `me`, `msg`, `tell`, `w`, `teammsg`, `tm` and `title`. For `/msg`, `/tell` and `/w` naming one online
  player, the text is expanded in **that player's** language (they are the one who reads it).
  `/say`, `/me` and `/title` make one message for everybody, so they use the language of whoever typed
  them (Pumpkin 0.3 has no hook that lets a plugin rewrite them per reader). Set `"commands": false`
  to turn this off, or give your own list, e.g. `"commands": ["say", "announce"]`.
  `/lang placeholder ...` itself is never expanded.
  **Never list a command that stores text for another plugin** (an NPC's dialogue, a sign, a motd):
  the tag has to stay as `{tag}` until that plugin shows it.
- **Player chat: off by default.** Set `"chat": "each_player"` in `config.json` to let players type
  `{tag}` in chat and have every player see it in their own language (only messages that contain a
  placeholder are handled this way; they show as `<name> message`, not signed chat). `"sender"` expands
  once, in the sender's language, and keeps Pumpkin's normal chat. Players also need the permission below.

Placeholders are expanded in the message template only, never in `{0}` arguments, so player-supplied
text can't trigger them.

**Permissions** (all default to nobody; the console always can):
- `simplelang:admin`: manage placeholders and reload.
- `simplelang:placeholders.use`: use `{tags}` in chat and in commands they type. Without it a player's
  text is left exactly as typed, so ordinary players can't expand a whole text with one word. Admins
  always can. Give it to a group (for example your staff or VIPs) with your permissions plugin.

Plugins that use SimpleLang over IPC, and the console, don't need it. Optionally set
`"ops_can_admin": true` in `config.json` so full operators (permission level 4) can manage them
without the permission. It is off by default.

**Styles:** `config.json` has `"placeholders": { "braces": true, "percent": false, "chat": "off", "commands": true }`.
Turn on `percent` for `%tag%` (PlaceholderAPI style). Existing config files don't need
editing: missing options use these defaults.

## Repository layout

| Folder | What it is |
|---|---|
| [`simplelang/`](simplelang) | The plugin. Start with its README for commands, language files and the IPC API. |
| [`simplelang-example/`](simplelang-example) | A small, heavily commented plugin showing how to use SimpleLang as an *optional* dependency. |

## Installing (server owners)

Download `simplelang.wasm` from the [latest release](https://github.com/Kawwabi/SimpleLang/releases/latest),
put it in your server's `plugins/` folder and restart. On first start it creates
`plugins/simplelang/` with the language files in a `translations/` folder.

Each release also includes `simplelang_example.wasm` (only needed if you want to try the
example plugin) and `SHA256SUMS.txt` to verify your downloads.

## For plugin developers

> [!TIP]
> **Start by reading the example plugin:
> [`simplelang-example/src/lib.rs`](simplelang-example/src/lib.rs).**
> It's a complete, heavily commented plugin that shows every step below working together,
> including the fallback when SimpleLang isn't installed. Copy it as a starting point for your own.

Any plugin can use SimpleLang. There's no crate to depend on: you send it small JSON
messages over Pumpkin's plugin IPC, and it translates and delivers your messages in each
player's language.

**Make it optional.** The recommended pattern keeps your plugin working whether or not the
server owner installed SimpleLang, so they can decide whether they want extra languages:

1. **Don't** list `simplelang` in `PluginMetadata::dependencies` (that would make it mandatory).
2. Keep a built-in English text for every message in your code.
3. Register your strings with SimpleLang, under a namespace of your own.
4. Ask SimpleLang to send the message (or to translate it for you).
5. If the call fails because SimpleLang isn't installed, send your English text yourself.

Add `serde_json = "1"` to your `Cargo.toml`, then:

```rust
use pumpkin_plugin_api::{ipc, text::TextComponent};
use serde_json::{Value, json};

/// One helper for every call. Returns None if SimpleLang isn't installed
/// or rejected the request. (Pumpkin's IPC is async: call it from your async handlers.)
async fn simplelang(request: Value) -> Option<Value> {
    let bytes = serde_json::to_vec(&request).ok()?;
    let reply = ipc::send_ipc_message("simplelang".to_string(), bytes)
        .await
        .ok()?  // outer Result: did the call reach a plugin at all?
        .ok()?; // inner Result: did SimpleLang accept it?
    let reply: Value = serde_json::from_slice(&reply).ok()?;
    (reply["ok"] == true).then_some(reply)
}

async fn demo(player: pumpkin_plugin_api::Player) {
    // 1) Register your strings: in on_load, and again before you first need them
    //    (see "Load order" below). Keys become "<namespace>.<key>".
    simplelang(json!({
        "op": "register", "namespace": "myplugin", "lang": "en_us",
        "entries": { "welcome": "Welcome, {0}!" }
    })).await;
    simplelang(json!({
        "op": "register", "namespace": "myplugin", "lang": "pt_br",
        "entries": { "welcome": "Bem-vindo, {0}!" }
    })).await;

    // 2) Send it to a player, in their language. Fall back to English if SimpleLang is absent.
    let name = player.get_name();
    let delivered = simplelang(json!({
        "op": "send", "to": name, "key": "myplugin.welcome", "args": [name], "channel": "chat"
    }))
    .await
    .is_some();
    if !delivered {
        player.send_system_message(
            TextComponent::text(&format!("Welcome, {name}!")),
            false,
        );
    }
}
```

The snippet above is the short version (every Pumpkin 0.3 IPC call is `async`, so call it from your
async handlers and `.await` it). For the full, working version with error handling and
load-order retries, read [`simplelang-example/src/lib.rs`](simplelang-example/src/lib.rs); its
header comment explains the pattern step by step.

### Operations

Every request is a JSON object with an `"op"`; every reply has `"ok": true|false`.

| `op` | Fields (`?` = optional) | Reply |
|---|---|---|
| `register` | `namespace`, `lang`, `entries` (`{ key: text }`) | `{ok, registered}` |
| `send` | `to` (exact player name), **`key` or `text`**, `args`?, `channel`?, `subtitle_key` / `subtitle_text`? | `{ok: true}`, or `{ok: false, error: "player not online"}` |
| `broadcast` | **`key` or `text`**, `args`?, `channel`?, `subtitle_key` / `subtitle_text`? | `{ok, delivered}`: everyone online, each in their own language |
| `format` | `text`, and `player`? / `client_locale`? / `lang`? | `{ok, text, lang}`: `text` with the server's placeholders expanded for that player |
| `translate` | `key`, `args`?, and `player`? / `client_locale`? / `lang`? | `{ok, text, lang}`: the translated string, to deliver yourself |
| `get_lang` | `player`?, `client_locale`? | `{ok, lang}` |
| `languages` | none | `{ok, languages}` |

`channel` is `"chat"` (default), `"actionbar"` or `"title"`. For a title, `subtitle_key` or
`subtitle_text` adds the second line. Give **exactly one** of `key` (a string from a language file)
or `text` (free text, see below).

For `translate` and `get_lang`, identify the player with `format!("{:?}", player.get_id())`
(as `player`) and `format!("{:?}", player.get_locale())` (as `client_locale`). Or skip the
player and pass `"lang": "de_de"` to force a language.

### Showing admin-written text from your plugin

Some of your text isn't in a language file: an NPC's dialogue or name, a sign, a motd. An admin
types it, and it may contain placeholders like `{hello}`. SimpleLang can't see another plugin's
output, so your plugin routes it through SimpleLang. This is how a plugin like an NPC plugin works:

1. **Your own strings:** `register` them once per language, then `send` / `translate` by key.
2. **Admin-written text:** store it **exactly as typed** (`{hello}` and all). Never expand it when
   it's saved, or it gets stuck in one language.
3. **When you show it**, either
   - `send` with `"text"` and the player's name: SimpleLang expands the placeholders for that
     player's language and delivers it (chat, actionbar or title), or
   - `format` with `"text"` and the player (`player` + `client_locale`) to get the string back and
     deliver it yourself, for example inside your own styled message.
4. **For command output**, do the same for whoever ran the command: use the player if it was one.
   For the console there is no player; call `format` without `player` and you get the server's
   default language.

```json
{ "op": "send", "to": "Kawwabi", "text": "{npc_training}: welcome, {0}!", "args": ["Kawwabi"] }
```

Pass `"lang": "pt_br"` to `format` to force a language. Text you send is delivered as given
(your own colours); only the placeholders and `{0}`, `{1}`... are filled in.

### Things to know

- **Args must be strings.** `"args": ["5"]` works; `"args": [5]` is rejected. Use `{0}`, `{1}`, ...
  in your texts.
- **Namespaces** are lowercase letters, digits, `_` and `-`. Use something unique to your
  plugin; `simplelang` is reserved. Registered keys are always `<namespace>.<key>`.
- **Fallback is per key:** a player's language, then the same language family
  (`de_at` → `de_de`), then English, then the key itself. A missing translation shows English,
  not a blank.
- **Load order:** without a declared dependency, SimpleLang may load after your plugin, so
  registering in `on_load` can fail even though it's installed. Retry before each use until it
  succeeds once. The example plugin does this.
- **Admins can override you:** a `translations/*.json` file on disk beats registered strings, so a
  server owner can reword your messages by adding `"myplugin.welcome": "..."` to their file.
- **Every Minecraft language is selectable** with `/lang`, whether or not it has any strings,
  so `get_lang` can return a language you've never heard of (and one with no translations in
  SimpleLang). Treat the result as the player's *preferred* language and run your own
  fallback: exact code → same family → English. You don't need to register empty languages
  to make yours selectable.
- **Plain text only** for now: no JSON/tellraw components.
- **Nested `Result`:** `ipc::send_ipc_message` returns `Result<Result<Vec<u8>, String>, ()>`.
  The outer error means the call never reached the plugin (not installed); the inner one is
  the plugin's own reply.

More detail, including the IPC protocol reference, is in [`simplelang/README.md`](simplelang/README.md).

## Building

Requires a recent stable Rust that includes the `wasm32-wasip3` target (Pumpkin 0.3 only runs
plugins built for it; a `wasm32-wasip2` build fails to load):

```bash
rustup target add wasm32-wasip3

cd simplelang
cargo build --release
# -> target/wasm32-wasip3/release/simplelang.wasm

cd ../simplelang-example
cargo build --release
# -> target/wasm32-wasip3/release/simplelang_example.wasm
```

| SimpleLang | Pumpkin release |
|---|---|
| 0.3.x | `0.3.0+26.4-26.70` |
| 0.2.x | `0.2.2+26.3-26.60` |

Pumpkin's plugin API is still changing between
releases, so a newer Pumpkin may need small updates; all calls into the Pumpkin API are
isolated in `simplelang/src/host.rs` and `simplelang/src/bridge.rs`.

## Contributing translations

Translating SimpleLang's 25 short messages into your language is a great way to help, and
no Rust is needed. **See [TRANSLATING.md](TRANSLATING.md)** for the steps, including a tool
that checks your file and a workflow for translating with an LLM. [TRANSLATIONS.md](TRANSLATIONS.md)
shows which languages are done and which are still needed. Pull requests welcome.

Missing a Minecraft language, or spot a wrong name? The list lives in
[`simplelang/defaults/minecraft_languages.json`](simplelang/defaults/minecraft_languages.json).
Put the main variant of a language family first, since the first entry wins for short names
like `spanish` or `chinese`.

CI checks every language file against `en_us.json`: same keys, and the same `{0}`, `{1}`
placeholders in each message. You can run the same check locally:

```bash
python3 .github/scripts/check_lang_files.py
```

## License

[MIT](LICENSE)
