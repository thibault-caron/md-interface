//! Reads a project's `.markdownlint.jsonc` / `.markdownlint.json`, so lint
//! matches CI and other editors, and turns its keys (or the same keys in
//! the user's settings) into an `mdi_lint::Config` with rule options. File
//! I/O and JSON, so it stays out of the portable `mdi_lint`.

use std::path::{Path, PathBuf};

use mdi_lint::{Config, OptionValue};
use serde_json::Value;

/// Names searched in each folder, in markdownlint's order.
const NAMES: &[&str] = &[".markdownlint.jsonc", ".markdownlint.json"];

/// The config file that applies to files in `dir`: the first one found in
/// `dir` or a folder above.
pub fn find(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .flat_map(|d| NAMES.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

/// Reads and parses the config file at `path`. `Err` (message naming the
/// file) if it can't be read or parsed.
pub fn read(path: &Path) -> Result<Vec<(String, Value)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// `(key, value)` in file order. Keys that are not rules (`$schema`,
/// `extends`) are passed on too: [`config`] ignores what it doesn't know.
pub fn parse(text: &str) -> Result<Vec<(String, Value)>, String> {
    let value: Value = serde_json::from_str(&shared::jsonc::strip(text))
        .map_err(|e| format!("invalid JSON ({e})"))?;
    let object = value.as_object().ok_or("expected a JSON object { ... }")?;
    Ok(object.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}

/// The config these keys make, and what was wrong in them. `false` /
/// `null` turn a key off; `true`, an options object or a severity string
/// (`"warning"`) turn it on, `default` first (as markdownlint). An options
/// object also sets the rule's options; `"enabled": false` in it turns the
/// rule off, `"severity"` does nothing. Options of rules we don't have
/// yet are ignored without a warning.
pub fn config(keys: &[(String, Value)]) -> (Config, Vec<String>) {
    let off = |v: &Value| matches!(v, Value::Bool(false) | Value::Null);
    let on = |v: &Value| !off(v) && !v.get("enabled").is_some_and(off);
    let mut config = Config::from_keys(keys.iter().map(|(k, v)| (k.as_str(), on(v))));
    let mut warnings = Vec::new();
    for (key, value) in keys {
        let Value::Object(options) = value else {
            continue;
        };
        if mdi_lint::rule(key).is_none() {
            continue;
        }
        for (name, value) in options {
            if name == "enabled" || name == "severity" {
                continue;
            }
            let result = option_value(value)
                .map_err(|e| format!("{key}.{name}: {e}"))
                .and_then(|v| config.set_option(key, name, &v));
            if let Err(e) = result {
                warnings.push(e);
            }
        }
    }
    (config, warnings)
}

/// A warning for each key that names no rule nor tag (a typo?). For our own
/// settings: a repo's file may name rules of markdownlint plug-ins.
pub fn unknown_rules(keys: &[(String, Value)]) -> Vec<String> {
    let known =
        |key: &str| matches!(key, "$schema" | "extends") || Config::default().set(key, true);
    let unknown = keys.iter().filter(|(key, _)| !known(key));
    unknown
        .map(|(key, _)| format!("{key}: no such rule"))
        .collect()
}

fn option_value(value: &Value) -> Result<OptionValue, String> {
    Ok(match value {
        Value::Bool(b) => OptionValue::Bool(*b),
        Value::Number(n) => OptionValue::Int(n.as_i64().ok_or("expected a whole number")?),
        Value::String(s) => OptionValue::Str(s.clone()),
        Value::Array(items) => OptionValue::List(
            items
                .iter()
                .map(|i| i.as_str().map(str::to_string))
                .collect::<Option<_>>()
                .ok_or("expected a list of strings")?,
        ),
        _ => return Err("unsupported value".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_in_file_order() {
        let text = r#"{
            // comments are fine
            "default": false,
            "MD009": { "br_spaces": 2 },
            "no-hard-tabs": true,
            "MD001": null,
        }"#;
        let keys = parse(text).unwrap();
        let names: Vec<_> = keys.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, ["default", "MD009", "no-hard-tabs", "MD001"]);
        let (config, warnings) = config(&keys);
        assert!(warnings.is_empty());
        let on: Vec<_> = mdi_lint::rules()
            .iter()
            .filter(|r| config.is_enabled(r))
            .map(|r| r.id)
            .collect();
        assert_eq!(on, ["MD009", "MD010"]);
    }

    #[test]
    fn options_reach_the_rules_and_bad_ones_warn() {
        let keys = parse(
            r#"{ "MD013": { "line_length": 20, "stern": true, "tables": 3 },
                 "MD033": { "allowed_elements": ["br"] },
                 "MD999": { "x": 1 } }"#,
        )
        .unwrap();
        let (config, warnings) = config(&keys);
        // `stern` not supported, `tables` not a bool; MD999 unknown: silent.
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        let text = "a line longer than twenty characters\n";
        let found = mdi_lint::lint(text, &config);
        assert!(found.iter().any(|d| d.rule.id == "MD013"));
        let html = mdi_lint::lint("# a<br>b <i>c</i>\n", &config);
        let html = html.iter().filter(|d| d.rule.id == "MD033");
        assert_eq!(html.count(), 1);
    }

    #[test]
    fn enabled_and_severity_in_an_object() {
        let keys = r#"{ "MD009": { "enabled": false, "br_spaces": 3 },
            "MD010": { "enabled": true, "severity": "warning" } }"#;
        let (config, warnings) = config(&parse(keys).unwrap());
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!config.is_enabled(mdi_lint::rule("MD009").unwrap()));
        assert!(config.is_enabled(mdi_lint::rule("MD010").unwrap()));
    }

    #[test]
    fn mistyped_rules_warn() {
        let keys = r#"{ "MD0013": false, "line-length": true, "headings": false,
            "Default": true, "$schema": "x" }"#;
        let unknown = unknown_rules(&parse(keys).unwrap());
        assert_eq!(unknown, ["MD0013: no such rule"]);
    }

    /// Our default (settings): MD013 off; the user's key after it wins.
    #[test]
    fn md013_off_by_default_unless_the_user_says() {
        let md013 = |config: &Config| {
            let rule = mdi_lint::rules().iter().find(|r| r.id == "MD013").unwrap();
            config.is_enabled(rule)
        };
        let mut rules = mdi_core::settings::LintSettings::default().rules;
        assert!(!md013(&config(&rules).0));
        rules.push((
            "line-length".into(),
            serde_json::json!({ "line_length": 120 }),
        ));
        assert!(md013(&config(&rules).0));
    }

    #[test]
    fn bad_files_are_errors() {
        assert!(parse("{ nope").is_err());
        assert!(parse("[1]").is_err());
    }

    #[test]
    fn jsonc_wins_over_json_and_a_bom_is_fine() {
        let dir =
            std::env::temp_dir().join(format!("mdi-markdownlint-jsonc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".markdownlint.json"), r#"{"MD009": true}"#).unwrap();
        std::fs::write(
            dir.join(".markdownlint.jsonc"),
            "\u{feff}{\"MD010\": false}",
        )
        .unwrap();
        let found = find(&dir).map(|p| read(&p));
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(
            found,
            Some(Ok(vec![("MD010".to_string(), Value::Bool(false))]))
        );
    }

    #[test]
    fn finds_the_nearest_config() {
        let root = std::env::temp_dir().join(format!("mdi-markdownlint-{}", std::process::id()));
        let sub = root.join("a").join("b");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join(".markdownlint.json"), r#"{"MD009": false}"#).unwrap();
        let found = find(&sub).map(|p| read(&p));
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(
            found,
            Some(Ok(vec![("MD009".to_string(), Value::Bool(false))]))
        );
    }
}
