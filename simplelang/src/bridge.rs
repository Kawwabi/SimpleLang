//! The send bridge: another plugin says "show this key (or this text) to that player" and
//! SimpleLang puts it in that player's language, expands the server's placeholders and delivers it.
//!
//! Host calls used (all read from docs.rs, pumpkin-plugin-api 0.2.0):
//!   Server::{get_player_by_name(&str) -> Option<Player>, get_all_players() -> Vec<Player>}
//!   Player::{send_system_message(TextComponent, bool), show_actionbar, show_title, show_subtitle}
//!   Player::{get_id, get_locale}

use crate::host::player_key;
use crate::lang::normalize_debug_locale;
use crate::state;
use pumpkin_plugin_api::{Player, text::TextComponent};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Channel {
    Chat,
    ActionBar,
    Title,
}

impl Channel {
    /// Unknown or missing values mean plain chat.
    pub fn parse(s: Option<&str>) -> Self {
        match s.map(|s| s.trim().to_lowercase()).as_deref() {
            Some("actionbar") | Some("action_bar") => Channel::ActionBar,
            Some("title") => Channel::Title,
            _ => Channel::Chat,
        }
    }
}

/// What to show: a translation key from a language file, or free text from the calling plugin
/// (which still gets this server's placeholders and `{0}` arguments filled in).
#[derive(Clone, Copy)]
pub enum Content<'a> {
    Key(&'a str),
    Text(&'a str),
}

impl<'a> Content<'a> {
    /// Exactly one of `key` / `text` must be given.
    pub fn from_parts(key: Option<&'a str>, text: Option<&'a str>) -> Result<Self, String> {
        match (key, text) {
            (Some(k), None) => Ok(Content::Key(k)),
            (None, Some(t)) => Ok(Content::Text(t)),
            _ => Err("give exactly one of \"key\" or \"text\"".to_string()),
        }
    }
}

pub fn locale_of(player: &Player) -> String {
    normalize_debug_locale(&format!("{:?}", player.get_locale()))
}

/// Translate `key` for this player. The state guard is dropped before returning.
pub fn translate_for(player: &Player, key: &str, args: &[String]) -> String {
    let id = player_key(player);
    let locale = locale_of(player);
    let st = state::read();
    let lang = st.store.resolve_lang(Some(&id), Some(&locale));
    st.store.translate(&lang, key, args)
}

/// The final string for this player. The state guard is dropped before returning.
fn render_for(player: &Player, content: Content, args: &[String]) -> String {
    match content {
        Content::Key(key) => translate_for(player, key, args),
        Content::Text(text) => {
            let id = player_key(player);
            let locale = locale_of(player);
            let st = state::read();
            let lang = st.store.resolve_lang(Some(&id), Some(&locale));
            st.store.format_text(&lang, text, args)
        }
    }
}

/// Translate and deliver to one player. Returns nothing: delivery is best-effort.
pub fn send(
    player: &Player,
    channel: Channel,
    content: Content,
    args: &[String],
    subtitle: Option<Content>,
) {
    // Everything that needs the lock happens here, before any host call.
    let text = render_for(player, content, args);
    let subtitle = subtitle.map(|c| render_for(player, c, args));

    match channel {
        Channel::Chat => player.send_system_message(TextComponent::text(&text), false),
        Channel::ActionBar => player.show_actionbar(TextComponent::text(&text)),
        Channel::Title => {
            // Subtitle first so both appear together.
            if let Some(sub) = subtitle {
                player.show_subtitle(TextComponent::text(&sub));
            }
            player.show_title(TextComponent::text(&text));
        }
    }
}

/// Deliver to everyone online, each in their own language. Returns how many got it.
pub fn broadcast(
    channel: Channel,
    content: Content,
    args: &[String],
    subtitle: Option<Content>,
) -> Result<usize, String> {
    let server = state::server().ok_or("SimpleLang is still starting up")?;
    let players = server.get_all_players();
    for p in &players {
        send(p, channel, content, args, subtitle);
    }
    Ok(players.len())
}

/// Deliver to one player by exact name. `Ok(false)` means they're not online.
pub fn send_to_name(
    name: &str,
    channel: Channel,
    content: Content,
    args: &[String],
    subtitle: Option<Content>,
) -> Result<bool, String> {
    let server = state::server().ok_or("SimpleLang is still starting up")?;
    match server.get_player_by_name(name) {
        Some(p) => {
            send(&p, channel, content, args, subtitle);
            Ok(true)
        }
        None => Ok(false),
    }
}
