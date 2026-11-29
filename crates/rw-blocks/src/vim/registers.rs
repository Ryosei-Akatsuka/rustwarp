//! Registers store block-tree fragments, not text. A register holds one [`Run`] per contiguous
//! `next` chain so a multi-stack yank pastes sequentially in the same order.

use std::collections::BTreeMap;

use egui::Pos2;

use crate::model::{Id, Workspace};

/// One contiguous `next` chain (and its value subtrees), with the source position for loose
/// placement.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub workspace: Workspace,
    pub root: Id,
    pub at: Pos2,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Register {
    pub runs: Vec<Run>,
    /// The head was a reporter/boolean/square block: paste may fill a value input.
    pub is_value: bool,
}

impl Register {
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// Append another register's runs (used by uppercase register names).
    pub fn append(&mut self, other: Register) {
        if self.runs.is_empty() {
            self.is_value = other.is_value;
        }
        self.runs.extend(other.runs);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Registers {
    unnamed: Option<Register>,
    yank: Option<Register>,
    delete: Option<Register>,
    named: BTreeMap<char, Register>,
    /// Last explicit named register (`"a`), used by `p` after `"ap`.
    selected: Option<char>,
}

impl Registers {
    pub fn set_yank(&mut self, register: Register) {
        if register.is_empty() {
            return;
        }
        self.unnamed = Some(register.clone());
        self.yank = Some(register);
    }

    pub fn set_delete(&mut self, register: Register) {
        if register.is_empty() {
            return;
        }
        self.unnamed = Some(register.clone());
        self.delete = Some(register);
    }

    /// Store an operator result in the requested register. Uppercase appends.
    pub fn store(&mut self, name: Option<char>, register: Register, yank: bool) {
        if let Some(name) = name {
            match name {
                '0' => {
                    if yank {
                        self.yank = Some(register.clone());
                    }
                    self.unnamed = Some(register);
                }
                '-' => {
                    if !yank {
                        self.delete = Some(register.clone());
                    }
                    self.unnamed = Some(register);
                }
                '+' | '*' => {
                    self.unnamed = Some(register);
                }
                'A'..='Z' => {
                    let key = name.to_ascii_lowercase();
                    let entry = self.named.entry(key).or_default();
                    entry.append(register.clone());
                    let combined = entry.clone();
                    self.unnamed = Some(combined.clone());
                    if yank {
                        self.yank = Some(combined);
                    } else {
                        self.delete = Some(combined);
                    }
                    self.selected = Some(key);
                }
                'a'..='z' => {
                    self.named.insert(name, register.clone());
                    self.unnamed = Some(register.clone());
                    if yank {
                        self.yank = Some(register);
                    } else {
                        self.delete = Some(register);
                    }
                    self.selected = Some(name);
                }
                _ => self.unnamed = Some(register),
            }
        } else if yank {
            self.set_yank(register);
        } else {
            self.set_delete(register);
        }
    }

    pub fn get(&self, name: Option<char>) -> Option<&Register> {
        match name {
            None => self.unnamed.as_ref(),
            Some('0') => self.yank.as_ref(),
            Some('-') => self.delete.as_ref(),
            Some('+') | Some('*') => self.unnamed.as_ref(),
            Some(name) => self.named.get(&name.to_ascii_lowercase()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn register(name: &str) -> Register {
        let workspace = Workspace::parse(&format!(
            r#"<xml><block type="motion_movesteps" id="{name}"/></xml>"#
        ))
        .unwrap();
        Register {
            runs: vec![Run {
                workspace,
                root: name.to_owned(),
                at: Pos2::ZERO,
            }],
            is_value: false,
        }
    }

    #[test]
    fn uppercase_appends_runs_and_zero_is_yank_only() {
        let mut registers = Registers::default();
        registers.store(Some('a'), register("one"), true);
        registers.store(Some('A'), register("two"), true);
        assert_eq!(registers.get(Some('a')).unwrap().runs.len(), 2);
        registers.store(None, register("three"), false);
        assert_eq!(registers.get(None).unwrap().runs[0].root, "three");
        assert_eq!(registers.get(Some('0')).unwrap().runs[0].root, "one");
    }
}
