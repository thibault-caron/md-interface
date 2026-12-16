//! Reads a project's `.markdownlint.jsonc` / `.markdownlint.json`, so lint
//! matches CI and other editors. Returns the keys in file order; the caller
//! feeds them to `mdi_markdown::lint::Config::set` (this crate does not
//! depend on `mdi_markdown`).

use std::path::{Path, PathBuf};

/// Names searched in each folder, in markdownlint's order.
const NAMES: &[&str] = &[".markdownlint.jsonc", ".markdownlint.json"];

/// The config that applies to files in `dir`: the first one found in `dir`
/// or a folder above. `Ok(None)` if there is none; `Err` (message naming
/// the file) if it can't be read or parsed.
pub fn load(dir: &Path) -> Result<Option<Vec<(String, bool)>>, String> {
    let Some(path) = find(dir) else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn find(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .flat_map(|d| NAMES.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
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
    fn finds_the_nearest_config() {
        let root = std::env::temp_dir().join(format!("mdi-markdownlint-{}", std::process::id()));
        let sub = root.join("a").join("b");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join(".markdownlint.json"), r#"{"MD009": false}"#).unwrap();
        let found = load(&sub);
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(found, Ok(Some(vec![("MD009".to_string(), false)])));
    }
}
