use pumpkin_plugin_api::{
    Context, Server,
    command::{ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs},
    commands::CommandHandler,
    common::GameMode,
};

use super::{TARGET_ARG, targets};
use crate::i18n::{ENGLISH, Language};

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
                sender.send_error(Language::sender(&sender).player_message(
                    "gamemode.failed",
                    &target,
                    &[],
                ));
            }
        }
        Ok(changed)
    }
}

pub async fn register(context: &Context) -> pumpkin_plugin_api::Result<()> {
    for (name, alias, mode) in [
        ("gms", "gamemodes", GameMode::Survival),
        ("gmc", "gamemodec", GameMode::Creative),
        ("gmsp", "gamemodesp", GameMode::Spectator),
        ("gma", "gamemodea", GameMode::Adventure),
    ] {
        let handler = GamemodeCommand { mode, name };
        let command = Command::new(
            &[name.into(), alias.into()],
            &ENGLISH.text(&format!("command.{name}")),
        )
        .then(CommandNode::argument(TARGET_ARG, &ArgumentType::Players).execute(handler))
        .execute(handler);
        context
            .register_command(command, "minecraft:command.gamemode".into())
            .await;
    }
    Ok(())
}
