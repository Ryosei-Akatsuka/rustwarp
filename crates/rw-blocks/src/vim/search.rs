//! Block search over the structural buffer.
//!
//! The haystack is built in [`super::buffer`] and includes the opcode, rendered labels, resolved
//! fields, variable names, custom-block proprocode text and attached comments. Matching is a
//! case-insensitive substring test; `n`/`N` wrap around the pre-order sequence.

use super::buffer::Buffer;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchState {
    pub query: String,
    pub backwards: bool,
    /// `f`/`t` style single-character search vs. an explicit `/` query.
    pub whole_label: bool,
}

impl SearchState {
    pub fn new(query: String, backwards: bool) -> Self {
        Self {
            query,
            backwards,
            whole_label: false,
        }
    }
}

/// Next matching block from `from` (exclusive) in pre-order, wrapping once.
pub fn find(buffer: &Buffer, from: Option<usize>, query: &str, backwards: bool) -> Option<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() || buffer.blocks.is_empty() {
        return None;
    }
    let len = buffer.blocks.len();
    let start = match from {
        Some(index) => index as isize,
        None if backwards => len as isize,
        None => -1,
    };
    let step = if backwards { -1 } else { 1 };
    for offset in 1..=len as isize {
        let index = (start + step * offset).rem_euclid(len as isize) as usize;
        if buffer.blocks[index].search.contains(&query) {
            return Some(index);
        }
    }
    None
}

/// Next match without wrapping (used by the HUD to report a miss).
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Workspace;

    #[test]
    fn finds_by_opcode_field_and_wraps() {
        let workspace = Workspace::parse(
            r#"<xml>
                <block type="motion_movesteps" id="a" x="0" y="0">
                    <value name="STEPS"><shadow type="math_number" id="n"><field name="NUM">10</field></shadow></value>
                </block>
                <block type="looks_say" id="b" x="0" y="120">
                    <value name="MESSAGE"><shadow type="text" id="t"><field name="TEXT">hello</field></shadow></value>
                </block>
            </xml>"#,
        )
        .unwrap();
        let geometry = crate::layout::Layout::default();
        let buffer = Buffer::build(
            &workspace,
            &geometry,
            &crate::definitions::Definitions::default(),
        );
        assert_eq!(find(&buffer, None, "move", false), Some(0));
        assert_eq!(find(&buffer, None, "hello", false), Some(1));
        assert_eq!(find(&buffer, Some(1), "move", false), Some(0));
        assert_eq!(find(&buffer, None, "missing", false), None);
    }
}
