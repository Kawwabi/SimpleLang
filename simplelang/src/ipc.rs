//! JSON-over-IPC protocol. This is how other plugins use SimpleLang.
//!
//! Every request is a JSON object with an `"op"` field; every reply is a JSON
//! object with `"ok": true|false`. See the README for a copy-paste client.

use crate::bridge::{self, Channel, Content};
use crate::lang::{normalize, normalize_debug_locale};
use crate::state;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Request {
    /// Add strings under `<namespace>.<key>` for one language.
    Register {
        namespace: String,
        lang: String,
        entries: HashMap<String, String>,
    },
    /// Translate a key for a player (or an explicit language).
    Translate {
        key: String,
        #[serde(default)]
        args: Vec<String>,
        /// Player id, exactly as `format!("{:?}", player.get_id())`.
        player: Option<String>,
        /// The player's client locale, e.g. `format!("{:?}", player.get_locale())`.
        client_locale: Option<String>,
        /// Force a specific language instead of resolving one for the player.
        lang: Option<String>,
    },
    /// Expand the server's `{placeholders}` in any text, in a player's language. Use it for
    /// things SimpleLang doesn't send itself, like an NPC's name tag.
    Format {
        text: String,
        player: Option<String>,
        client_locale: Option<String>,
        lang: Option<String>,
    },
    /// Which language would this player see?
    GetLang {
        player: Option<String>,
        client_locale: Option<String>,
    },
    /// List available language codes.
    Languages,
    /// Put a message in one online player's language and deliver it. Give EITHER `key` (a
    /// translation key) OR `text` (free text; the server's `{placeholders}` and `{0}`... are filled
    /// in for that player). `channel`: "chat" (default), "actionbar" or "title".
    Send {
        /// Exact player name.
        to: String,
        key: Option<String>,
        text: Option<String>,
        #[serde(default)]
        args: Vec<String>,
        channel: Option<String>,
        /// For "title": the subtitle line, as a key or as text.
        subtitle_key: Option<String>,
        subtitle_text: Option<String>,
    },
    /// Same as `send`, but to everyone online - each in their own language.
    Broadcast {
        key: Option<String>,
        text: Option<String>,
        #[serde(default)]
        args: Vec<String>,
        channel: Option<String>,
        subtitle_key: Option<String>,
        subtitle_text: Option<String>,
    },
}

/// `key`/`text` and the optional subtitle pair, as the bridge wants them.
fn contents<'a>(
    key: &'a Option<String>,
    text: &'a Option<String>,
    subtitle_key: &'a Option<String>,
    subtitle_text: &'a Option<String>,
) -> Result<(Content<'a>, Option<Content<'a>>), String> {
    let content = Content::from_parts(key.as_deref(), text.as_deref())?;
    let subtitle = match (subtitle_key, subtitle_text) {
        (None, None) => None,
        (k, t) => Some(Content::from_parts(k.as_deref(), t.as_deref())?),
    };
    Ok((content, subtitle))
}

fn valid_namespace(ns: &str) -> bool {
    !ns.is_empty()
        && ns
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

pub fn handle(sender: &str, message: &[u8]) -> Result<Vec<u8>, String> {
    let request: Request =
        serde_json::from_slice(message).map_err(|e| format!("bad SimpleLang request: {e}"))?;

    let reply = match request {
        Request::Register {
            namespace,
            lang,
            entries,
        } => {
            if !valid_namespace(&namespace) || namespace == "simplelang" {
                return Err(format!("invalid or reserved namespace '{namespace}'"));
            }
            let count = entries.len();
            state::write().store.register(&namespace, &lang, entries);
            tracing::info!("{sender} registered {count} string(s) for {namespace}/{}", normalize(&lang));
            json!({ "ok": true, "registered": count })
        }

        Request::Translate {
            key,
            args,
            player,
            client_locale,
            lang,
        } => {
            let st = state::read();
            let lang = match lang {
                Some(l) => normalize(&l),
                None => st.store.resolve_lang(
                    player.as_deref(),
                    client_locale.as_deref().map(normalize_debug_locale).as_deref(),
                ),
            };
            let text = st.store.translate(&lang, &key, &args);
            json!({ "ok": true, "text": text, "lang": lang })
        }

        Request::Format {
            text,
            player,
            client_locale,
            lang,
        } => {
            let st = state::read();
            let lang = match lang {
                Some(l) => normalize(&l),
                None => st.store.resolve_lang(
                    player.as_deref(),
                    client_locale.as_deref().map(normalize_debug_locale).as_deref(),
                ),
            };
            let text = st.store.apply_placeholders(&lang, &text);
            json!({ "ok": true, "text": text, "lang": lang })
        }

        Request::GetLang {
            player,
            client_locale,
        } => {
            let st = state::read();
            let lang = st.store.resolve_lang(
                player.as_deref(),
                client_locale.as_deref().map(normalize_debug_locale).as_deref(),
            );
            json!({ "ok": true, "lang": lang })
        }

        Request::Languages => {
            json!({ "ok": true, "languages": state::read().store.listed() })
        }

        Request::Send {
            to,
            key,
            text,
            args,
            channel,
            subtitle_key,
            subtitle_text,
        } => {
            let ch = Channel::parse(channel.as_deref());
            let (content, subtitle) = contents(&key, &text, &subtitle_key, &subtitle_text)?;
            match bridge::send_to_name(&to, ch, content, &args, subtitle)? {
                true => json!({ "ok": true }),
                false => json!({ "ok": false, "error": "player not online" }),
            }
        }

        Request::Broadcast {
            key,
            text,
            args,
            channel,
            subtitle_key,
            subtitle_text,
        } => {
            let ch = Channel::parse(channel.as_deref());
            let (content, subtitle) = contents(&key, &text, &subtitle_key, &subtitle_text)?;
            let n = bridge::broadcast(ch, content, &args, subtitle)?;
            json!({ "ok": true, "delivered": n })
        }
    };

    serde_json::to_vec(&reply).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Request {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn send_takes_a_key_or_free_text() {
        let Request::Send { key, text, subtitle_key, subtitle_text, .. } =
            parse(r#"{"op":"send","to":"Bob","key":"npc.hello"}"#)
        else { panic!() };
        assert!(contents(&key, &text, &subtitle_key, &subtitle_text).is_ok());

        let Request::Send { key, text, subtitle_key, subtitle_text, .. } =
            parse(r#"{"op":"send","to":"Bob","text":"{hello}, {0}!","args":["Bob"],"channel":"title","subtitle_text":"{hello}"}"#)
        else { panic!() };
        assert!(contents(&key, &text, &subtitle_key, &subtitle_text).is_ok());
    }

    #[test]
    fn send_needs_exactly_one_of_key_and_text() {
        for json in [
            r#"{"op":"broadcast"}"#,
            r#"{"op":"broadcast","key":"a","text":"b"}"#,
        ] {
            let Request::Broadcast { key, text, subtitle_key, subtitle_text, .. } = parse(json) else { panic!() };
            assert!(contents(&key, &text, &subtitle_key, &subtitle_text).is_err());
        }
    }

    /// The exact requests `simplelang-example`'s /langnote demo sends.
    #[test]
    fn the_example_plugins_requests_parse() {
        assert!(matches!(
            parse(r#"{"op":"send","to":"Bob","text":"{hello}, {0}!","args":["Bob"],"channel":"chat"}"#),
            Request::Send { .. }
        ));
        assert!(matches!(parse(r#"{"op":"broadcast","text":"{hello}"}"#), Request::Broadcast { .. }));
        assert!(matches!(parse(r#"{"op":"format","text":"{hello}"}"#), Request::Format { .. }));
    }
}
