//! Reads a project's `.markdownlint.jsonc` / `.markdownlint.json`, so lint
//! matches CI and other editors. Returns the keys in file order, for
//! `mdi_markdown::lint::Config::set` (`lint.rs`). File I/O, so it stays out
//! of the portable `mdi_markdown`.

use std::path::{Path, PathBuf};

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
pub fn read(path: &Path) -> Result<Vec<(String, bool)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// `(key, on)` in file order. `false` / `null` turn a key off; `true`, an
/// options object or a severity string (`"warning"`) turn it on. Keys that
/// are not rules (`$schema`, `extends`) are passed on too: `Config::set`
/// ignores what it doesn't know.
pub fn parse(text: &str) -> Result<Vec<(String, bool)>, String> {
    let value: serde_json::Value = serde_json::from_str(&shared::jsonc::strip(text))
        .map_err(|e| format!("invalid JSON ({e})"))?;
    let object = value.as_object().ok_or("expected a JSON object { ... }")?;
    Ok(object
        .iter()
        .map(|(key, value)| {
            let on = !matches!(
                value,
                serde_json::Value::Bool(false) | serde_json::Value::Null
            );
            (key.clone(), on)
        })
        .collect())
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
        let expected = [
            ("default", false),
            ("MD009", true),
            ("no-hard-tabs", true),
            ("MD001", false),
        ];
        assert_eq!(keys, expected.map(|(k, on)| (k.to_string(), on)));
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
        assert_eq!(found, Some(Ok(vec![("MD010".to_string(), false)])));
    }

    #[test]
    fn finds_the_nearest_config() {
        let root = std::env::temp_dir().join(format!("mdi-markdownlint-{}", std::process::id()));
        let sub = root.join("a").join("b");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join(".markdownlint.json"), r#"{"MD009": false}"#).unwrap();
        let found = find(&sub).map(|p| read(&p));
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(found, Some(Ok(vec![("MD009".to_string(), false)])));
    }
}
