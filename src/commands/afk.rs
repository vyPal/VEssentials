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

use super::SELECTOR_ARG;
use crate::{
    config,
    i18n::{ENGLISH, Language, default_tablist, with_player},
    session,
};

#[derive(Debug)]
pub enum AFKStatus {
    Unchanged,
    Restore(Option<TextComponent>),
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
            tablist: default_tablist().to_owned(),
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
                        Some(server.get_player_by_uuid(id).ok_or_else(|| {
                            Language::sender(&sender).error("error.player_not_found")
                        })?)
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
                _ => return Err(Language::sender(&sender).error("error.one_player")),
            },
        };
        if let Some(player) = &target
            && caller
                .as_ref()
                .is_none_or(|p| p.get_name() != player.get_name())
            && !sender.has_permission(OTHERS_PERMISSION.into()).await
        {
            return Err(Language::sender(&sender).error("error.permission_denied"));
        }
        let player = target
            .or(caller)
            .ok_or_else(|| ENGLISH.error("afk.console_target"))?;
        if leave_afk(&server, &player, Some(&sender)) {
            return Ok(1);
        }

        let config = &config().afk;
        // Each player has one shared tab name. Explicit server templates take precedence.
        let localized = (config.tablist == default_tablist())
            .then(|| Language::player(&player).text("afk.tablist"));
        let template = localized.as_deref().unwrap_or(&config.tablist);
        let status = if template.is_empty() {
            AFKStatus::Unchanged
        } else {
            let original = player.get_tab_list_name();
            let tab_name = with_player(template, &[], || {
                player
                    .get_tab_list_name()
                    .unwrap_or_else(|| player.get_display_name())
            });
            player.set_tab_list_name(Some(tab_name));
            AFKStatus::Restore(original)
        };
        let name = player.get_name();
        session().afk_status.insert(name, status);

        let key = if reason.is_empty() {
            "afk.on"
        } else {
            "afk.reason"
        };
        notify(
            &server,
            &player,
            Some(&sender),
            config.broadcast_afk,
            key,
            &[("reason", &reason)],
        );
        Ok(1)
    }
}

fn notify(
    server: &Server,
    player: &Player,
    sender: Option<&CommandSender>,
    broadcast: bool,
    key: &str,
    args: &[(&str, &str)],
) {
    let message = |language: Language| {
        language
            .player_message(key, player, args)
            .color_named(NamedColor::Yellow)
    };
    let send = |recipient: &Player| {
        recipient.send_system_message(message(Language::player(recipient)), false);
    };
    if broadcast {
        for recipient in server.get_players_in_world(player.get_world()) {
            send(&recipient);
        }
    } else {
        send(player);
    }
    if let Some(sender) = sender
        && (!sender.is_player() || (!broadcast && sender.get_name() != player.get_name()))
    {
        sender.send_message(message(Language::sender(sender)));
    }
}

fn take_status(player: &Player) -> Option<AFKStatus> {
    let name = player.get_name();
    session().afk_status.remove(&name)
}

fn leave_afk(server: &Server, player: &Player, sender: Option<&CommandSender>) -> bool {
    let Some(status) = take_status(player) else {
        return false;
    };
    let config = &config().afk;
    if let AFKStatus::Restore(original_name) = status {
        player.set_tab_list_name(original_name);
    }
    notify(
        server,
        player,
        sender,
        config.broadcast_back,
        "afk.off",
        &[],
    );
    true
}

struct Activity;

impl EventHandler<PlayerMoveEvent> for Activity {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerMoveEvent>) {
        if let Ok(event) = event.get()
            && event.from_position != event.to_position
        {
            leave_afk(&server, &event.player, None);
        }
    }
}

impl EventHandler<PlayerChatEvent> for Activity {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerChatEvent>) {
        if let Ok(event) = event.get() {
            leave_afk(&server, &event.player, None);
        }
    }
}

impl EventHandler<PlayerCommandPreprocessEvent> for Activity {
    async fn handle(&self, server: Server, event: EventRef<'_, PlayerCommandPreprocessEvent>) {
        if let Ok(event) = event.get()
            && event
                .command
                .trim_start_matches('/')
                .split_whitespace()
                .next()
                != Some("afk")
        {
            leave_afk(&server, &event.player, None);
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
        description: ENGLISH.text("permission.afk"),
        default: PermissionDefault::Op(PermissionLevel::Zero),
        children: Vec::new(),
    })?;
    context.register_permission(&Permission {
        node: OTHERS_PERMISSION.into(),
        description: ENGLISH.text("permission.afk.others"),
        default: PermissionDefault::Op(PermissionLevel::Three),
        children: Vec::new(),
    })?;

    let reason = || CommandNode::argument(REASON_ARG, &ArgumentType::String(StringType::Greedy));
    let target = |key, kind| {
        CommandNode::argument(key, &kind)
            .then(reason().execute(AFKCommand::WithArgument(key)))
            .execute(AFKCommand::WithArgument(key))
    };
    let afk_command = Command::new(&["afk".to_string()], &ENGLISH.text("command.afk"))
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
