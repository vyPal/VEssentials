use pumpkin_plugin_api::{
    Context, Player, Server, TextComponent, World,
    command::{Command, CommandError, CommandSender, ConsumedArgs},
    commands::CommandHandler,
    common::Position,
    events::{EventHandler, EventPriority, EventRef, PlayerChangeWorldEvent, PlayerTeleportEvent},
    permission::{Permission, PermissionDefault, PermissionLevel},
    text::NamedColor,
};

use super::{error, require_player};
use crate::{state, utils::state::SavedWorld};

struct TeleportTracker;

fn remember(player: &Player, world: &World, pos: Position) {
    let name = player.get_name();
    let origin = SavedWorld::of(world);
    let mut state = state();
    state.last_teleport.insert(name.clone(), pos);
    state.last_world.insert(name, origin);
    state.dirty = true;
}

impl EventHandler<PlayerTeleportEvent> for TeleportTracker {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerTeleportEvent>) {
        let Ok(event) = event.get() else {
            tracing::error!("Could not read PlayerTeleportEvent");
            return;
        };
        // Spawn and dimension synchronization also send same-position teleports.
        if !event.cancelled && event.from_position != event.to_position {
            remember(
                &event.player,
                &event.player.get_world(),
                event.from_position,
            );
        }
    }
}

struct WorldChangeTracker;

impl EventHandler<PlayerChangeWorldEvent> for WorldChangeTracker {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerChangeWorldEvent>) {
        let Ok(event) = event.get() else {
            tracing::error!("Could not read PlayerChangeWorldEvent");
            return;
        };
        if !event.cancelled {
            remember(
                &event.player,
                &event.previous_world,
                event.player.get_position(),
            );
        }
    }
}

pub(super) async fn teleport_to(
    server: &Server,
    player: &Player,
    pos: Position,
    world: Option<&SavedWorld>,
) -> Result<(), CommandError> {
    if !pos.0.is_finite() || !pos.1.is_finite() || !pos.2.is_finite() {
        return Err(error("Invalid saved position"));
    }
    let current = player.get_world();
    // Pre-0.2 saves have coordinates only. Keep their same-world behavior.
    if let Some(target) = world.filter(|w| **w != SavedWorld::of(&current)) {
        let destination = server
            .get_all_worlds()
            .into_iter()
            .find(|w| SavedWorld::of(w) == *target)
            .ok_or_else(|| error("The saved world is not loaded"))?;
        player.teleport_world(destination, pos, None, None).await;
        // PlayerChangeWorldEvent can redirect the landing position before the world switch.
        if SavedWorld::of(&player.get_world()) != *target {
            return Err(error("Teleport cancelled"));
        }
    } else {
        player.teleport(pos, None, None, current).await;
        if player.get_position() != pos {
            return Err(error("Teleport cancelled"));
        }
    }
    Ok(())
}

struct BackCommand;
impl CommandHandler for BackCommand {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let player = require_player(&sender, "back")?;
        let name = player.get_name();
        let (pos, world) = {
            let state = state();
            state
                .last_teleport
                .get(&name)
                .map(|&pos| (pos, state.last_world.get(&name).cloned()))
        }
        .ok_or_else(|| error("You have no previous position stored"))?;

        teleport_to(&server, &player, pos, world.as_ref()).await?;
        sender.send_message(
            TextComponent::text("Teleported to your previous position")
                .color_named(NamedColor::Green),
        );
        Ok(1)
    }
}

pub async fn register(context: &Context) -> pumpkin_plugin_api::Result<()> {
    context.register_permission(&Permission {
        node: "vessentials:command.back".into(),
        description: "Permission to run /back command".into(),
        default: PermissionDefault::Op(PermissionLevel::Three),
        children: Vec::new(),
    })?;
    let back = Command::new(
        &["back".into(), "return".into()],
        "Teleport to position before last teleport",
    )
    .execute(BackCommand);
    context
        .register_command(back, "vessentials:command.back".into())
        .await;
    context.register_event_handler(TeleportTracker, EventPriority::Normal, false);
    context.register_event_handler(WorldChangeTracker, EventPriority::Normal, false);
    Ok(())
}
