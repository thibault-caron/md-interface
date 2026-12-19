//! "JSON with comments", as in Zed's and VS Code's settings files: plain JSON
//! plus `//` and `/* */` comments and trailing commas. `strip` turns it into
//! strict JSON that `serde_json` can parse.

/// Removes comments and trailing commas outside of strings, and a leading
/// byte order mark (Notepad, PowerShell 5 `Set-Content -Encoding utf8`).
pub fn strip(input: &str) -> String {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;

    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                // Line comment: skip to end of line, keep the newline.
                for c in chars.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = '\0';
                for c in chars.by_ref() {
                    if prev == '*' && c == '/' {
                        break;
                    }
                    prev = c;
                }
                out.push(' ');
            }
            '}' | ']' => {
                // Drop a trailing comma before the closing bracket.
                let kept = out.trim_end().len();
                if out[..kept].ends_with(',') {
                    out.truncate(kept - 1);
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::strip;

    #[test]
    fn strips_comments_and_trailing_commas() {
        let input = r#"{
            // line comment
            "a": "http://not-a-comment", /* block */
            "b": [1, 2,],
        }"#;
        let value: serde_json::Value = serde_json::from_str(&strip(input)).unwrap();
        assert_eq!(
            value,
            serde_json::json!({ "a": "http://not-a-comment", "b": [1, 2] })
        );
    }

    #[test]
    fn drops_a_byte_order_mark() {
        assert_eq!(strip("\u{feff}{}"), "{}");
    }

    #[test]
    fn unterminated_block_comment_is_invalid_json_not_a_panic() {
        let stripped = strip("{ \"a\": 1 /* open");
        assert!(serde_json::from_str::<serde_json::Value>(&stripped).is_err());
    }

    #[test]
    fn a_string_ending_in_a_backslash_ends_there() {
        // `"a\\"` is the string `a\`: the quote after it closes it.
        let input = r#"{"a": "a\\", "b": 1, // c
        }"#;
        let value: serde_json::Value = serde_json::from_str(&strip(input)).unwrap();
        assert_eq!(value, serde_json::json!({ "a": "a\\", "b": 1 }));
    }

    #[test]
    fn keeps_escaped_quotes_in_strings() {
        assert_eq!(strip(r#"{"a": "x\"//y"}"#), r#"{"a": "x\"//y"}"#);
    }
}
