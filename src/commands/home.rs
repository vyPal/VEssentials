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

use super::{require_player, teleport::teleport_to};
use crate::i18n::{ENGLISH, Language};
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

fn save_homes(owner: &str, homes: Vec<PlayerHome>, lang: &Language) -> Result<(), CommandError> {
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
        return Err(lang.error("home.save_failed"));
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
        let lang = Language::player(&player);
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
                    lang.error("home.empty")
                } else {
                    lang.error_with("home.not_found", &[("name", &name)])
                }
            })
        };
        let message = match self {
            Self::Set => {
                let limit = config().homes.max_homes;
                if index.is_none() && homes.len() >= limit {
                    return Err(lang.error_with("home.limit", &[("limit", &limit.to_string())]));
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
                save_homes(&owner, homes, &lang)?;
                lang.format("home.set", &[("name", &name)])
            }
            Self::Delete => {
                let index = find()?;
                homes.remove(index);
                save_homes(&owner, homes, &lang)?;
                lang.format("home.deleted", &[("name", &name)])
            }
            Self::List => {
                if homes.is_empty() {
                    sender.send_message(
                        TextComponent::text(&lang.text("home.empty"))
                            .color_named(NamedColor::Yellow),
                    );
                    return Ok(0);
                }
                sender.send_message(
                    TextComponent::text(&lang.text("home.list")).color_named(NamedColor::Green),
                );
                for home in homes {
                    let (x, y, z) = home.location;
                    let text = lang.format(
                        "home.entry",
                        &[
                            ("name", &home.name),
                            ("x", &format!("{x:.1}")),
                            ("y", &format!("{y:.1}")),
                            ("z", &format!("{z:.1}")),
                        ],
                    );
                    sender.send_message(TextComponent::text(&text).color_named(NamedColor::Gray));
                }
                return Ok(1);
            }
            Self::Go => {
                let home = &homes[find()?];
                teleport_to(&server, &player, home.location, home.world.as_ref()).await?;
                lang.format("home.teleported", &[("name", &name)])
            }
        };
        sender.send_message(TextComponent::text(&message).color_named(NamedColor::Green));
        Ok(1)
    }
}

pub async fn register(context: &Context) -> pumpkin_plugin_api::Result<()> {
    for handler in [
        HomeCommand::Set,
        HomeCommand::Delete,
        HomeCommand::List,
        HomeCommand::Go,
    ] {
        let name = handler.name();
        let description = ENGLISH.text(&format!("command.{name}"));
        let node = format!("vessentials:command.{name}");
        context.register_permission(&Permission {
            node: node.clone(),
            description: description.clone(),
            default: PermissionDefault::Allow,
            children: Vec::new(),
        })?;
        let mut command = Command::new(&[name.into()], &description).execute(handler);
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
