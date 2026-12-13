use pumpkin_plugin_api::{
    Context, Player, Server, TextComponent,
    command::{
        Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs,
        StringType,
    },
    commands::CommandHandler,
    events::{
        EventHandler, EventPriority, EventRef, PlayerChatEvent, PlayerCommandPreprocessEvent,
        PlayerLeaveEvent, PlayerMoveEvent,
    },
    permission::{Permission, PermissionDefault, PermissionLevel},
    text::NamedColor,
    uuid,
};
use serde::{Deserialize, Serialize};

use super::{SELECTOR_ARG, error};
use crate::{config, session};

#[derive(Debug)]
pub struct AFKStatus {
    original_name: Option<TextComponent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AFKConfig {
    pub enabled: bool,
    pub tablist: String,
    pub broadcast_afk: bool,
    pub broadcast_back: bool,
}

impl Default for AFKConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            tablist: "[AFK] {player}".to_string(),
            broadcast_afk: true,
            broadcast_back: true,
        }
    }
}

const PLAYER_ARG: &str = "PLAYER";
const REASON_ARG: &str = "REASON";
const OTHERS_PERMISSION: &str = "vessentials:command.afk.others";

enum AFKCommand {
    Toggle,
    WithArgument(&'static str),
}

impl CommandHandler for AFKCommand {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let caller = sender.as_player();
        let mut reason = match args.get_value(REASON_ARG) {
            Arg::Simple(text) => text,
            _ => String::new(),
        };
        let target = match self {
            Self::Toggle => None,
            // GameProfile keeps typed names as text and resolves selectors to players.
            // A first word that isn't an online player starts the caller's reason.
            Self::WithArgument(key) => match args.get_value(key) {
                Arg::Players(mut players) if players.len() == 1 => players.pop(),
                Arg::Simple(first) if !first.is_empty() => {
                    if let Some(id) = uuid::parse(&first) {
                        Some(
                            server
                                .get_player_by_uuid(id)
                                .ok_or_else(|| error("Player not found"))?,
                        )
                    } else if let Some(player) = server.get_player_by_name(&first) {
                        Some(player)
                    } else {
                        reason = if reason.is_empty() {
                            first
                        } else {
                            format!("{first} {reason}")
                        };
                        None
                    }
                }
                _ => return Err(error("Specify exactly one online player")),
            },
        };
        if let Some(player) = &target
            && caller
                .as_ref()
                .is_none_or(|p| p.get_name() != player.get_name())
            && !sender.has_permission(OTHERS_PERMISSION.into()).await
        {
            return Err(CommandError::PermissionDenied);
        }
        let player = target
            .or(caller)
            .ok_or_else(|| error("Specify an online player to use /afk from the console"))?;
        if leave_afk(&player, Some(&sender)) {
            return Ok(1);
        }

        let config = &config().afk;
        let original_name = if config.tablist.is_empty() {
            None
        } else {
            let original = player.get_tab_list_name();
            let tab_name = match config.tablist.split_once("{player}") {
                Some((prefix, suffix)) => {
                    let name = player
                        .get_tab_list_name()
                        .unwrap_or_else(|| player.get_display_name());
                    TextComponent::text(prefix).add_child(name).add_text(suffix)
                }
                None => TextComponent::text(&config.tablist),
            };
            player.set_tab_list_name(Some(tab_name));
            original
        };
        let name = player.get_name();
        session()
            .afk_status
            .insert(name, AFKStatus { original_name });

        let suffix = if reason.is_empty() {
            " is now AFK".to_string()
        } else {
            format!(" is now AFK: {reason}")
        };
        notify(&player, Some(&sender), config.broadcast_afk, &suffix);
        Ok(1)
    }
}

fn notify(player: &Player, sender: Option<&CommandSender>, broadcast: bool, suffix: &str) {
    let message = || {
        player
            .get_display_name()
            .add_text(suffix)
            .color_named(NamedColor::Yellow)
    };
    if broadcast {
        player
            .get_world()
            .broadcast_system_message(message(), false);
    } else {
        player.send_system_message(message(), false);
    }
    if let Some(sender) = sender
        && (!sender.is_player() || (!broadcast && sender.get_name() != player.get_name()))
    {
        sender.send_message(message());
    }
}

fn take_status(player: &Player) -> Option<AFKStatus> {
    let name = player.get_name();
    session().afk_status.remove(&name)
}

fn leave_afk(player: &Player, sender: Option<&CommandSender>) -> bool {
    let Some(status) = take_status(player) else {
        return false;
    };
    let config = &config().afk;
    if !config.tablist.is_empty() {
        player.set_tab_list_name(status.original_name);
    }
    notify(player, sender, config.broadcast_back, " is no longer AFK");
    true
}

struct Activity;

impl EventHandler<PlayerMoveEvent> for Activity {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerMoveEvent>) {
        if let Ok(event) = event.get()
            && event.from_position != event.to_position
        {
            leave_afk(&event.player, None);
        }
    }
}

impl EventHandler<PlayerChatEvent> for Activity {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerChatEvent>) {
        if let Ok(event) = event.get() {
            leave_afk(&event.player, None);
        }
    }
}

impl EventHandler<PlayerCommandPreprocessEvent> for Activity {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerCommandPreprocessEvent>) {
        if let Ok(event) = event.get()
            && event
                .command
                .trim_start_matches('/')
                .split_whitespace()
                .next()
                != Some("afk")
        {
            leave_afk(&event.player, None);
        }
    }
}

impl EventHandler<PlayerLeaveEvent> for Activity {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerLeaveEvent>) {
        if let Ok(event) = event.get() {
            take_status(&event.player);
        }
    }
}

pub async fn register(context: &Context) -> pumpkin_plugin_api::Result<()> {
    if !config().afk.enabled {
        return Ok(());
    }

    context.register_permission(&Permission {
        node: "vessentials:command.afk".into(),
        description: "Allows the player to toggle their AFK status".into(),
        default: PermissionDefault::Op(PermissionLevel::Zero),
        children: Vec::new(),
    })?;
    context.register_permission(&Permission {
        node: OTHERS_PERMISSION.into(),
        description: "Allows toggling another player's AFK status".into(),
        default: PermissionDefault::Op(PermissionLevel::Three),
        children: Vec::new(),
    })?;

    let reason = || CommandNode::argument(REASON_ARG, &ArgumentType::String(StringType::Greedy));
    let target = |key, kind| {
        CommandNode::argument(key, &kind)
            .then(reason().execute(AFKCommand::WithArgument(key)))
            .execute(AFKCommand::WithArgument(key))
    };
    let afk_command = Command::new(&["afk".to_string()], "Toggle AFK status")
        .then(
            CommandNode::literal("@s")
                .then(reason().execute(AFKCommand::Toggle))
                .execute(AFKCommand::Toggle),
        )
        .then(target(PLAYER_ARG, ArgumentType::GameProfile))
        .then(target(SELECTOR_ARG, ArgumentType::Players))
        .execute(AFKCommand::Toggle);
    context
        .register_command(afk_command, "vessentials:command.afk".into())
        .await;

    context.register_event_handler::<PlayerMoveEvent, _>(Activity, EventPriority::Normal, false);
    context.register_event_handler::<PlayerChatEvent, _>(Activity, EventPriority::Normal, false);
    context.register_event_handler::<PlayerCommandPreprocessEvent, _>(
        Activity,
        EventPriority::Normal,
        false,
    );
    context.register_event_handler::<PlayerLeaveEvent, _>(Activity, EventPriority::Normal, false);

    Ok(())
}
