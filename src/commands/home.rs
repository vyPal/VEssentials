use pumpkin_plugin_api::{
    Context, Server, TextComponent,
    command::{
        Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs,
        StringType,
    },
    commands::CommandHandler,
    common::Position,
    permission::{Permission, PermissionDefault},
    text::NamedColor,
};
use serde::{Deserialize, Serialize};

use super::{error, require_player, teleport::teleport_to};
use crate::{config, state, utils::state::SavedWorld};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayerHome {
    pub name: String,
    #[serde(default)]
    pub owner: String,
    pub location: Position,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world: Option<SavedWorld>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HomesConfig {
    pub max_homes: usize,
}

impl Default for HomesConfig {
    fn default() -> Self {
        Self { max_homes: 1 }
    }
}

const HOME_NAME_ARG: &str = "home_name";

fn save_homes(owner: &str, homes: Vec<PlayerHome>) -> Result<(), CommandError> {
    let mut state = state();
    let previous = state.player_homes.insert(owner.to_owned(), homes);
    if let Err(err) = state.save() {
        if let Some(previous) = previous {
            state.player_homes.insert(owner.to_owned(), previous);
        } else {
            state.player_homes.remove(owner);
        }
        drop(state);
        tracing::error!("Could not save homes: {err}");
        return Err(error("Could not save homes"));
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum HomeCommand {
    Set,
    Delete,
    List,
    Go,
}

impl HomeCommand {
    fn name(self) -> &'static str {
        match self {
            Self::Set => "sethome",
            Self::Delete => "delhome",
            Self::List => "listhomes",
            Self::Go => "home",
        }
    }
}

impl CommandHandler for HomeCommand {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let player = require_player(&sender, self.name())?;
        let owner = player.get_name();
        let name = match args.get_value(HOME_NAME_ARG) {
            Arg::Simple(value) if !value.is_empty() => value,
            _ => "home".into(),
        };
        // Teleporting fires another event that updates the shared state.
        let mut homes = state()
            .player_homes
            .get(&owner)
            .cloned()
            .unwrap_or_default();
        let index = homes.iter().position(|home| home.name == name);
        let find = || {
            index.ok_or_else(|| {
                if homes.is_empty() {
                    error("You have no homes!")
                } else {
                    error(&format!("Home '{name}' not found!"))
                }
            })
        };
        let message = match self {
            Self::Set => {
                let limit = config().homes.max_homes;
                if index.is_none() && homes.len() >= limit {
                    return Err(error(&format!(
                        "You have reached the maximum number of homes ({limit})"
                    )));
                }
                let home = PlayerHome {
                    name: name.clone(),
                    owner: owner.clone(),
                    location: player.get_position(),
                    world: Some(SavedWorld::of(&player.get_world())),
                };
                if let Some(index) = index {
                    homes[index] = home;
                } else {
                    homes.push(home);
                }
                save_homes(&owner, homes)?;
                format!("Home '{name}' set!")
            }
            Self::Delete => {
                let index = find()?;
                homes.remove(index);
                save_homes(&owner, homes)?;
                format!("Home '{name}' deleted!")
            }
            Self::List => {
                if homes.is_empty() {
                    sender.send_message(
                        TextComponent::text("You have no homes!").color_named(NamedColor::Yellow),
                    );
                    return Ok(0);
                }
                sender.send_message(
                    TextComponent::text("Your homes:").color_named(NamedColor::Green),
                );
                for home in homes {
                    let (x, y, z) = home.location;
                    let text = format!("  - {} (x: {x:.1}, y: {y:.1}, z: {z:.1})", home.name);
                    sender.send_message(TextComponent::text(&text).color_named(NamedColor::Gray));
                }
                return Ok(1);
            }
            Self::Go => {
                let home = &homes[find()?];
                teleport_to(&server, &player, home.location, home.world.as_ref()).await?;
                format!("Teleported to home '{name}'!")
            }
        };
        sender.send_message(TextComponent::text(&message).color_named(NamedColor::Green));
        Ok(1)
    }
}

pub async fn register(context: &Context) -> pumpkin_plugin_api::Result<()> {
    for (handler, description) in [
        (HomeCommand::Set, "Set a home at your current location"),
        (HomeCommand::Delete, "Delete a home"),
        (HomeCommand::List, "List all your homes"),
        (HomeCommand::Go, "Teleport to a home"),
    ] {
        let name = handler.name();
        let node = format!("vessentials:command.{name}");
        context.register_permission(&Permission {
            node: node.clone(),
            description: description.into(),
            default: PermissionDefault::Allow,
            children: Vec::new(),
        })?;
        let mut command = Command::new(&[name.into()], description).execute(handler);
        if !matches!(handler, HomeCommand::List) {
            command = command.then(
                CommandNode::argument(HOME_NAME_ARG, &ArgumentType::String(StringType::SingleWord))
                    .execute(handler),
            );
        }
        context.register_command(command, node).await;
    }
    Ok(())
}
