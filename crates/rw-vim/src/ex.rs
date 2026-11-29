//! Ex command parsing shared by the command line and `:normal`/macro replay.
//!
//! The parser only understands Vim's command *shape* (range, name, bang, argument text). Surface
//! adapters decide what `:d`, `:y`, `:s`, `:g`, `:normal`, `:mk`, `:rename` … mean for their own
//! buffer.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExRange {
    Current,
    All,
    Selection,
    Line(u32),
    Lines(u32, u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExCommand {
    pub range: Option<ExRange>,
    /// Lower-case command name (`s`, `g`, `normal`, `set`, ...). `!` alone is the shell form.
    pub name: String,
    pub bang: bool,
    /// Everything after the command name (without the leading space).
    pub args: String,
    /// Original text after the optional leading `:`.
    pub raw: String,
}

impl ExCommand {
    /// Parse `text` (with or without a leading `:`). Returns `None` for an empty command.
    pub fn parse(text: &str) -> Option<Self> {
        let raw = text.trim().trim_start_matches(':').trim();
        if raw.is_empty() {
            return None;
        }

        let (range, rest) = parse_range(raw);
        let rest = rest.trim_start();
        if rest.is_empty() {
            return None;
        }

        // `:!command` is the shell escape. Keep `!` as the name so the host can reject it or run
        // it behind an explicit policy.
        if let Some(shell) = rest.strip_prefix('!') {
            return Some(Self {
                range,
                name: "!".into(),
                bang: false,
                args: shell.trim().to_owned(),
                raw: raw.to_owned(),
            });
        }

        // Vim command names are alphabetic; `s/foo/bar/` and `g/pat/d` have no separating
        // whitespace, so stop at the first non-letter rather than at whitespace.
        let name_end = rest
            .char_indices()
            .find(|(_, ch)| !ch.is_ascii_alphabetic())
            .map_or(rest.len(), |(index, _)| index);
        if name_end == 0 {
            return None;
        }
        let mut name = rest[..name_end].to_owned();
        let mut after = &rest[name_end..];
        let bang = after.starts_with('!');
        if bang {
            after = &after[1..];
        }
        // `s`, `d`, `y`, `g`, `v`, `normal` are case-sensitive in Vim only where it matters;
        // normalising keeps dispatch simple and matches the `:Set` tolerance of most editors.
        name.make_ascii_lowercase();
        Some(Self {
            range,
            name,
            bang,
            args: after.trim_start().to_owned(),
            raw: raw.to_owned(),
        })
    }

    pub fn is(&self, name: &str) -> bool {
        self.name == name
    }
}

fn parse_range(text: &str) -> (Option<ExRange>, &str) {
    if let Some(rest) = text.strip_prefix('%') {
        return (Some(ExRange::All), rest);
    }
    if let Some(rest) = text.strip_prefix("'<,'>") {
        return (Some(ExRange::Selection), rest);
    }
    if let Some(rest) = text.strip_prefix('.') {
        return (Some(ExRange::Current), rest);
    }

    let bytes = text.as_bytes();
    let mut index = 0;
    let mut first = None;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index > 0 {
        first = text[..index].parse::<u32>().ok();
    }
    if first.is_none() {
        return (None, text);
    }

    let mut range = ExRange::Line(first.unwrap_or(1));
    if index < bytes.len() && (bytes[index] == b',' || bytes[index] == b';') {
        let separator = index;
        index += 1;
        let start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index > start {
            let second = text[start..index].parse::<u32>().ok();
            if let Some(second) = second {
                let first = match range {
                    ExRange::Line(line) => line,
                    _ => 1,
                };
                range = ExRange::Lines(first.min(second), first.max(second));
            }
        } else if bytes[separator] == b',' && index == separator + 1 {
            // `:1,` means 1..current line; the adapter resolves `Current`.
            range = ExRange::Lines(
                match range {
                    ExRange::Line(line) => line,
                    _ => 1,
                },
                u32::MAX,
            );
        } else {
            return (Some(range), &text[separator + 1..]);
        }
    }
    (Some(range), &text[index..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_bang() {
        let command = ExCommand::parse(":set novim").unwrap();
        assert_eq!(command.name, "set");
        assert_eq!(command.args, "novim");
        assert!(!command.bang);

        let command = ExCommand::parse("q!").unwrap();
        assert_eq!(command.name, "q");
        assert!(command.bang);
    }

    #[test]
    fn parses_ranges() {
        assert_eq!(ExCommand::parse("%d").unwrap().range, Some(ExRange::All));
        assert_eq!(
            ExCommand::parse("'<,'>y").unwrap().range,
            Some(ExRange::Selection)
        );
        assert_eq!(
            ExCommand::parse(".d").unwrap().range,
            Some(ExRange::Current)
        );
        assert_eq!(
            ExCommand::parse("12,15d").unwrap().range,
            Some(ExRange::Lines(12, 15))
        );
        assert_eq!(
            ExCommand::parse("12;15d").unwrap().range,
            Some(ExRange::Lines(12, 15))
        );
        assert_eq!(
            ExCommand::parse("12d").unwrap().range,
            Some(ExRange::Line(12))
        );
    }

    #[test]
    fn keeps_arguments_after_bang() {
        let command = ExCommand::parse("s/foo/bar/g").unwrap();
        assert_eq!(command.name, "s");
        assert!(!command.bang);
        assert_eq!(command.args, "/foo/bar/g");

        let command = ExCommand::parse("normal! 3j").unwrap();
        assert_eq!(command.name, "normal");
        assert!(command.bang);
        assert_eq!(command.args, "3j");
    }

    #[test]
    fn shell_escape_and_empty() {
        assert_eq!(ExCommand::parse("!ls").unwrap().name, "!");
        assert_eq!(ExCommand::parse("!ls").unwrap().args, "ls");
        assert!(ExCommand::parse("").is_none());
        assert!(ExCommand::parse(":").is_none());
    }
}
