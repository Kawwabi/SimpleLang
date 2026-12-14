# simplelang-example

A small plugin showing how to use [SimpleLang](../simplelang) as an **optional**
dependency. Read the comments at the top of `src/lib.rs`; they walk through the
pattern step by step.

## Build and install
    cargo build --release
    cp target/wasm32-wasip3/release/simplelang_example.wasm /path/to/server/plugins/

SimpleLang itself is optional. Try the plugin both with and without it.

## In game
1. `/langtest`           -> sentence in your current language
2. `/lang portugues`, then `/langtest` -> Portuguese
3. `/lang german`, then `/langtest`    -> German
4. `/lang english`, then `/langtest`   -> English
5. Remove SimpleLang from `plugins/`, restart: `/langtest` still works, in English.

## Admin-written text: `/langnote`
The second demo shows what to do with text an admin types, which may contain SimpleLang
placeholders (an NPC's dialogue, for example). The plugin stores it **exactly as typed** and lets
SimpleLang expand it, per player, **when it is shown**.

1. Define a placeholder (needs `simplelang:admin`, or the console):
   `/lang placeholder add hello en_us Hello` and `/lang placeholder add hello pt_br Olá`
2. `/langnote set {hello}, {0}!`: saved as typed (`{0}` becomes the viewer's name)
3. `/langnote show`: you see it in your language ("Hello, <you>!")
4. `/lang portugues`, then `/langnote show` again: "Olá, <you>!". Same saved text, new language.
5. `/langnote all`: everyone online gets it in their own language.
6. From the server console, `/langnote show` uses the server's default language.

The code is in the "admin-written text" section of `src/lib.rs`: `send` for a player, `broadcast`
for everyone, `format` when you want the string back. Without SimpleLang installed the plugin
still works and shows the text as typed.

Note the example only ships a few languages (English, Portuguese, German). Your plugin only needs
the languages you can supply; SimpleLang falls back to English for the rest.

## What the server log tells you
| Log line | Meaning |
|---|---|
| `SimpleLang found, strings registered` | everything is wired up |
| `SimpleLang not found ... retrying on first use` | not installed, or loaded after this plugin; both are fine |
| `registration failed` / `SimpleLang call failed` | SimpleLang is present but rejected something; the message says what |
