use pumpkin_plugin_api::{
    Context, Server,
    command::{Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs},
    command_wit::Number,
    commands::CommandHandler,
    common::GameMode,
    permission::{Permission, PermissionDefault, PermissionLevel},
    text::{NamedColor, TextComponent},
    uuid,
    world::BlockPos,
};

use super::{SELECTOR_ARG, TARGET_ARG, error, require_player, targets};

const TARGET_OR_SPEED: &str = "target_or_speed";
const FLIGHT_SPEED_ARG: &str = "speed";
const MAX_SPEED: f32 = 10.0;

struct FlyCommand;

impl CommandHandler for FlyCommand {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let mut changed = 0;
        for player in targets(&sender, &args, "fly")? {
            let mode = player.get_gamemode();
            if mode == GameMode::Spectator {
                sender.send_error(TextComponent::text(&format!(
                    "Cannot toggle flight for {} in spectator mode",
                    player.get_name()
                )));
                continue;
            }

            let mut abilities = player.get_abilities();
            let flying = !abilities.flying;
            abilities.flying = flying;
            abilities.allow_flying = flying || mode == GameMode::Creative;
            player.set_abilities(abilities);

            if flying {
                let mut pos = player.get_position();
                let world = player.get_world();
                let below = BlockPos {
                    x: pos.0.floor() as i32,
                    y: (pos.1 - 1.0).floor() as i32,
                    z: pos.2.floor() as i32,
                };
                if world.get_block_state(below).is_solid {
                    pos.1 += 0.5;
                    player.teleport(pos, None, None, world).await;
                }
            }
            player.send_system_message(
                TextComponent::text("Flight mode toggled!").color_named(NamedColor::Green),
                false,
            );
            changed += 1;
        }
        Ok(changed)
    }
}

struct FlySpeedCommand {
    target_arg: Option<&'static str>,
}

impl CommandHandler for FlySpeedCommand {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        // Only the literal @s branch omits the target. An empty selector must never target the sender.
        let first = self.target_arg.map(|key| args.get_value(key));
        let (players, speed) = match args.get_value(FLIGHT_SPEED_ARG) {
            Arg::Num(Ok(Number::Float32(speed))) => {
                let players = match first {
                    Some(Arg::Players(players)) if !players.is_empty() => players,
                    None => {
                        vec![require_player(&sender, "flyspeed")?]
                    }
                    Some(Arg::Simple(name)) if !name.is_empty() => {
                        let player = match uuid::parse(&name) {
                            Some(id) => server.get_player_by_uuid(id),
                            None => server.get_player_by_name(&name),
                        };
                        vec![player.ok_or_else(|| error("No matching players"))?]
                    }
                    _ => return Err(error("No matching players")),
                };
                (players, speed)
            }
            Arg::Simple(value) if value.is_empty() => {
                let Some(Arg::Simple(raw)) = first else {
                    return Err(error("Specify a flight speed"));
                };
                let speed = raw
                    .parse::<f32>()
                    .ok()
                    .filter(|s| (0.0..=MAX_SPEED).contains(s))
                    .ok_or_else(|| error("Flight speed must be between 0 and 10"))?;
                (vec![require_player(&sender, "flyspeed")?], speed)
            }
            _ => return Err(error("Invalid flight speed")),
        };
        let mut changed = 0;
        for player in players {
            if !player.is_flying() {
                sender.send_error(TextComponent::text(&format!(
                    "{} is not flying! Please take flight to modify flight speed.",
                    player.get_name()
                )));
                continue;
            }

            player.set_fly_speed(speed / MAX_SPEED);
            player.send_system_message(
                TextComponent::text("Flight speed set!").color_named(NamedColor::Green),
                false,
            );
            changed += 1;
        }
        Ok(changed)
    }
}

pub async fn register(context: &Context) -> pumpkin_plugin_api::Result<()> {
    context.register_permission(&Permission {
        node: "vessentials:command.fly".into(),
        description: "Allows the player to toggle their flight mode".into(),
        default: PermissionDefault::Op(PermissionLevel::Three),
        children: Vec::new(),
    })?;
    context.register_permission(&Permission {
        node: "vessentials:command.flyspeed".into(),
        description: "Allows the player to modify their flight speed".into(),
        default: PermissionDefault::Op(PermissionLevel::Three),
        children: Vec::new(),
    })?;

    let fly_command = Command::new(&["fly".to_string()], "Toggle player flight mode")
        .then(CommandNode::argument(TARGET_ARG, &ArgumentType::Players).execute(FlyCommand))
        .execute(FlyCommand);
    let speed = |target_arg| {
        CommandNode::argument(
            FLIGHT_SPEED_ARG,
            &ArgumentType::Float((Some(0.0), Some(MAX_SPEED))),
        )
        .execute(FlySpeedCommand { target_arg })
    };
    let flyspeed_command = Command::new(&["flyspeed".to_string()], "Modify player flight speed")
        // GameProfile rejects @s because it can also select a non-player entity.
        .then(CommandNode::literal("@s").then(speed(None)))
        .then(
            CommandNode::argument(TARGET_OR_SPEED, &ArgumentType::GameProfile)
                .execute(FlySpeedCommand {
                    target_arg: Some(TARGET_OR_SPEED),
                })
                .then(speed(Some(TARGET_OR_SPEED))),
        )
        .then(
            CommandNode::argument(SELECTOR_ARG, &ArgumentType::Players)
                .then(speed(Some(SELECTOR_ARG))),
        );
    context
        .register_command(fly_command, "vessentials:command.fly".into())
        .await;
    context
        .register_command(flyspeed_command, "vessentials:command.flyspeed".into())
        .await;
    Ok(())
}
