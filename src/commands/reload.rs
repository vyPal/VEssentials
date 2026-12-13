use std::path::PathBuf;

use pumpkin_plugin_api::{
    Context, Server, TextComponent,
    command::{Command, CommandError, CommandNode, CommandSender, ConsumedArgs},
    commands::CommandHandler,
    permission::{Permission, PermissionDefault, PermissionLevel},
    text::NamedColor,
};

use crate::i18n::{self, ENGLISH, Language};

const PERMISSION: &str = "vessentials:command.reload";

struct Reload(PathBuf);

impl CommandHandler for Reload {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let lang = Language::sender(&sender);
        if !sender.has_permission(PERMISSION.into()).await {
            return Err(lang.error("error.permission_denied"));
        }
        let count = i18n::reload(&self.0).map_err(|err| {
            tracing::warn!("Cannot reload VEssentials translations: {err}");
            lang.error("reload.failed")
        })?;
        let message = lang.format("reload.success", &[("count", &count.to_string())]);
        sender.send_message(TextComponent::text(&message).color_named(NamedColor::Green));
        Ok(1)
    }
}

pub async fn register(context: &Context, dir: PathBuf) -> pumpkin_plugin_api::Result<()> {
    context.register_permission(&Permission {
        node: PERMISSION.into(),
        description: ENGLISH.text("permission.reload"),
        default: PermissionDefault::Op(PermissionLevel::Three),
        children: Vec::new(),
    })?;
    let command = Command::new(
        &["vessentials".into()],
        &ENGLISH.text("command.vessentials"),
    )
    .then(CommandNode::literal("reload").execute(Reload(dir)));
    context.register_command(command, PERMISSION.into()).await;
    Ok(())
}
