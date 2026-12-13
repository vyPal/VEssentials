use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use pumpkin_plugin_api::{World, common::Position};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};

use crate::{
    CONFIG,
    commands::afk::{AFKConfig, AFKStatus},
    commands::home::{HomesConfig, PlayerHome},
};

// Dimension folders can share a save name. Both identifiers survive a server restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWorld {
    pub name: String,
    pub dimension: String,
}

impl SavedWorld {
    pub fn of(world: &World) -> Self {
        Self {
            name: world.get_name(),
            dimension: world.get_dimension(),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalState {
    pub last_teleport: HashMap<String, Position>,
    pub last_world: HashMap<String, SavedWorld>,
    #[serde(deserialize_with = "deserialize_homes")]
    pub player_homes: HashMap<String, Vec<PlayerHome>>,
    #[serde(skip)]
    path: PathBuf,
    #[serde(skip)]
    pub dirty: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub homes: HomesConfig,
    pub afk: AFKConfig,
}

#[derive(Debug, Default)]
pub struct SessionData {
    pub afk_status: HashMap<String, AFKStatus>,
}

const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

fn deserialize_homes<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<HashMap<String, Vec<PlayerHome>>, D::Error> {
    let mut homes = HashMap::<String, Vec<PlayerHome>>::deserialize(deserializer)?;
    // A legacy file may store the owner's name only once for many homes.
    let mut remaining = MAX_FILE_BYTES;
    for (owner, entries) in &mut homes {
        for home in entries {
            if home.owner.is_empty() {
                remaining = remaining
                    .checked_sub(owner.len() as u64)
                    .ok_or_else(|| serde::de::Error::custom("home owners exceed 16 MiB"))?;
                home.owner.clone_from(owner);
            }
        }
    }
    Ok(homes)
}

fn load_or_create<T: Default + Serialize + DeserializeOwned>(path: &Path) -> io::Result<T> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let value = T::default();
            let text = toml::to_string_pretty(&value).map_err(io::Error::other)?;
            File::create_new(path)?.write_all(text.as_bytes())?;
            return Ok(value);
        }
        Err(err) => return Err(err),
    };
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::other("file exceeds 16 MiB"));
    }
    toml::from_str(&text).map_err(io::Error::other)
}

pub fn load_data(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    let config: Config = load_or_create(&dir.join("config.toml"))
        .map_err(|err| format!("Cannot load config.toml: {err}"))?;
    let path = dir.join("state.toml");
    let mut state: GlobalState =
        load_or_create(&path).map_err(|err| format!("Cannot load state.toml: {err}"))?;
    state.path = path;
    CONFIG.set(config).map_err(|_| "Config already loaded")?;
    *crate::state() = state;
    Ok(())
}

impl GlobalState {
    pub fn save(&mut self) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(io::Error::other("state.toml exceeds 16 MiB"));
        }
        let tmp = self.path.with_added_extension("tmp");
        // A failed write must not truncate the last good state.
        let mut file = match File::create_new(&tmp) {
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                fs::remove_file(&tmp)?;
                File::create_new(&tmp)?
            }
            result => result?,
        };
        let result = file
            .write_all(text.as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        let result = result.and_then(|()| fs::rename(&tmp, &self.path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result?;
        self.dirty = false;
        Ok(())
    }
}

// Pumpkin also calls on_unload after failed initialization.
pub fn save_data() -> Result<(), String> {
    let mut state = crate::state();
    if state.dirty {
        state
            .save()
            .map_err(|err| format!("Cannot save state.toml: {err}"))?;
    }
    Ok(())
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn reads_legacy_positions_without_rewriting_on_load() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("state.toml");
        let legacy = r#"# original save
[last_teleport]
Alex = [4.5, 72.0, -10.0]
[[player_homes.Alex]]
name = "cabin"
location = [13.0, 62.0, -25.5]
[[player_homes.Alex]]
name = "camp"
owner = "OriginalOwner"
location = [19.0, 71.0, 0.0]
"#;
        fs::write(&path, legacy)?;
        let mut state: GlobalState = load_or_create(&path)?;
        assert_eq!(fs::read_to_string(&path)?, legacy);
        assert_eq!(state.last_teleport["Alex"], (4.5, 72.0, -10.0));
        assert_eq!(state.player_homes["Alex"][0].owner, "Alex");
        assert_eq!(state.player_homes["Alex"][1].owner, "OriginalOwner");
        assert!(state.player_homes["Alex"][0].world.is_none());

        let world = SavedWorld {
            name: "world".into(),
            dimension: "minecraft:the_nether".into(),
        };
        state.path = path.clone();
        state.player_homes.get_mut("Alex").ok_or("missing homes")?[0].world = Some(world.clone());
        state.save()?;
        assert!(fs::read_to_string(&path)?.contains("owner = \"Alex\""));
        let saved: GlobalState = load_or_create(&path)?;
        let home = &saved.player_homes["Alex"][0];
        assert_eq!(home.world.as_ref(), Some(&world));
        assert_eq!(home.location, (13.0, 62.0, -25.5));
        assert_eq!(saved.last_teleport, state.last_teleport);
        Ok(())
    }

    #[test]
    fn legacy_homes_require_name_and_location() {
        for field in ["name = 'cabin'", "location = [13.0, 62.0, -25.5]"] {
            let text = format!("[[player_homes.Alex]]\n{field}");
            assert!(toml::from_str::<GlobalState>(&text).is_err());
        }
    }

    #[test]
    fn malformed_files_are_not_replaced_with_defaults() -> TestResult {
        let dir = tempfile::tempdir()?;
        let config = dir.path().join("config.toml");
        let state = dir.path().join("state.toml");
        fs::write(&config, "[homes]\nmax_homes = -1")?;
        fs::write(&state, "[last_teleport]\nAlex = [")?;
        assert!(load_or_create::<Config>(&config).is_err());
        assert!(load_or_create::<GlobalState>(&state).is_err());
        assert_eq!(fs::read_to_string(config)?, "[homes]\nmax_homes = -1");
        assert_eq!(fs::read_to_string(state)?, "[last_teleport]\nAlex = [");
        Ok(())
    }

    #[test]
    fn failed_save_keeps_previous_file_and_pending_changes() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("state.toml");
        let old = "[last_teleport]\nAlex = [1.0, 2.0, 3.0]";
        fs::write(&path, old)?;
        let mut state = GlobalState {
            path: path.clone(),
            dirty: true,
            ..GlobalState::default()
        };
        fs::create_dir(path.with_added_extension("tmp"))?;
        assert!(state.save().is_err());
        assert!(state.dirty);
        assert_eq!(fs::read_to_string(&path)?, old);
        Ok(())
    }
}
