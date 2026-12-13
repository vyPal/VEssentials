# VEssentials

VEssentials provides AFK status, flight, game mode shortcuts, homes and return teleports for Pumpkin. It uses the Rust SDK `pumpkin-plugin-api 0.3.0` for Pumpkin's Wasm plugin interface `0.2.0`.

## Build and install

```sh
rustup target add wasm32-wasip3
cargo build --locked --release
```

Copy `target/wasm32-wasip3/release/vessentials.wasm` to the server's `plugins/` directory. The plugin needs `fs.read.data` and `fs.write.data` for `plugins/data/vessentials/`. Back up that directory before upgrading.

## Commands

| Command | Default access | Behavior |
| --- | --- | --- |
| `/afk [reason]` | Everyone | Toggle your AFK status. Moving, chatting or using another command clears it. |
| `/afk <player> [reason]` | Level 3 operators for other players | Toggle one online player's status. Use `/afk @s <reason>` if your reason starts with a player's name. |
| `/fly [players]` | Level 3 operators | Toggle flight. Spectators stay in flight. |
| `/flyspeed [players] <speed>` | Level 3 operators | Set speed from 0 to 10 while flying. A single number always means your own speed. |
| `/gms`, `/gmc`, `/gmsp`, `/gma` | `minecraft:command.gamemode` | Switch to survival, creative, spectator or adventure. All accept optional targets. The aliases are `/gamemodes`, `/gamemodec`, `/gamemodesp` and `/gamemodea`. |
| `/sethome [name]`, `/home [name]`, `/delhome [name]`, `/listhomes` | Everyone | Manage your homes. An omitted name defaults to `home`. |
| `/back`, `/return` | Level 3 operators | Return to your position before the previous teleport. |
| `/vessentials reload` | Level 3 operators | Reload language files using `vessentials:command.reload`. |

Plugin permissions use `vessentials:command.<command>` with the primary command name. Changing another player's AFK status also requires `vessentials:command.afk.others`. Game mode shortcuts use Pumpkin's existing game mode permission.

## Languages

VEssentials reads each recipient's current client language, including for AFK announcements. Players can switch languages without reconnecting. The console uses English.

On startup, the plugin scans `plugins/data/vessentials/lang/*.json` and creates missing copies of [English](assets/lang/en_us.json) and [Simplified Chinese](assets/lang/zh_cn.json). It preserves existing files. To add a language, copy the English file into that directory under the client locale name, or translate just a few keys. For example, save the following as `fr.json`.

```json
{
  "home.set": "Point de retour « {name} » enregistré.",
  "afk.reason": "{player} est absent ({reason})"
}
```

Run `/vessentials reload` in game or `vessentials reload` in the console. The command picks up new, changed and deleted files and keys without a rebuild or restart. It leaves configuration and player data alone. Only startup recreates missing bundled files.

- For each key, a `fr-CA` client tries `fr_ca.json`, then `fr.json`, then `en_us.json`, then bundled English. Filenames use letters and digits separated by hyphens or underscores. Locale names and keys are case-insensitive.
- Use a flat JSON object of strings. Keep the named placeholders from the English file. Values such as player names, home names and AFK reasons are inserted literally.
- If any pack fails validation during reload, the whole previous set stays active. Check the server log for the file and reason. Duplicate keys and filenames representing the same locale are rejected. Allow up to 256 files, 256 KiB per file and 8 MiB in total. Each translation can contain up to 16 KiB of text and 32 opening braces.
- Pumpkin registers a single English command and permission description at startup. Changes to these descriptions require a restart. Pumpkin also generates its own command parsing errors and prefixes.

## Configuration and saved data

The plugin creates missing `config.toml` and `state.toml` files on startup. Restart the server to apply configuration edits.

```toml
[homes]
max_homes = 1

[afk]
enabled = true
tablist = "[AFK] {player}"
broadcast_afk = true
broadcast_back = true
```

Pumpkin shares one tab name with all viewers. The default `[AFK] {player}` setting uses `afk.tablist` in the player's language when they enter AFK. A custom template takes precedence. Set `tablist = ""` to leave player list names untouched. The broadcast settings control entering and leaving AFK independently.

The home limit must be a nonnegative integer. Updating an existing home does not take another slot.

New homes and return positions record the world name and dimension. Older coordinate-only entries still work in the player's current world. A saved destination in an unloaded world is rejected. Home edits are saved immediately. Return positions are saved on the next home edit or clean plugin shutdown.

Each TOML file has a 16 MiB limit. If either file is malformed or too large, the plugin reports the error and stops loading. Repair the file and restart the server. Existing files are preserved on load failure.
