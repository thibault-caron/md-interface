//! A whole section: a heading and all under it, up to the next heading of
//! its level or above. Moved among the others, or its headings all raised
//! or lowered by a level. Not the headings in a list or a quote: they hold
//! no section of the document.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

use crate::{BlockRef, Parsed, model::BlockKind};

/// What to do with a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionEdit {
    /// Its headings one level higher: a `#` less.
    Promote,
    /// One level lower: a `#` more.
    Demote,
    /// Before the section above it, of the same level.
    MoveUp,
    /// After the section below it.
    MoveDown,
    /// Before this heading, by its place among all; `None`: to the end.
    MoveBefore(Option<usize>),
}

impl Parsed {
    /// `edit` on the section of heading `ix` (among all the headings), or of
    /// the one the cursor is in, in `text`, what was parsed. The cursor, at
    /// byte `cursor`, goes with its text. Also where the heading is once
    /// done. The error says why not.
    pub fn edit_section(
        &self,
        ix: Option<usize>,
        edit: SectionEdit,
        text: &str,
        cursor: usize,
    ) -> Result<(Transaction, usize), &'static str> {
        let nested = "a heading in a list or a quote has no section";
        let all: Vec<BlockRef> = self.headings().collect();
        let above = |b: &BlockRef| is_own(b) && b.range.start <= cursor;
        let ix = ix.or_else(|| all.iter().rposition(above));
        let ix = ix.ok_or("no heading above the cursor")?;
        let place = |ix: usize| {
            let heading = all.get(ix)?;
            is_own(heading).then(|| all[..ix].iter().filter(|b| is_own(b)).count())
        };
        let at = place(ix).ok_or(nested)?;
        let own: Vec<&BlockRef> = all.iter().filter(|b| is_own(b)).collect();
        let level = |i: usize| level(own[i]);
        // The heading after the section of heading `i`.
        let after = |i: usize| {
            let next = (i + 1..own.len()).find(|&next| level(next) <= level(i));
            next.unwrap_or(own.len())
        };
        let start = |i: usize| own.get(i).map_or(text.len(), |b| line_start(text, b));
        let end = after(at);
        let target = match edit {
            SectionEdit::Promote | SectionEdit::Demote => {
                let down = edit == SectionEdit::Demote;
                let headings = &own[at..end];
                if headings.iter().any(|b| self::level(b) == 6) && down {
                    return Err("a heading of this section is at the last level");
                }
                if level(at) == 1 && !down {
                    return Err("this heading is at the first level");
                }
                let edits = headings.iter().flat_map(|b| relevel(text, b, down));
                let tx = Transaction::new(edits.collect());
                let cursor = tx.map_offset_after(cursor);
                let heading = tx.map_offset(own[at].range.start);
                return Ok((tx.with_selection(cursor..cursor), heading));
            }
            SectionEdit::MoveUp => {
                let above = (0..at).rfind(|&i| level(i) <= level(at));
                let above = above.filter(|&i| level(i) == level(at));
                above.ok_or("no section of this level above it")?
            }
            SectionEdit::MoveDown => {
                let below = Some(end).filter(|&i| i < own.len() && level(i) == level(at));
                after(below.ok_or("no section of this level below it")?)
            }
            SectionEdit::MoveBefore(None) => own.len(),
            SectionEdit::MoveBefore(Some(target)) => place(target).ok_or(nested)?,
        };
        if (at..=end).contains(&target) {
            return Err("this section is there already");
        }
        let section = start(at)..start(end);
        if self.cuts_details(&section) {
            return Err("a <details> starts in this section and ends in another, or the reverse");
        }
        // Of two sections that trade places, the other one too.
        let crossed = match edit {
            SectionEdit::MoveUp => start(target)..section.start,
            SectionEdit::MoveDown => section.end..start(target),
            _ => 0..0,
        };
        if self.cuts_details(&crossed) {
            return Err("this section would leave its <details>, or enter another");
        }
        // It would take in what is then put after it.
        if section.end == text.len() || target == own.len() {
            let last = self.block_count().saturating_sub(1);
            if self.is_open_code(last, text) || self.is_open_html(last, text) {
                return Err("the last code block or HTML of the file is not closed");
            }
        }
        Ok(moved(text, section, start(target), cursor))
    }

    /// Whether a part of `<details>` is in `range` without the other.
    fn cuts_details(&self, range: &Range<usize>) -> bool {
        let mut open = 0;
        for b in self.details() {
            if !range.contains(&b.range.start) {
                continue;
            }
            match b.kind {
                BlockKind::Details { .. } => open += 1,
                BlockKind::DetailsEnd if open == 0 => return true,
                BlockKind::DetailsEnd => open -= 1,
                _ => {}
            }
        }
        open > 0
    }
}

fn is_own(b: &BlockRef) -> bool {
    b.depth == 0 && b.quote == 0
}

fn level(b: &BlockRef) -> u8 {
    match b.kind {
        BlockKind::Heading(level) => level,
        _ => 0,
    }
}

/// Up to 3 spaces may be before a heading.
fn line_start(text: &str, b: &BlockRef) -> usize {
    crate::lines::start(text, b.range.start)
}

/// Heading `b` one level lower if `down`, else higher.
fn relevel(text: &str, b: &BlockRef, down: bool) -> Vec<Edit> {
    let written = text[b.range.clone()].trim_end();
    let at = b.range.start + written.len() - written.trim_start().len();
    let written = written.trim_start();
    // Not `#tag`, underlined.
    let text_at = written.trim_start_matches('#');
    if text_at.len() < written.len() && (text_at.is_empty() || text_at.starts_with([' ', '\t'])) {
        return vec![match down {
            true => Edit::new(at..at, "#"),
            false => Edit::new(at..at + 1, ""),
        }];
    }
    // Underlined with `===` or `---`: there are only these two levels.
    let line = written.rfind('\n').map_or(0, |i| i + 1);
    let under = at + line..at + written.len();
    let level = level(b);
    if level == 1 || !down {
        let to = if down { "-" } else { "=" };
        let marks = text[under.clone()].trim_start().len();
        return vec![Edit::new(under.end - marks..under.end, to.repeat(marks))];
    }
    let title = written[..line].trim_end();
    let mut edits = vec![Edit::new(at..at, "### ")];
    // On one line.
    for (i, _) in title.match_indices('\n') {
        let rest = &title[i + 1..];
        let spaces = rest.len() - rest.trim_start().len();
        edits.push(Edit::new(at + i..at + i + 1 + spaces, " "));
    }
    edits.push(Edit::new(at + title.len()..under.end, ""));
    edits
}

/// Whether a line put at `at` has a blank one above, or nothing.
fn is_apart(text: &str, at: usize) -> bool {
    let above = text[..at].strip_suffix('\n');
    at == 0 || above.is_some_and(|above| above.rsplit('\n').next().unwrap_or("").trim().is_empty())
}

/// `section` put at `to`, outside of it, with blank lines around where
/// there were none, and where it is then. The end of the file stays as it
/// was. The headings that get another text above lose the spaces before them:
/// after a list, they would go in it.
fn moved(text: &str, section: Range<usize>, to: usize, cursor: usize) -> (Transaction, usize) {
    let indent = |at: usize| text[at..].len() - text[at..].trim_start_matches(' ').len();
    let head = section.start + indent(section.start);
    let body = text[head..section.end].trim_end();
    let mut out = String::new();
    let mut cut = section.start..section.end + indent(section.end);
    let at = if to == text.len() {
        let end = text.trim_end().len();
        out.push_str("\n\n");
        end
    } else {
        if !is_apart(text, to) {
            out.push('\n');
        }
        to
    };
    let before = out.len();
    out.push_str(body);
    if to != text.len() {
        let tail = &text[head + body.len()..section.end];
        match section.end == text.len() || tail.matches('\n').count() < 2 {
            true => out.push_str("\n\n"),
            false => out.push_str(tail),
        }
    }
    let mut join = "";
    if section.end == text.len() {
        // What is then last ends as the section did.
        cut = text[..section.start].trim_end().len()..head + body.len();
    } else if !is_apart(text, section.start) {
        join = "\n";
    }
    let gone = if at > section.start {
        cut.len() - join.len()
    } else {
        0
    };
    let start = at + before - gone;
    let cursor = match section.contains(&cursor) || cursor == section.end {
        true => start + cursor.saturating_sub(head).min(body.len()),
        false => start,
    };
    let mut edits = vec![Edit::new(at..at + indent(at), out), Edit::new(cut, join)];
    edits.sort_by_key(|e| e.range.start);
    let tx = Transaction::new(edits).with_selection(cursor..cursor);
    (tx, start)
}

#[cfg(test)]
mod tests {
    use super::{SectionEdit::*, *};

    /// `edit` on the section of the heading at `|`, the cursor.
    fn run(edit: SectionEdit, input: &str) -> Result<String, &'static str> {
        let cursor = input.find('|').unwrap();
        let text = input.replacen('|', "", 1);
        let parsed = crate::parse(&text);
        let ix = parsed.heading_ix_at(cursor).unwrap();
        let (tx, heading) = parsed.edit_section(Some(ix), edit, &text, cursor)?;
        assert_eq!(
            parsed.edit_section(None, edit, &text, cursor).unwrap().0,
            tx
        );
        let mut out = match tx.compose(&text) {
            Some((range, new)) => format!("{}{new}{}", &text[..range.start], &text[range.end..]),
            None => text,
        };
        // Where the heading is said to be, there is one.
        let now = crate::parse(&out);
        assert!(now.headings().any(|b| b.range.start == heading), "{out:?}");
        out.insert(tx.selection.clone().unwrap().start, '|');
        Ok(out)
    }

    #[track_caller]
    fn check(edit: SectionEdit, input: &str, want: &str) {
        assert_eq!(run(edit, input).as_deref(), Ok(want));
    }

    #[test]
    fn levels() {
        check(
            Demote,
            "# |A\n\n## B ##\n\nx\n\n# C\n",
            "## |A\n\n### B ##\n\nx\n\n# C\n",
        );
        check(
            Promote,
            "# A\n\n  ## |B\n\n### C\n\n## D\n",
            "# A\n\n  # |B\n\n## C\n\n## D\n",
        );
        // Underlined.
        check(
            Demote,
            "|A\n===\n\nB\nb\n---\n\nx\n",
            "|A\n---\n\n### B b\n\nx\n",
        );
        check(Promote, "A|\n---\n", "A|\n===\n");
        // Not text that only looks like one.
        check(
            Demote,
            "# |A\n\n```\n# x\n```\n\n> # q\n",
            "## |A\n\n```\n# x\n```\n\n> # q\n",
        );
        // A title that starts with `#`.
        check(Promote, "|#tag\n---\n", "|#tag\n===\n");
        check(Demote, "|#tag\n===\n", "|#tag\n---\n");
        check(Demote, "|#tag\n---\n", "### |#tag\n");
        assert!(run(Promote, "# |A\n").is_err());
        assert!(run(Demote, "# |A\n\n###### B\n").is_err());
        assert!(run(Demote, "# A\n\n> ## |B\n").is_err());
    }

    #[test]
    fn moves_among_its_own() {
        let text = "# T\n\n## A\n\na\n\n### A1\n\n## |B\n\nb\n\n## C\n\nc\n";
        check(
            MoveUp,
            text,
            "# T\n\n## |B\n\nb\n\n## A\n\na\n\n### A1\n\n## C\n\nc\n",
        );
        check(
            MoveDown,
            text,
            "# T\n\n## A\n\na\n\n### A1\n\n## C\n\nc\n\n## |B\n\nb\n",
        );
        assert!(run(MoveUp, "# T\n\n## |A\n\n## B\n").is_err());
        assert!(run(MoveDown, "# T\n\n## |A\n\n# U\n\n## B\n").is_err());
        // The last one up: the file still ends as it did.
        check(MoveUp, "## A\n\na\n\n## B\n\nb|", "## B\n\nb|\n\n## A\n\na");
        check(MoveUp, "## A\n## B|\n", "## B|\n\n## A\n");
        // A blank line where a title would join the text above it.
        check(
            MoveDown,
            "x\n## |A\n## B\nb\n## C\n",
            "x\n\n## B\nb\n\n## |A\n\n## C\n",
        );
    }

    #[test]
    fn moves_anywhere() {
        let text = "# A\n\na\n\n# B|\n\nb\n\n> # Q\n\n# C\n\nc\n";
        check(
            MoveBefore(Some(0)),
            text,
            "# B|\n\nb\n\n> # Q\n\n# A\n\na\n\n# C\n\nc\n",
        );
        check(
            MoveBefore(None),
            text,
            "# A\n\na\n\n# C\n\nc\n\n# B|\n\nb\n\n> # Q\n",
        );
        for there in [1, 3] {
            assert!(run(MoveBefore(Some(there)), text).is_err());
        }
        assert!(run(MoveBefore(Some(2)), text).is_err(), "in a quote");
        assert!(
            run(MoveBefore(Some(1)), "# |A\n\n## B\n\n# C\n").is_err(),
            "in itself"
        );
        // Would take in what is put after it.
        for open in [
            "```\ncode",
            "````\ncode\n```",
            "<pre>\nx",
            "<SCRIPT a>\nx",
            "<!-- x",
            "<?x",
            "<![CDATA[x",
        ] {
            let text = format!("# A\n\n# |B\n\n{open}\n");
            assert!(run(MoveUp, &text).is_err(), "{open}");
        }
        for closed in [
            "```\ncode\n````",
            "~~~~\ncode\n~~~~",
            "<pre>\nx</pre>",
            "<?x?>",
            "<div>\nx",
        ] {
            let text = format!("# A\n\n# |B\n\n{closed}\n");
            assert!(run(MoveUp, &text).is_ok(), "{closed}");
        }
    }

    /// Of two sections that trade places, either way.
    #[cfg(feature = "html")]
    #[test]
    fn details_are_kept_whole() {
        assert!(run(MoveUp, "<details>\n\n# A\n\n# |B\n\n</details>\n").is_err());
        let text = "<details>\n\n# |A\n\na\n\n# B\n\n</details>\n\n# C\n";
        assert!(run(MoveDown, text).is_err());
        let whole = "# |A\n\n# B\n\n<details>\n\nx\n\n</details>\n";
        assert!(run(MoveDown, whole).is_ok());
    }

    /// A heading with spaces before it would go in the list above it.
    #[test]
    fn not_into_a_list() {
        check(
            MoveDown,
            "  ## |A\n\na\n\n## B\n\n- i\n",
            "## B\n\n- i\n\n## |A\n\na\n",
        );
        // The heading after it, where it was; the one it is put before.
        check(
            MoveUp,
            "## A\n\n- i\n\n## B|\n\n  ## C\n",
            "## B|\n\n## A\n\n- i\n\n## C\n",
        );
        check(MoveUp, "  ## A\n\n## |B\n\n- i\n", "## |B\n\n- i\n\n## A\n");
    }

    /// Whatever the spaces around, the same headings are there, moved.
    #[test]
    fn nothing_is_lost() {
        let parts = [
            "# A\n",
            "\n# B\n\nb\n\n\n",
            "T\n===\n",
            "# C\n- i\n",
            "\n\n# D",
        ];
        for n in 0..parts.len() {
            let mut parts = parts;
            parts.rotate_left(n);
            let text = parts.join("\n");
            let parsed = crate::parse(&text);
            let ids = |p: &Parsed| p.heading_ids().map(|(_, id)| id).collect::<Vec<_>>();
            for from in 0..5 {
                for to in (0..5).map(Some).chain([None]) {
                    let edit = MoveBefore(to);
                    let Ok((tx, _)) = parsed.edit_section(Some(from), edit, &text, 0) else {
                        assert!([Some(from), Some(from + 1).filter(|n| *n < 5)].contains(&to));
                        continue;
                    };
                    let (range, new) = tx.compose(&text).unwrap();
                    let new = format!("{}{new}{}", &text[..range.start], &text[range.end..]);
                    let mut want = ids(&parsed);
                    let id = want.remove(from);
                    let to = to.unwrap_or(5);
                    want.insert(to - usize::from(to > from), id);
                    assert_eq!(
                        ids(&crate::parse(&new)),
                        want,
                        "{text:?} {from} {to} {new:?}"
                    );
                    let words = |s: &str| {
                        let mut w: Vec<_> = s.split_whitespace().map(String::from).collect();
                        w.sort();
                        w
                    };
                    assert_eq!(words(&new), words(&text));
                }
            }
        }
    }
}
