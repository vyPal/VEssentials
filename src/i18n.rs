mod files;

use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    sync::{LazyLock, RwLock},
};

use pumpkin_plugin_api::{
    Player, TextComponent,
    command::{CommandError, CommandSender},
    text::NamedColor,
};
use serde::de::{self, Deserializer, MapAccess, Visitor};
use tracing::warn;

use files::{EN, normalize};
include!(concat!(env!("OUT_DIR"), "/packs.rs"));

type Messages = BTreeMap<String, String>;
type Catalog = BTreeMap<String, Messages>;

const FILE_LIMIT: usize = 256 * 1024;
const TOTAL_LIMIT: usize = 8 * 1024 * 1024;
// Leave room for substituted values and Java's modified UTF-8 in a 16-bit NBT string.
const TEMPLATE_LIMIT: usize = 16 * 1024;
const SLOT_LIMIT: usize = 32;
static ACTIVE: RwLock<Catalog> = RwLock::new(Catalog::new());
static DEFAULTS: LazyLock<Result<Catalog, String>> = LazyLock::new(|| {
    BUNDLED
        .iter()
        .map(|&(locale, bytes)| {
            let pack = parse(bytes).map_err(|err| format!("bundled {locale}.json: {err}"))?;
            Ok((locale.to_owned(), pack))
        })
        .collect()
});

pub fn default_tablist() -> &'static str {
    DEFAULTS
        .as_ref()
        .ok()
        .and_then(|packs| packs.get(EN)?.get("afk.tablist"))
        .map_or("", String::as_str)
}

// A map visitor sees duplicate keys before deserializing into a map can hide them.
fn parse(bytes: &[u8]) -> serde_json::Result<Messages> {
    struct Pack;
    impl<'de> Visitor<'de> for Pack {
        type Value = Messages;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a JSON object with string values")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut entries: M) -> Result<Messages, M::Error> {
            let mut messages = Messages::new();
            while let Some((key, value)) = entries.next_entry::<String, String>()? {
                if value.len() > TEMPLATE_LIMIT || value.matches('{').count() > SLOT_LIMIT {
                    return Err(de::Error::custom(format!(
                        "translation for {key} exceeds 16 KiB or {SLOT_LIMIT} placeholders"
                    )));
                }
                if messages.insert(key.to_ascii_lowercase(), value).is_some() {
                    return Err(de::Error::custom(format!(
                        "duplicate translation key {key}"
                    )));
                }
            }
            Ok(messages)
        }
    }
    let mut input = serde_json::Deserializer::from_slice(bytes);
    let messages = input.deserialize_map(Pack)?;
    input.end()?;
    Ok(messages)
}

fn read_pack(path: &Path, budget: &mut usize) -> io::Result<Messages> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take((FILE_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > FILE_LIMIT {
        return Err(io::Error::other("language file exceeds 256 KiB"));
    }
    *budget = budget
        .checked_sub(bytes.len())
        .ok_or_else(|| io::Error::other("language files exceed 8 MiB"))?;
    parse(&bytes).map_err(io::Error::other)
}

fn load(dir: &Path, startup: bool, defaults: &Catalog) -> Result<Catalog, String> {
    let files = files::scan(dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    let mut packs = Catalog::new();
    let mut budget = TOTAL_LIMIT;
    for (locale, path) in &files {
        let mut pack = match read_pack(path, &mut budget) {
            Ok(pack) => pack,
            Err(err) if startup => {
                warn!("Ignoring {}: {err}", path.display());
                continue;
            }
            Err(err) => return Err(format!("{}: {err}", path.display())),
        };
        pack.retain(|key, _| defaults[EN].contains_key(key));
        packs.insert(locale.clone(), pack);
    }
    if startup {
        let mut count = files.len();
        for &(locale, bytes) in BUNDLED {
            packs
                .entry(locale.to_owned())
                .or_insert_with(|| defaults[locale].clone());
            if files.contains_key(locale) {
                continue;
            }
            let path = dir.join(format!("{locale}.json"));
            if count >= files::PACK_LIMIT || bytes.len() > budget {
                warn!(
                    "Language directory limit reached, skipping {}",
                    path.display()
                );
                continue;
            }
            match File::create_new(&path).and_then(|mut file| file.write_all(bytes)) {
                Ok(()) => {
                    count += 1;
                    budget -= bytes.len();
                }
                Err(err) => warn!("Cannot create {}: {err}", path.display()),
            }
        }
    }
    Ok(packs)
}

pub fn install(dir: &Path) -> Result<(), String> {
    let defaults = DEFAULTS.as_ref().map_err(String::clone)?;
    let packs = fs::create_dir_all(dir)
        .map_err(|err| format!("{}: {err}", dir.display()))
        .and_then(|()| load(dir, true, defaults))
        .unwrap_or_else(|err| {
            warn!("Using bundled VEssentials translations: {err}");
            defaults.clone()
        });
    publish(packs);
    Ok(())
}

pub fn reload(dir: &Path) -> Result<usize, String> {
    let defaults = DEFAULTS.as_ref().map_err(String::clone)?;
    let next = load(dir, false, defaults)?;
    Ok(publish(next))
}

fn publish(packs: Catalog) -> usize {
    let count = packs.len() + usize::from(!packs.contains_key(EN));
    *ACTIVE
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = packs;
    count
}

fn lookup<'a>(packs: &'a Catalog, locale: &str, key: &str) -> Option<&'a str> {
    let family = locale.split_once('_').map(|(name, _)| name);
    [Some(locale), family, Some(EN)]
        .into_iter()
        .flatten()
        .find_map(|name| packs.get(name)?.get(key))
        .or_else(|| DEFAULTS.as_ref().ok()?.get(EN)?.get(key))
        .map(String::as_str)
}

pub struct Language(Cow<'static, str>);
pub const ENGLISH: Language = Language(Cow::Borrowed(EN));

impl Language {
    pub fn player(player: &Player) -> Self {
        // The raw client setting also covers locales outside Pumpkin's locale enum.
        Self(Cow::Owned(normalize(&player.get_locale())))
    }

    pub fn sender(sender: &CommandSender) -> Self {
        sender.as_player().as_ref().map_or(ENGLISH, Self::player)
    }

    pub fn text(&self, key: &str) -> String {
        let packs = ACTIVE
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        lookup(&packs, &self.0, key).unwrap_or(key).to_owned()
    }

    pub fn format(&self, key: &str, args: &[(&str, &str)]) -> String {
        format_text(&self.text(key), args)
    }

    pub fn error(&self, key: &str) -> CommandError {
        self.error_with(key, &[])
    }

    pub fn error_with(&self, key: &str, args: &[(&str, &str)]) -> CommandError {
        CommandError::CommandFailed(
            TextComponent::text(&self.format(key, args)).color_named(NamedColor::Red),
        )
    }

    pub fn player_message(
        &self,
        key: &str,
        player: &Player,
        args: &[(&str, &str)],
    ) -> TextComponent {
        with_player(&self.text(key), args, || player.get_display_name())
    }
}

// Keep the player's styled name intact even if a translation moves or repeats it.
pub fn with_player(
    template: &str,
    args: &[(&str, &str)],
    name: impl Fn() -> TextComponent,
) -> TextComponent {
    let mut parts = template.split("{player}");
    let first = format_text(parts.next().unwrap_or_default(), args);
    parts.fold(TextComponent::text(&first), |msg, part| {
        msg.add_child(name()).add_text(&format_text(part, args))
    })
}

// Only scan the template. Player-supplied names and reasons may contain braces.
fn format_text(template: &str, args: &[(&str, &str)]) -> String {
    let mut result = String::with_capacity(template.len());
    for part in template.split_inclusive('}') {
        if let Some((before, name)) = part.strip_suffix('}').and_then(|s| s.rsplit_once('{'))
            && let Some((_, value)) = args.iter().find(|(key, _)| *key == name)
        {
            result.push_str(before);
            result.push_str(value);
        } else {
            result.push_str(part);
        }
    }
    result
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests;
