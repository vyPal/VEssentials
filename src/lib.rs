use std::{
    path::Path,
    sync::{LazyLock, Mutex, MutexGuard, OnceLock},
};

use pumpkin_plugin_api::{Context, Plugin, PluginMetadata};
use tracing::{error, info};

use crate::{
    commands::{afk, fly, gamemode, home, teleport},
    utils::state::{Config, GlobalState, SessionData, load_data, save_data},
};

pub mod commands;
mod i18n;
pub mod utils;

// WASI callbacks can run on different threads, even within one plugin instance.
static CONFIG: OnceLock<Config> = OnceLock::new();

fn config() -> &'static Config {
    CONFIG.get_or_init(Config::default)
}

fn state() -> MutexGuard<'static, GlobalState> {
    static STATE: LazyLock<Mutex<GlobalState>> = LazyLock::new(Mutex::default);
    STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn session() -> MutexGuard<'static, SessionData> {
    static SESSION: LazyLock<Mutex<SessionData>> = LazyLock::new(Mutex::default);
    SESSION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct VEssentials;
impl Plugin for VEssentials {
    fn new() -> Self {
        VEssentials
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "vessentials".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["vyPal".into()],
            description: "vyPal's Essentials".into(),
            dependencies: vec![],
            permissions: vec!["fs.read.data".into(), "fs.write.data".into()],
        }
    }

    async fn on_load(&self, context: Context) -> pumpkin_plugin_api::Result<()> {
        let folder = context.get_data_folder();
        let data = Path::new(&folder);
        load_data(data)?;
        let lang = data.join("lang");
        i18n::install(&lang)?;
        afk::register(&context).await?;
        fly::register(&context).await?;
        gamemode::register(&context).await?;
        teleport::register(&context).await?;
        home::register(&context).await?;
        commands::reload::register(&context, lang).await?;
        info!("Commands registered!");
        Ok(())
    }

    async fn on_unload(&self, _context: Context) -> pumpkin_plugin_api::Result<()> {
        save_data().inspect_err(|err| error!("{err}"))
    }
}

pumpkin_plugin_api::register_plugin!(VEssentials);
