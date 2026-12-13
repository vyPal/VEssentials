use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn reload_publishes_only_valid_packs_and_drops_deleted_keys() -> TestResult {
    let dir = tempfile::tempdir()?;
    let dir = dir.path();
    let english = dir.join("EN-US.json");
    let family = dir.join("fr.json");
    let region = dir.join("fr-CA.json");
    fs::write(&english, r#"{"home.empty":"default"}"#)?;
    install(dir)?;
    assert!(!dir.join("en_us.json").exists());
    let lang = Language(Cow::Owned(normalize("FR_ca")));
    assert_eq!(lang.text("home.empty"), "default");

    fs::write(&family, r#"{"home.empty":"family"}"#)?;
    fs::write(&region, r#"{"Home.Empty":"region"}"#)?;
    reload(dir)?;
    assert_eq!(lang.text("home.empty"), "region");
    fs::write(&region, "{}")?;
    fs::write(&family, r#"{"a":"one","A":"two"}"#)?;
    assert!(reload(dir).is_err());
    assert_eq!(lang.text("home.empty"), "region");

    fs::write(&family, r#"{"home.empty":"family"}"#)?;
    reload(dir)?;
    assert_eq!(lang.text("home.empty"), "family");
    fs::remove_file(family)?;
    reload(dir)?;
    assert_eq!(lang.text("home.empty"), "default");
    fs::remove_file(&english)?;
    reload(dir)?;
    assert_eq!(
        lang.text("home.empty"),
        DEFAULTS.as_ref().map_err(String::clone)?[EN]["home.empty"]
    );
    assert!(!english.exists());
    Ok(())
}

#[test]
fn rejects_ambiguous_locales_and_malformed_translations() -> TestResult {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("pt_BR.json"), "{}")?;
    fs::write(dir.path().join("PT-br.json"), "{}")?;
    assert!(files::scan(dir.path()).is_err());
    for invalid in [
        r#"{"home.empty":"old","home.empty":"new"}"#,
        r#"{"home.empty":0}"#,
        r#"{"home.empty":"one"}{}"#,
        r#"["string"]"#,
    ] {
        assert!(parse(invalid.as_bytes()).is_err());
    }
    for value in [
        "a".repeat(TEMPLATE_LIMIT + 1),
        "{player}".repeat(SLOT_LIMIT + 1),
    ] {
        let json = serde_json::json!({ "afk.on": value });
        assert!(parse(json.to_string().as_bytes()).is_err());
    }
    Ok(())
}

#[test]
fn placeholders_do_not_expand_user_input() {
    let message = format_text(
        "{reason} {player} {reason} {unknown}",
        &[("reason", "{player}"), ("player", "Alex")],
    );
    assert_eq!(message, "{player} Alex {player} {unknown}");
}

#[test]
fn bundled_messages_preserve_keys_and_arguments() -> TestResult {
    fn arguments(text: &str) -> Vec<&str> {
        let mut args: Vec<_> = text
            .split('{')
            .skip(1)
            .filter_map(|s| s.split_once('}').map(|(key, _)| key))
            .collect();
        args.sort_unstable();
        args
    }

    let packs = DEFAULTS.as_ref().map_err(String::clone)?;
    let english = &packs[EN];
    for (locale, pack) in packs {
        assert!(english.keys().eq(pack.keys()), "{locale}");
        for (key, template) in pack {
            assert_eq!(
                arguments(template),
                arguments(&english[key]),
                "{locale} {key}"
            );
        }
    }
    Ok(())
}
