//! Tokens to regions: `#include` and `#define` resolved, `<control>` read,
//! and each region given every opcode it inherits from `<global>`,
//! `<master>` and `<group>` (a later header resets the scopes below it).

use std::path::{Path, PathBuf};

use super::lex::{lex, Token};
use super::SfzError;

/// An opcode as written: its value and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opcode {
    pub name: String,
    pub value: String,
    pub file: PathBuf,
    pub line: u32,
}

/// A `<region>` with everything it inherits, outermost first (a later
/// opcode of the same name wins).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub opcodes: Vec<Opcode>,
}

impl Region {
    /// The value in force for `name`.
    pub fn get(&self, name: &str) -> Option<&Opcode> {
        self.opcodes.iter().rev().find(|o| o.name == name)
    }
}

/// The `<control>` header's settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Control {
    pub default_path: String,
    pub note_offset: i32,
    pub octave_offset: i32,
}

/// A parsed file: its control settings and regions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub control: Control,
    pub regions: Vec<Region>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Scope {
    Control,
    Global,
    Master,
    Group,
    Region,
}

struct State {
    scope: Option<Scope>,
    global: Vec<Opcode>,
    master: Vec<Opcode>,
    group: Vec<Opcode>,
    region: Option<Vec<Opcode>>,
    defines: Vec<(String, String)>,
    out: Parsed,
    errors: Vec<SfzError>,
    depth: u32,
}

impl State {
    fn close_region(&mut self) {
        if let Some(r) = self.region.take() {
            let mut opcodes = Vec::with_capacity(self.global.len() + self.master.len() + self.group.len() + r.len());
            opcodes.extend(self.global.iter().cloned());
            opcodes.extend(self.master.iter().cloned());
            opcodes.extend(self.group.iter().cloned());
            opcodes.extend(r);
            self.out.regions.push(Region { opcodes });
        }
    }

    fn expand(&self, value: &str) -> String {
        let mut v = value.to_string();
        // Longest names first, so $A does not eat $AB.
        let mut defs: Vec<&(String, String)> = self.defines.iter().collect();
        defs.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
        for (n, val) in defs {
            v = v.replace(n.as_str(), val);
        }
        v
    }
}

const MAX_INCLUDE_DEPTH: u32 = 16;

/// Parse `text` (from `file`), reading includes through `read`.
pub fn parse(text: &str, file: &Path, read: &mut dyn FnMut(&Path) -> Result<String, String>) -> Result<Parsed, Vec<SfzError>> {
    let mut st = State {
        scope: None,
        global: Vec::new(),
        master: Vec::new(),
        group: Vec::new(),
        region: None,
        defines: Vec::new(),
        out: Parsed::default(),
        errors: Vec::new(),
        depth: 0,
    };
    run(&mut st, text, file, read);
    st.close_region();
    if st.errors.is_empty() {
        Ok(st.out)
    } else {
        Err(st.errors)
    }
}

fn run(st: &mut State, text: &str, file: &Path, read: &mut dyn FnMut(&Path) -> Result<String, String>) {
    let tokens = match lex(text) {
        Ok(t) => t,
        Err(e) => {
            st.errors.push(SfzError::at(file, e.line, "", e.reason));
            return;
        }
    };
    for t in tokens {
        match t.token {
            Token::Define { name, value } => {
                let value = st.expand(&value);
                st.defines.retain(|(n, _)| *n != name);
                st.defines.push((name, value));
            }
            Token::Include(path) => {
                if st.depth >= MAX_INCLUDE_DEPTH {
                    st.errors.push(SfzError::at(file, t.line, "#include", format!("includes nest deeper than {MAX_INCLUDE_DEPTH}")));
                    continue;
                }
                let path = st.expand(&path).replace('\\', "/");
                let target = file.parent().unwrap_or(Path::new("")).join(&path);
                match read(&target) {
                    Ok(text) => {
                        st.depth += 1;
                        run(st, &text, &target, read);
                        st.depth -= 1;
                    }
                    Err(e) => st.errors.push(SfzError::at(file, t.line, "#include", format!("{path}: {e}"))),
                }
            }
            Token::Header(h) => {
                st.close_region();
                let scope = match h.as_str() {
                    "control" => Scope::Control,
                    "global" => Scope::Global,
                    "master" => Scope::Master,
                    "group" => Scope::Group,
                    "region" => Scope::Region,
                    other => {
                        st.errors.push(SfzError::at(file, t.line, &format!("<{other}>"), "header not supported".into()));
                        st.scope = None;
                        continue;
                    }
                };
                match scope {
                    Scope::Global => {
                        st.global.clear();
                        st.master.clear();
                        st.group.clear();
                    }
                    Scope::Master => {
                        st.master.clear();
                        st.group.clear();
                    }
                    Scope::Group => st.group.clear(),
                    Scope::Region => st.region = Some(Vec::new()),
                    Scope::Control => {}
                }
                st.scope = Some(scope);
            }
            Token::Opcode { name, value } => {
                let value = st.expand(&value);
                let op = Opcode { name, value, file: file.to_path_buf(), line: t.line };
                match st.scope {
                    None => st.errors.push(SfzError::at(file, t.line, &op.name, "an opcode before any header".into())),
                    Some(Scope::Control) => control(st, op),
                    Some(Scope::Global) => st.global.push(op),
                    Some(Scope::Master) => st.master.push(op),
                    Some(Scope::Group) => st.group.push(op),
                    Some(Scope::Region) => st.region.get_or_insert_with(Vec::new).push(op),
                }
            }
        }
    }
}

fn control(st: &mut State, op: Opcode) {
    let int = |st: &mut State, op: &Opcode| -> i32 {
        op.value.parse::<i32>().unwrap_or_else(|_| {
            st.errors.push(SfzError::at(&op.file, op.line, &op.name, format!("'{}' is not an integer", op.value)));
            0
        })
    };
    match op.name.as_str() {
        "default_path" => st.out.control.default_path = op.value.replace('\\', "/"),
        "note_offset" => st.out.control.note_offset = int(st, &op),
        "octave_offset" => st.out.control.octave_offset = int(st, &op),
        _ => st.errors.push(SfzError::at(&op.file, op.line, &op.name, "not supported in <control>".into())),
    }
}
