//! Placeholders in chat and in typed commands.
//!
//! * Chat: each player gets their own language. Only messages that actually contain a
//!   placeholder are touched; everything else goes through Pumpkin's normal chat.
//! * Commands (players and console): expanded once, in the typist's language, before the
//!   command runs. That is the only option for something like `/say`, which makes a single
//!   message for everybody.
//!
//! RULE (see state.rs): no lock guard is held across an `.await` or a host call.

use crate::bridge::locale_of;
use crate::host::{PERM_ADMIN, PERM_PLACEHOLDERS, player_key};
use crate::placeholders::{ChatMode, direct_target};
use crate::state;
use pumpkin_plugin_api::{
    Context, Player, Server,
    host::server::CommandSender,
    permission::PermissionLevel,
    events::{
        EventHandler, EventPriority, EventRef, PlayerChatEvent, PlayerCommandPreprocessEvent,
        ServerCommandEvent,
    },
    text::TextComponent,
};
use tracing::info;

/// The language of `player`, then the text with their placeholders expanded.
fn expand_for(player: &pumpkin_plugin_api::Player, text: &str) -> String {
    let id = player_key(player);
    let locale = locale_of(player);
    let st = state::read();
    let lang = st.store.resolve_lang(Some(&id), Some(&locale));
    st.store.apply_placeholders(&lang, text)
}

/// The text of a typed command with placeholders expanded in the reader's language: for
/// `/msg Bob ...` that is Bob's (the one person who will read it), otherwise the typist's.
/// `typist` is `None` for the console, whose language is the server default.
fn expand_command(server: &Server, typist: Option<&Player>, line: &str) -> String {
    if let Some(name) = direct_target(line) {
        let reader = server
            .get_all_players()
            .into_iter()
            .find(|p| p.get_name().eq_ignore_ascii_case(&name));
        if let Some(reader) = reader {
            return expand_for(&reader, line);
        }
    }
    match typist {
        Some(p) => expand_for(p, line),
        None => {
            let st = state::read();
            let lang = st.store.resolve_lang(None, None);
            st.store.apply_placeholders(&lang, line)
        }
    }
}

/// May this player use placeholders? `simplelang:placeholders.use`, or an admin
/// (`simplelang:admin`, or a full op when `ops_can_admin` is on). Without it their text is left
/// exactly as typed, with no hint that placeholders exist.
async fn may_use(player: &Player) -> bool {
    if player.has_permission(PERM_PLACEHOLDERS.to_string()).await
        || player.has_permission(PERM_ADMIN.to_string()).await
    {
        return true;
    }
    let ops_allowed = state::read().store.ops_can_admin();
    ops_allowed && matches!(player.get_permission_level(), PermissionLevel::Four)
}

/// Never touch the commands that define or remove placeholders: `/lang placeholder add x en_us {y}`
/// has to store `{y}` as typed.
fn is_placeholder_admin_command(command: &str) -> bool {
    let mut words = command.trim_start_matches('/').split_whitespace();
    let first = words.next().unwrap_or("").to_ascii_lowercase();
    let first = first.strip_prefix("simplelang:").unwrap_or(&first);
    first == "lang"
        && words
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("placeholder"))
}

struct Chat;
impl EventHandler<PlayerChatEvent> for Chat {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerChatEvent>) {
        let mode = state::read().store.placeholders().chat();
        if mode == ChatMode::Off {
            return;
        }
        let Ok(mut chat) = event.get() else { return };
        if chat.cancelled {
            return;
        }
        let sender_text = expand_for(&chat.player, &chat.message);
        if sender_text == chat.message {
            return; // no placeholder in it: normal chat
        }
        if !may_use(&chat.player).await {
            return; // a placeholder, but not theirs to use: leave it as typed
        }

        match mode {
            ChatMode::Off => {}
            ChatMode::Sender => {
                chat.message = sender_text;
                let _ = event.set(chat);
            }
            ChatMode::EachPlayer => {
                let name = chat.player.get_name();
                let original = chat.message.clone();
                // We deliver this one ourselves, so Pumpkin must not broadcast it again.
                chat.cancelled = true;
                let _ = event.set(chat);
                // The server log is the console's: use the server's language, not the sender's.
                let console_text = {
                    let st = state::read();
                    let lang = st.store.resolve_lang(None, None);
                    st.store.apply_placeholders(&lang, &original)
                };
                info!("<chat> {name}: {console_text}");
                for p in server.get_all_players() {
                    let text = expand_for(&p, &original);
                    p.send_system_message(TextComponent::text(&format!("<{name}> {text}")), false);
                }
            }
        }
    }
}

struct PlayerCommand;
impl EventHandler<PlayerCommandPreprocessEvent> for PlayerCommand {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerCommandPreprocessEvent>) {
        let Ok(mut cmd) = event.get() else { return };
        if !state::read().store.placeholders().expands_command(&cmd.command) {
            return;
        }
        if cmd.cancelled || is_placeholder_admin_command(&cmd.command) {
            return;
        }
        let expanded = expand_command(&server, Some(&cmd.player), &cmd.command);
        if expanded != cmd.command && may_use(&cmd.player).await {
            cmd.command = expanded;
            let _ = event.set(cmd);
        }
    }
}

struct ConsoleCommand;
impl EventHandler<ServerCommandEvent> for ConsoleCommand {
    async fn handle(&self, server: Server, event: EventRef<'_, ServerCommandEvent>) {
        let Ok(mut cmd) = event.get() else { return };
        if cmd.cancelled || is_placeholder_admin_command(&cmd.command) {
            return;
        }
        if !state::read().store.placeholders().expands_command(&cmd.command) {
            return;
        }
        // The console has no language of its own: the server default (or the reader's, for /msg).
        let expanded = expand_command(&server, None, &cmd.command);
        if expanded != cmd.command {
            // Pumpkin runs the ORIGINAL console text and ignores edits made here, so cancel it and
            // run the expanded command ourselves (this doesn't fire the event again).
            cmd.cancelled = true;
            let _ = event.set(cmd);
            server.execute_command(expanded, CommandSender::Console).await;
        }
    }
}

pub fn register(context: &Context) {
    // Highest priority: run before other plugins so they see the finished text.
    context.register_event_handler::<PlayerChatEvent, _>(Chat, EventPriority::Highest, true);
    context.register_event_handler::<PlayerCommandPreprocessEvent, _>(
        PlayerCommand,
        EventPriority::Highest,
        true,
    );
    context.register_event_handler::<ServerCommandEvent, _>(
        ConsoleCommand,
        EventPriority::Highest,
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::is_placeholder_admin_command;

    #[test]
    fn placeholder_admin_commands_are_left_alone() {
        assert!(is_placeholder_admin_command("lang placeholder add x en_us {y}"));
        assert!(is_placeholder_admin_command("/LANG Placeholder delete {x}"));
        assert!(is_placeholder_admin_command("simplelang:lang placeholder list"));
        assert!(!is_placeholder_admin_command("lang pt_br"));
        assert!(!is_placeholder_admin_command("say {hello}"));
    }
}
