# Translating SimpleLang

SimpleLang's own messages are **25 short strings** in
[`simplelang/defaults/en_us.json`](simplelang/defaults/en_us.json). Translating them lets
players who pick your language see `/lang` in it. No Rust needed, only Python 3 (standard
library) for the checking tools. Languages without a translation still work: they fall back to English.

[TRANSLATIONS.md](TRANSLATIONS.md) shows what's done and what's needed. **Everything translated so
far is machine-generated and unreviewed by native speakers**, so corrections to existing languages
are just as welcome as new ones.

## The rules

1. Keep every placeholder (`{0}`) exactly as written. A placeholder may move if your grammar needs it.
2. Don't translate `SimpleLang`, `Minecraft`, the commands `/lang`, `/lang auto`, `/lang list`,
   or the example codes `english`, `portugues`, `pt_br`.
3. In the `usage` message, translate the word inside `<language>` but keep the angle brackets.
4. Short, friendly, game-UI wording. Plain text: no markdown, emoji or line breaks.
5. Use the quotation marks normal in your language around `“{0}”` in the unknown-language message.
6. `simplelang.lang.name` is filled in for you from the catalogue (the language's own name).

The language code is the one in
[`minecraft_languages.json`](simplelang/defaults/minecraft_languages.json), like `fr_fr` or `pt_pt`.

## Option 1: translate by hand

1. Copy `simplelang/defaults/en_us.json` somewhere and translate the values.
2. Check it and add it to the repo in one step:

   ```bash
   python3 tools/translations.py import my_translation.json --code fr_fr
   ```

   It rejects the file with a clear reason if a key is missing, a placeholder was lost or
   changed, or a value contains a line break. When it accepts, it writes
   `simplelang/defaults/fr_fr.json` and registers it in the Rust code for you.
3. Open a pull request. CI re-checks everything.

## Option 2: translate with a local model (or any LLM)

One prompt file, one answers file:

```bash
# 1. write tools/work/prompt.md: the rules, the English text and the language list, once
python3 tools/translations.py prompt --missing     # languages with no file yet
python3 tools/translations.py prompt --new-keys    # existing languages that lack new keys
python3 tools/translations.py prompt nl_nl pt_pt   # or pick languages by code

# 2. give tools/work/prompt.md to your model; save its reply as tools/work/answers.json
#    (one JSON object: {"de_de": {...}, "fr_fr": {...}})

# 3. validate and add everything that passes
python3 tools/translations.py import               # after --missing or codes
python3 tools/translations.py import --merge       # after --new-keys
```

The reply can also be split into several files (or a folder of `<code>.json` files):
`import FILE_OR_FOLDER...`.

- The prompt tells the model to give `{"skip": true}` for a language it can't do reliably.
  `import` then skips it. Small models usually can't handle rare or constructed languages
  (Klingon, Quenya, Lojban, Talossan, Viossa, ...), so expect skips there.
- `import` extracts the JSON even if the model wraps it in code fences or chatter, and rejects
  anything with broken placeholders or missing keys, listing each rejection with the reason.
  Rejected languages don't affect the others: fix or redo just those and import again.
- `import --merge` only adds the keys a language is missing and never touches its existing
  translations. Without it, existing languages are left alone unless you pass `--overwrite`.
- **Upside Down English (`en_ud`) is made by a script, not a model**: run
  `python3 tools/translations.py upside-down` to fill its missing keys. The prompt leaves it out.
- **It can check the format, not the quality.** Skim results for languages you can read, and
  prefer big models for languages with few speakers.
- `tools/work/` is git-ignored; nothing in it ends up in the repo.

## Regional variants

Variants such as `es_mx`, `de_at` or `en_gb` are marked `variant_of` in the catalogue and don't
need their own file: SimpleLang serves them from the main language (`es_es`, `de_de`, `en_us`). Add
a file for one only if its wording really differs (for example Argentine voseo for `es_ar`). The
tools never ask for these.

## Tool reference

| Command | What it does |
|---|---|
| `python3 tools/translations.py status [--write]` | Coverage summary (`--write` refreshes TRANSLATIONS.md) |
| `python3 tools/translations.py prompt CODE... \| --missing \| --new-keys [--out FILE]` | Write the single LLM prompt (`tools/work/prompt.md`) |
| `python3 tools/translations.py import [PATH...] [--merge] [--overwrite] [--code CODE]` | Validate and add translations (default `tools/work/answers.json`) |
| `python3 tools/translations.py upside-down` | Fill `en_ud`'s missing keys |
| `python3 tools/translations.py sync [--check]` | Update the Rust list of bundled languages (`--check` is what CI runs) |
| `python3 .github/scripts/check_lang_files.py` | Validate every language file against English |

After adding or editing files by hand, run `sync` (the list in `simplelang/src/storage.rs` is
generated, don't edit it directly) and `status --write` (to refresh TRANSLATIONS.md).


## When en_us.json gains new keys

Add the keys to `en_us.json`, then run `prompt --new-keys`, give the prompt to your model, and
`import --merge` (see Option 2). Run `upside-down` for `en_ud`.
