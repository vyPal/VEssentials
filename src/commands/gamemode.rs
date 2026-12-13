use pumpkin_plugin_api::{
    Context, Server,
    command::{ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs},
    commands::CommandHandler,
    common::GameMode,
    text::TextComponent,
};

use super::{TARGET_ARG, targets};

#[derive(Clone, Copy)]
struct GamemodeCommand {
    mode: GameMode,
    name: &'static str,
}

impl CommandHandler for GamemodeCommand {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let mut changed = 0;
        for target in targets(&sender, &args, self.name)? {
            if target.get_gamemode() == self.mode {
                continue;
            }
            if target.set_gamemode(self.mode).await {
                changed += 1;
            } else {
                sender.send_error(
                    TextComponent::text("Error setting game mode for player ")
                        .add_child(target.get_display_name()),
                );
            }
        }
        Ok(changed)
    }
}

pub async fn register(context: &Context) -> pumpkin_plugin_api::Result<()> {
    for (name, alias, mode, description) in [
        (
            "gms",
            "gamemodes",
            GameMode::Survival,
            "Set gamemode to survival",
        ),
        (
            "gmc",
            "gamemodec",
            GameMode::Creative,
            "Set gamemode to creative",
        ),
        (
            "gmsp",
            "gamemodesp",
            GameMode::Spectator,
            "Set gamemode to spectator",
        ),
        (
            "gma",
            "gamemodea",
            GameMode::Adventure,
            "Set gamemode to adventure",
        ),
    ] {
        let handler = GamemodeCommand { mode, name };
        let command = Command::new(&[name.into(), alias.into()], description)
            .then(CommandNode::argument(TARGET_ARG, &ArgumentType::Players).execute(handler))
            .execute(handler);
        context
            .register_command(command, "minecraft:command.gamemode".into())
            .await;
    }
    Ok(())
}
