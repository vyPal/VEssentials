use pumpkin_plugin_api::{
    Player,
    command::{Arg, CommandError, CommandSender, ConsumedArgs},
};

use crate::i18n::Language;

pub mod afk;
pub mod fly;
pub mod gamemode;
pub mod home;
pub(crate) mod reload;
pub mod teleport;

const TARGET_ARG: &str = "target";
// GameProfile keeps free text and numeric arguments, while Players resolves filtered @s selectors.
const SELECTOR_ARG: &str = "selector";

fn targets(
    sender: &CommandSender,
    args: &ConsumedArgs,
    command: &str,
) -> Result<Vec<Player>, CommandError> {
    match args.get_value(TARGET_ARG) {
        Arg::Players(players) if !players.is_empty() => Ok(players),
        // The host returns an empty string for an omitted argument.
        Arg::Simple(value) if value.is_empty() => Ok(vec![require_player(sender, command)?]),
        _ => Err(Language::sender(sender).error("error.no_players")),
    }
}

fn require_player(sender: &CommandSender, command: &str) -> Result<Player, CommandError> {
    sender.as_player().ok_or_else(|| {
        Language::sender(sender).error_with("error.player_only", &[("command", command)])
    })
}
