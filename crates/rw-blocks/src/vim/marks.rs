//! Marks (`m{a-z}`, `'{a-z}`) and the jump list (`Ctrl+o` / `Ctrl+i`).

use std::collections::BTreeMap;

use super::buffer::Position;

#[derive(Clone, Debug, Default)]
pub struct Marks {
    marks: BTreeMap<char, Position>,
}

impl Marks {
    pub fn set(&mut self, name: char, position: Position) {
        if name.is_ascii_lowercase() {
            self.marks.insert(name, position);
        }
    }

    pub fn get(&self, name: char) -> Option<&Position> {
        self.marks.get(&name)
    }

    pub fn remove(&mut self, name: char) {
        self.marks.remove(&name);
    }
}

#[derive(Clone, Debug, Default)]
pub struct JumpList {
    entries: Vec<Position>,
    index: usize,
}

impl JumpList {
    /// Record a jump target. Consecutive duplicates are collapsed.
    pub fn push(&mut self, position: Position) {
        if self.entries.last() == Some(&position) {
            return;
        }
        if self.index + 1 < self.entries.len() {
            self.entries.truncate(self.index + 1);
        }
        self.entries.push(position);
        if self.entries.len() > 100 {
            self.entries.remove(0);
        }
        self.index = self.entries.len().saturating_sub(1);
    }

    pub fn back(&mut self) -> Option<Position> {
        if self.index == 0 {
            return None;
        }
        self.index -= 1;
        self.entries.get(self.index).cloned()
    }

    pub fn forward(&mut self) -> Option<Position> {
        if self.index + 1 >= self.entries.len() {
            return None;
        }
        self.index += 1;
        self.entries.get(self.index).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_round_trip_and_jump_list_moves_both_ways() {
        let mut marks = Marks::default();
        marks.set('a', Position::Block("one".into()));
        assert_eq!(marks.get('a'), Some(&Position::Block("one".into())));
        marks.set('A', Position::Block("ignored".into()));
        assert!(marks.get('A').is_none());

        let mut jumps = JumpList::default();
        jumps.push(Position::Block("one".into()));
        jumps.push(Position::Block("two".into()));
        assert_eq!(jumps.back(), Some(Position::Block("one".into())));
        assert_eq!(jumps.forward(), Some(Position::Block("two".into())));
    }
}
