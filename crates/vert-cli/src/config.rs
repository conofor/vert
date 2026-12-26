//! The `vert config` command: showing and changing settings.

use std::io::Write;

use vert_core::settings::Settings;

use super::cli::ConfigAction;
use super::exit_code;

/// Handles `vert config …` and returns the process exit code.
pub fn run(action: Option<ConfigAction>, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    answer(action, &mut Settings::load(), out, err)
}

/// Like [`run`], with the settings given.
fn answer(
    action: Option<ConfigAction>,
    settings: &mut Settings,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let (key, value) = match action {
        None | Some(ConfigAction::List) => (None, None),
        Some(ConfigAction::Get { key }) => (Some(key), None),
        Some(ConfigAction::Set { key, value }) => (Some(key), Some(value)),
    };
    match (key, value) {
        (None, _) => {
            for (name, value) in settings.list() {
                writeln!(out, "{name} = {}", value.unwrap_or_default()).ok();
            }
            writeln!(
                err,
                "Change one with `vert config set ui_lang ru`; settings are in {}.",
                Settings::path().display()
            )
            .ok();
            exit_code::OK
        }
        (Some(key), None) => match settings.get(&key) {
            Some(value) => {
                writeln!(out, "{value}").ok();
                exit_code::OK
            }
            // A setting the user has not chosen yet is not a mistake of the
            // command line: the application uses its default.
            None if Settings::knows(&key) => {
                writeln!(err, "vert: `{key}` is not set; the default is used").ok();
                exit_code::OK
            }
            None => {
                writeln!(
                    err,
                    "vert: unknown setting `{key}`; the settings are ui_lang, catalog, cloud, theme and voice.<language>"
                )
                .ok();
                exit_code::USAGE
            }
        },
        (Some(key), Some(value)) => {
            if let Err(message) = settings.set(&key, &value) {
                writeln!(err, "vert: {message}").ok();
                return exit_code::USAGE;
            }
            match settings.save() {
                Ok(()) => {
                    writeln!(out, "{key} = {value}").ok();
                    exit_code::OK
                }
                Err(message) => {
                    writeln!(err, "vert: {message}").ok();
                    exit_code::ENGINE
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(settings: &mut Settings, key: &str) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let action = Some(ConfigAction::Get {
            key: key.to_owned(),
        });
        let code = answer(action, settings, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn a_setting_without_a_value_is_not_an_unknown_one() {
        let (code, out, err) = shown(&mut Settings::default(), "theme");
        assert_eq!(code, exit_code::OK);
        assert!(out.is_empty(), "{out}");
        assert!(err.contains("`theme` is not set"), "{err}");

        let (code, out, err) = shown(&mut Settings::default(), "baroque");
        assert_eq!(code, exit_code::USAGE);
        assert!(out.is_empty(), "{out}");
        assert!(err.contains("unknown setting `baroque`"), "{err}");
    }

    #[test]
    fn a_set_value_is_printed_alone() {
        let mut settings = Settings::default();
        settings.set("theme", "dark").unwrap();
        let (code, out, err) = shown(&mut settings, "theme");
        assert_eq!(code, exit_code::OK);
        assert_eq!(out, "dark\n");
        assert!(err.is_empty(), "{err}");
    }

    #[test]
    fn every_setting_of_the_list_can_be_asked_for() {
        let settings = Settings::default();
        for (name, _) in settings.list() {
            assert!(Settings::knows(&name), "{name}");
        }
        assert!(Settings::knows("voice.ru"));
        assert!(!Settings::knows("voice."));
    }
}
