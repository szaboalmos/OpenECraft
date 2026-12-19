//! A check of the files of a split project or project folder as files (plan 3.25, PR 7), for
//! files edited by hand, by an agent or merged by git as text: each problem with its file and
//! line. It reads the files themselves, so it also names what keeps a project from opening;
//! only the IDs used twice come from the project read from them (`Project::object_ids`).
//! Matching the files against their schemas is roadmap 3.21, a pre-commit hook 3.29.

use super::{alone_path, conflict_line, file_stem, graphics, group_kind, group_path, id_key, keyed, library, list_path, old_part_file, parse_id_key, part_file, record_path, ungrouped_file, Fields, Files, Index, Raw, Rule, INDEX, ORDER, PAGES, PARTS, PART_KEY, RULES};
use crate::model::Project;
use crate::objectid;
use openecraft_i18n::{tr, tr_args, tr_const, tr_fmt};
use std::collections::{BTreeMap, BTreeSet};

/// The kind of a problem of [`check`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Problem {
    /// The file is no JSON, git left both sides of a merge conflict in it, or it is JSON of
    /// another form than the reader takes (an order that is no list of texts, a key written twice
    /// in an object other than a record of a map or group file); also a save of a split project
    /// that was stopped, and a project whose files all pass but that does not open from them
    /// (named at the index).
    Parse,
    /// An ID that is no whole number of a client and a counter (also one written as a text), a
    /// page without an ID, or a key of a group file that does not name the ID of its record.
    MalformedId,
    /// Two objects with the same ID, or a record key written twice in a map or group file.
    DuplicateId,
    /// A reference to an object, a record or a file the project does not have.
    MissingObject,
    /// Objects of a client number without its file in `data/clients/`.
    ClientWithoutFile,
    /// A record in another file than the one its key or ID names.
    WrongFile,
}

impl Problem {
    /// The name of the problem in machine readable output.
    pub fn name(self) -> &'static str {
        match self {
            Problem::Parse => "parse",
            Problem::MalformedId => "malformed_id",
            Problem::DuplicateId => "duplicate_id",
            Problem::MissingObject => "missing_object",
            Problem::ClientWithoutFile => "client_without_file",
            Problem::WrongFile => "wrong_file",
        }
    }
}

/// A problem of a file at a line (counted from 1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub file: String,
    pub line: usize,
    pub problem: Problem,
    pub message: String,
}

/// A JSON value with the line it starts on.
#[derive(Debug)]
struct Node {
    line: usize,
    value: Value,
}

#[derive(Debug)]
enum Value {
    /// The members with the line of their key.
    Object(Vec<(String, usize, Node)>),
    Array(Vec<Node>),
    /// The number as written.
    Number(String),
    String(String),
    Null,
    Bool(bool),
}

impl Node {
    fn get(&self, key: &str) -> Option<&Node> {
        match &self.value {
            Value::Object(members) => members.iter().find(|(k, _, _)| k == key).map(|(_, _, node)| node),
            _ => None,
        }
    }

    fn members(&self) -> &[(String, usize, Node)] {
        match &self.value {
            Value::Object(members) => members,
            _ => &[],
        }
    }

    fn text(&self) -> Option<&str> {
        match &self.value {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    /// Every node of the tree, this one first.
    fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Node)) {
        f(self);
        match &self.value {
            Value::Object(members) => members.iter().for_each(|(_, _, node)| node.walk(f)),
            Value::Array(items) => items.iter().for_each(|node| node.walk(f)),
            _ => {}
        }
    }

    /// Every node of the tree that is the project's own, this one first: not into the values
    /// other programs wrote that the project keeps as they were ([`FOREIGN`]).
    fn walk_own<'a>(&'a self, f: &mut impl FnMut(&'a Node)) {
        f(self);
        match &self.value {
            Value::Object(members) => members.iter().filter(|(key, _, _)| !FOREIGN.contains(&key.as_str())).for_each(|(_, _, node)| node.walk_own(f)),
            Value::Array(items) => items.iter().for_each(|node| node.walk_own(f)),
            _ => {}
        }
    }
}

/// Reads JSON that `serde_json` accepted into [`Node`]s.
struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    line: usize,
}

impl Reader<'_> {
    /// The tree of a text, or the line where the reader stopped.
    fn read(text: &[u8]) -> Result<Node, usize> {
        let mut r = Reader { text, at: 0, line: 1 };
        r.value().ok_or(r.line)
    }

    fn space(&mut self) {
        while let Some(&b) = self.text.get(self.at) {
            match b {
                b'\n' => self.line += 1,
                b' ' | b'\t' | b'\r' => {}
                _ => break,
            }
            self.at += 1;
        }
    }

    fn value(&mut self) -> Option<Node> {
        self.space();
        let line = self.line;
        let value = match *self.text.get(self.at)? {
            b'{' => {
                self.at += 1;
                let mut members = Vec::new();
                loop {
                    self.space();
                    match *self.text.get(self.at)? {
                        b'}' => break,
                        b',' => self.at += 1,
                        _ => {
                            let key_line = self.line;
                            let key = self.string()?;
                            self.space();
                            self.at += 1; // the colon
                            members.push((key, key_line, self.value()?));
                        }
                    }
                }
                self.at += 1;
                Value::Object(members)
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.space();
                    match *self.text.get(self.at)? {
                        b']' => break,
                        b',' => self.at += 1,
                        _ => items.push(self.value()?),
                    }
                }
                self.at += 1;
                Value::Array(items)
            }
            b'"' => Value::String(self.string()?),
            b'-' | b'0'..=b'9' => {
                let start = self.at;
                while self.text.get(self.at).is_some_and(|b| b.is_ascii_digit() || b"+-.eE".contains(b)) {
                    self.at += 1;
                }
                Value::Number(String::from_utf8_lossy(&self.text[start..self.at]).into_owned())
            }
            _ => {
                let start = self.at;
                while self.text.get(self.at).is_some_and(u8::is_ascii_alphabetic) {
                    self.at += 1;
                }
                match &self.text[start..self.at] {
                    b"null" => Value::Null,
                    word => Value::Bool(word == b"true"),
                }
            }
        };
        Some(Node { line, value })
    }

    /// The string at the quote here, unescaped.
    fn string(&mut self) -> Option<String> {
        let start = self.at;
        self.at += 1;
        let mut escaped = false;
        loop {
            let b = *self.text.get(self.at)?;
            self.at += 1;
            match b {
                b'\\' if !escaped => escaped = true,
                b'"' if !escaped => break,
                _ => escaped = false,
            }
        }
        serde_json::from_slice(&self.text[start..self.at]).ok()
    }
}

/// The ID a number written in a file holds: a whole number of a client and a counter
/// (none: it is no such number).
fn id_of(number: &str) -> Option<u64> {
    number.parse::<u64>().ok().filter(|id| keyed(*id))
}

/// Whether a file is read by the check: the JSON files of the project, not its embedded files.
pub fn checked(name: &str) -> bool {
    name == INDEX || name.ends_with(".json") && (name.starts_with("pages/") || name.starts_with("data/") || library::is_file(name) || super::snapshots::is_list(name))
}

/// Copies of the project as it was (baselines, the pages of revisions, the lists of the snapshots
/// of a folder): they repeat the IDs of the objects and name objects gone since.
fn snapshot(name: &str) -> bool {
    name.starts_with("data/baselines/") || name == "data/revisions.json" || name.starts_with(&format!("{}/", super::snapshots::DIR))
}

/// The finding of a file that does not parse: git left both sides of a merge conflict in it, or
/// it is no JSON (none: it parses). `name` is the name the finding gives the file.
pub fn parse_problem(name: &str, content: &[u8]) -> Option<Finding> {
    if let Some(line) = conflict_line(content) {
        return Some(Finding { file: name.to_string(), line, problem: Problem::Parse, message: tr("Holds both sides of a merge conflict of git").to_string() });
    }
    // Saved by an editor of Windows with a byte order mark, or as UTF-16.
    if content.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Some(Finding { file: name.to_string(), line: 1, problem: Problem::Parse, message: tr("Starts with a byte order mark: save the file as UTF-8 without one").to_string() });
    }
    if content.starts_with(&[0xFF, 0xFE]) || content.starts_with(&[0xFE, 0xFF]) {
        return Some(Finding { file: name.to_string(), line: 1, problem: Problem::Parse, message: tr("Is UTF-16: save the file as UTF-8").to_string() });
    }
    // Not UTF-8 (a file saved in a code page): at the line of the first byte that is not.
    if let Err(e) = std::str::from_utf8(content) {
        let line = content[..e.valid_up_to()].iter().filter(|b| **b == b'\n').count() + 1;
        return Some(Finding { file: name.to_string(), line, problem: Problem::Parse, message: tr_fmt!("Does not parse as JSON: {}", e) });
    }
    // Into values, which checks the escapes of the texts too (a lone `\ud800`).
    let e = serde_json::from_slice::<serde_json::Value>(content).err()?;
    Some(Finding { file: name.to_string(), line: e.line().max(1), problem: Problem::Parse, message: tr_fmt!("Does not parse as JSON: {}", one_line(&e.to_string())) })
}

/// A text of a file or an error on one line, its control characters, line and paragraph
/// separators and the marks of the direction of text escaped: a finding stays one line of
/// `file:line: message (kind)` and reads as written.
pub fn one_line(text: &str) -> String {
    let escaped = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    text.chars().flat_map(|c| if escaped(c) { c.escape_default().collect::<Vec<_>>() } else { vec![c] }).collect()
}

/// A text of a file as a finding shows it: quoted, its quotes and control characters escaped.
fn quoted(text: &str) -> String {
    format!("{text:?}")
}

/// The error of a project that does not open without the position serde gives: it is one in
/// the project joined from the files, not in a file.
fn without_position(e: &str) -> String {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let cut = e.rfind(" at line ").filter(|&at| e[at + " at line ".len()..].split_once(" column ").is_some_and(|(line, column)| digits(line) && digits(column)));
    one_line(cut.map_or(e, |at| &e[..at]))
}

/// The findings of the files of a split project or project folder, named as [`Files`] names
/// them (the index is [`INDEX`]), sorted by file and line. `open` reads the project of the
/// files, for the IDs used twice: it is called only when every file parses, and its error is a
/// finding of the index; it gives none when the caller names why the project cannot be read
/// (a manifest that does not parse). A reference into a file that does not parse is not
/// followed: that file may well hold what it names.
pub fn check(files: &Files, open: impl FnOnce() -> Option<Result<Project, String>>) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut trees: BTreeMap<&str, Node> = BTreeMap::new();
    let mut failed = BTreeSet::new();
    for (name, content) in files.iter().filter(|(name, _)| checked(name)) {
        if let Some(finding) = parse_problem(name, content) {
            out.push(finding);
            failed.insert(name.as_str());
            continue;
        }
        // The library items have IDs of their own (UUIDs): only parsed.
        if library::is_file(name) {
            continue;
        }
        match Reader::read(content) {
            Ok(tree) => {
                trees.insert(name.as_str(), tree);
            }
            Err(line) => {
                out.push(Finding { file: name.clone(), line, problem: Problem::Parse, message: tr("Cannot be read at this line").to_string() });
                failed.insert(name.as_str());
                continue;
            }
        }
        // JSON, but not of the form the reader takes: named here at its line, not at the index.
        if let Some(e) = form_error(name, content) {
            out.push(Finding { file: name.clone(), line: e.line().max(1), problem: Problem::Parse, message: tr_fmt!("Not of the form the reader takes: {}", one_line(&e.to_string())) });
            failed.insert(name.as_str());
            trees.remove(name.as_str());
        }
    }
    let mut check = Check { files, trees: &trees, failed: &failed, out };
    check.keys();
    check.places();
    let texts = check.ids();
    check.references();
    check.snapshots();
    let opened = if failed.is_empty() { open() } else { None };
    // A text where a number ID belongs keeps the project from opening; a project that opens took
    // its texts as the IDs of kinds that have texts (harness nodes, device descriptions, codes).
    if !matches!(opened, Some(Ok(_))) {
        check.out.extend(texts);
    }
    match opened {
        Some(Ok(prj)) => check.duplicates(&prj),
        // A problem named already keeps the project from opening as well: not named twice.
        Some(Err(e)) if !check.out.iter().any(|f| matches!(f.problem, Problem::Parse | Problem::MalformedId | Problem::MissingObject | Problem::DuplicateId)) => {
            check.push(INDEX, 1, Problem::Parse, tr_fmt!("The project does not open: {}", without_position(&e)))
        }
        _ => {}
    }
    let mut out = check.out;
    out.sort();
    out.dedup();
    out
}

struct Check<'a> {
    files: &'a Files,
    trees: &'a BTreeMap<&'a str, Node>,
    /// The checked files that do not parse.
    failed: &'a BTreeSet<&'a str>,
    out: Vec<Finding>,
}

impl Check<'_> {
    fn push(&mut self, file: &str, line: usize, problem: Problem, message: String) {
        self.out.push(Finding { file: file.to_string(), line, problem, message });
    }

    /// The records of revisions (and baselines of older layouts) that name a snapshot
    /// (`storage::snapshots`) instead of holding their pages or project, whose list the files do not have.
    fn snapshots(&mut self) {
        let mut missing = Vec::new();
        for (&name, tree) in self.trees.iter() {
            // Revisions name the snapshots of their pages and projects, baselines of older layouts those of their projects.
            let held: &[(&str, &str)] = match name {
                "data/revisions.json" => &[("snapshot", "pages"), ("project_snapshot", "project")],
                _ if name.starts_with("data/baselines") => &[("snapshot", "project")],
                _ => continue,
            };
            let mut named = |record: &Node| {
                for (key, field) in held {
                    let Some(id) = record.get(key).and_then(Node::text) else { continue };
                    if record.get(field).is_none() && !self.files.contains_key(&super::snapshots::list_path(id)) {
                        missing.push((name, node_line(record, key), id.to_string()));
                    }
                }
            };
            match &tree.value {
                Value::Array(records) => records.iter().for_each(&mut named),
                _ => named(tree),
            }
        }
        for (name, line, id) in missing {
            self.push(name, line, Problem::MissingObject, tr_fmt!("Names snapshot {}, which the files do not have", id));
        }
    }

    /// An ID written as something else than a number (a text, `true`).
    fn malformed(&mut self, name: &str, node: &Node) {
        self.out.push(malformed_id(name, node));
    }

    /// Keys written twice in an object: the reader of the project keeps one of them (a record of
    /// a map or a group file, a `duplicate_id`) or refuses the file (`parse`).
    fn keys(&mut self) {
        let mut found = Vec::new();
        for (&name, tree) in self.trees {
            let records = name.strip_prefix("data/").and_then(|rest| RULES.iter().find(|(field, _)| rest.strip_prefix(field).is_some_and(|end| end.starts_with('/')))).is_some_and(|(_, rule)| matches!(rule, Rule::Map | Rule::Group));
            tree.walk_own(&mut |node| {
                let mut seen = BTreeSet::new();
                for (key, line, _) in node.members() {
                    if !seen.insert(key.as_str()) {
                        let problem = if records && std::ptr::eq(node, tree) { Problem::DuplicateId } else { Problem::Parse };
                        found.push((name, *line, problem, quoted(key)));
                    }
                }
            });
        }
        for (name, line, problem, key) in found {
            self.push(name, line, problem, tr_fmt!("The key {} is written more than once", key));
        }
    }

    /// Records in the file their key or ID names.
    fn places(&mut self) {
        for (&name, tree) in self.trees {
            if let Some(stem) = page_stem(name) {
                self.page(name, stem, tree);
                continue;
            }
            let Some(rest) = name.strip_prefix("data/") else { continue };
            let Some((field, rule)) = RULES.iter().find(|(field, _)| rest.strip_prefix(field).is_some_and(|end| end.starts_with('/'))) else { continue };
            let folder = format!("data/{field}");
            if name == format!("{folder}/{ORDER}.json") {
                continue;
            }
            match rule {
                Rule::Group => self.group(name, &folder, tree),
                Rule::Map => {
                    for (key, line, _) in tree.members() {
                        let expected = record_path(&folder, &file_stem(key), true);
                        if expected != name {
                            self.push(name, *line, Problem::WrongFile, tr_fmt!("The record {} belongs in {}", quoted(key), quoted(&expected)));
                        }
                    }
                }
                Rule::List(key) => {
                    let Some(node) = tree.get(key) else { continue };
                    let (shown, stem) = match &node.value {
                        Value::String(text) => (quoted(text), file_stem(text)),
                        Value::Number(number) if number.bytes().all(|b| b.is_ascii_digit()) => (number.clone(), number.clone()),
                        _ => continue,
                    };
                    let expected = list_path(&folder, &stem, true);
                    if expected != name {
                        self.push(name, node.line, Problem::WrongFile, tr_fmt!("The record {} belongs in {}", shown, quoted(&expected)));
                    }
                }
                Rule::Numbered(key) => {
                    let Some(node) = tree.get(key) else { continue };
                    // A number that is no whole number names no file: the reader refuses it.
                    let Some(number) = number(node).filter(|n| n.bytes().all(|b| b.is_ascii_digit())) else { continue };
                    let expected = record_path(&folder, number, false);
                    if expected != name {
                        self.push(name, node.line, Problem::WrongFile, tr_fmt!("The record {} belongs in {}", number, quoted(&expected)));
                    }
                }
                // The part files of a layout before 6 are named by a hash of their number.
                Rule::Part if !old_part_file(name) => {
                    let Some(node) = tree.get(PART_KEY) else { continue };
                    let Some(number) = node.text() else { continue };
                    let expected = list_path(PARTS, &part_file::stem(number), true);
                    if expected != name {
                        self.push(name, node.line, Problem::WrongFile, tr_fmt!("The part {} belongs in {}", quoted(number), quoted(&expected)));
                    }
                }
                _ => {}
            }
        }
    }

    /// A page file holds the page its name names; the page and its items have IDs that are
    /// numbers (a number that is no ID is named by `ids`).
    fn page(&mut self, name: &str, stem: &str, tree: &Node) {
        let Some(node) = tree.get("id") else {
            self.push(name, tree.line, Problem::MalformedId, tr("The page has no ID").to_string());
            return;
        };
        if number(node).is_none() {
            self.malformed(name, node);
        }
        let Some(id) = number(node).and_then(id_of) else { return };
        if stem != id.to_string() {
            self.push(name, node.line, Problem::WrongFile, tr_fmt!("The page {} belongs in {}", id, quoted(&format!("{PAGES}/{id}.json"))));
        }
    }

    /// The records of a group file are keyed by their IDs, in the file of their range.
    fn group(&mut self, name: &str, folder: &str, tree: &Node) {
        // A record file of a layout before 5 (`data/cables/<x>/<id>.json`).
        if ungrouped_file(name) {
            return;
        }
        for (key, line, record) in tree.members() {
            let Some(id) = parse_id_key(key) else {
                self.push(name, *line, Problem::MalformedId, tr_fmt!("The key {} is no ID of the form client.counter", quoted(key)));
                continue;
            };
            if let Some(written) = record.get("id").filter(|own| number(own).is_none()) {
                self.malformed(name, written);
                continue;
            }
            if let Some(own) = record.get("id").and_then(number).and_then(id_of).filter(|own| *own != id) {
                self.push(name, node_line(record, "id"), Problem::MalformedId, tr_fmt!("The record of the key {} has the ID {}", quoted(key), id_key(own)));
                continue;
            }
            let range = group_path(folder, id);
            if name != range && name != alone_path(folder, id) {
                self.push(name, *line, Problem::WrongFile, tr_fmt!("The record {} belongs in {}", quoted(key), quoted(&range)));
            }
        }
    }

    /// The IDs of the objects of the files (members `id` of objects with more): whole numbers
    /// of a client and a counter, the clients other than 0 with a file of their own. Gives the
    /// IDs written as texts of numbers, which [`check`] names unless the project opens.
    fn ids(&mut self) -> Vec<Finding> {
        let mut clients: BTreeMap<u16, (String, usize, usize)> = BTreeMap::new();
        let mut malformed = Vec::new();
        let mut texts = Vec::new();
        for (&name, tree) in self.trees.iter().filter(|(name, _)| own_ids(name)) {
            owners(name, tree, &mut |node| {
                let Some(id) = node.get("id") else { return };
                // Some objects have IDs that are texts (checks, harness parts, rules): only a text
                // of a number is one written as a text.
                let Some(written) = number(id) else {
                    if id.text().is_some_and(|text| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) || parse_id_key(text).is_some()) {
                        texts.push((name, id));
                    }
                    return;
                };
                match id_of(written) {
                    Some(id) => clients.entry(objectid::client_of(id)).or_insert_with(|| (name.to_string(), node_line(node, "id"), 0)).2 += 1,
                    None => malformed.push((name, id.line, written)),
                }
            });
        }
        for (name, line, written) in malformed {
            self.push(name, line, Problem::MalformedId, tr_fmt!("{} is no ID: an ID is a whole number of a client and a counter", written));
        }
        let texts: Vec<Finding> = texts.into_iter().map(|(name, id)| malformed_id(name, id)).collect();
        // The clients may also be listed whole in `data/clients.json`, which the reader then takes
        // instead of the folder; one that does not parse names none of them missing.
        if self.failed.contains(CLIENTS_FILE) {
            return texts;
        }
        let mut listed = BTreeSet::new();
        if let Some(tree) = self.trees.get(CLIENTS_FILE) {
            at_path(tree, &[], &mut |client| listed.extend(client.get("number").and_then(number).and_then(|n| n.parse::<u16>().ok())));
        }
        let without_file = |client: u16| Some(record_path("data/clients", &client.to_string(), false)).filter(|file| client != 0 && !listed.contains(&client) && !self.files.contains_key(file));
        let mut found = Vec::new();
        for (&client, (name, line, count)) in &clients {
            if let Some(file) = without_file(client) {
                found.push((name.clone(), *line, tr_fmt!("An ID of client {}, which has no file {} ({} IDs of this client in the files)", client, quoted(&file), count)));
            }
        }
        // The client a group file is named after, when no ID of the files is one of it.
        // Only a file of a range or of one record (`3.0-15.json`, `3.5.json`): not the order nor a
        // record file of a layout before 5 (`data/cables/1/17.json`).
        for &name in self.trees.keys().filter(|name| group_kind(name).is_some() && name.matches('/').count() == 2) {
            let stem = name.rsplit('/').next().and_then(|file| file.strip_suffix(".json"));
            let client = stem.and_then(|stem| stem.split_once('.')).and_then(|(client, _)| client.parse::<u16>().ok());
            if let Some((client, file)) = client.filter(|client| !clients.contains_key(client)).and_then(|client| without_file(client).map(|file| (client, file))) {
                found.push((name.to_string(), 1, tr_fmt!("The file is named after client {}, which has no file {}", client, quoted(&file))));
            }
        }
        for (name, line, message) in found {
            self.push(&name, line, Problem::ClientWithoutFile, message);
        }
        texts
    }

    /// The IDs of the objects at `path` in a file; none when the file does not parse.
    fn targets(&self, file: &str, path: &[&str]) -> Option<BTreeSet<u64>> {
        if self.failed.contains(file) {
            return None;
        }
        let mut ids = BTreeSet::new();
        if let Some(tree) = self.trees.get(file) {
            at_path(tree, path, &mut |node| ids.extend(node.get("id").and_then(number).and_then(id_of)));
        }
        Some(ids)
    }

    /// References to objects the files do not have, and IDs written there as something else
    /// than a number. A reference into a file that does not parse is not followed.
    fn references(&mut self) {
        let sections = self.targets(INDEX, &["project", "sections"]);
        let rows = self.targets(STRUCTURES, &["segments"]);
        let enclosures = self.targets(LAYOUT_FILE, &["enclosures"]);
        let items = self.targets(LAYOUT_FILE, &["enclosures", "items"]);
        let levels = self.targets(LAYOUT_FILE, &["buildings", "levels"]);
        let mut missing: Vec<(&str, usize, u64, &str)> = Vec::new();
        let mut malformed: Vec<(&str, &Node)> = Vec::new();
        for (&name, tree) in self.trees.iter().filter(|(name, _)| !snapshot(name)) {
            let mut refer = |path: &[&str], key: &str, known: &Option<BTreeSet<u64>>, what: &'static str| {
                at_path(tree, path, &mut |node| {
                    let Some(value) = node.get(key) else { return };
                    malformed.extend(not_numbers(value).into_iter().map(|bad| (name, bad)));
                    let Some(known) = known else { return };
                    for (line, id) in numbers(value) {
                        if id != 0 && !known.contains(&id) {
                            missing.push((name, line, id, what));
                        }
                    }
                });
            };
            if page_stem(name).is_some() {
                refer(&[], "section", &sections, SECTION);
                // The pages of an enclosure and the installation plan of a building level.
                for kind in ["Mounting", "Drilling", "Model"] {
                    refer(&["kind"], kind, &enclosures, ENCLOSURE);
                }
                refer(&["kind"], "InstallationPlan", &levels, LEVEL);
            } else if name == INDEX {
                refer(&["project", "sections"], "parent", &sections, SECTION);
                refer(&["project", "names"], "structure", &rows, ROW);
            } else if name == LAYOUT_FILE {
                refer(&["enclosures", "items"], "mounted_on", &items, ITEM);
                refer(&["enclosures"], "bayed_to", &enclosures, ENCLOSURE);
                refer(&["enclosures"], "room", &enclosures, ENCLOSURE);
                refer(&["enclosures"], "level", &levels, LEVEL);
            }
            // The structure identifiers of pages, report blocks and pre-planning name their rows.
            let Some(rows) = &rows else { continue };
            // They are the values of the aspects (`function`, `location`, ...), `{"id": <row>}`.
            if page_stem(name).is_some() || name == "data/report_blocks.json" || name == "data/preplanning.json" {
                tree.walk(&mut |node| {
                    for (_, _, value) in node.members().iter().filter(|(key, _, _)| ASPECTS.contains(&key.as_str())) {
                        if let (Some(written), 1) = (value.get("id"), value.members().len()) {
                            malformed.extend(not_numbers(written).into_iter().map(|bad| (name, bad)));
                        }
                        if let (Some(id), 1) = (value.get("id").and_then(number).and_then(id_of), value.members().len()) {
                            if id != 0 && !rows.contains(&id) {
                                missing.push((name, node_line(value, "id"), id, ROW));
                            }
                        }
                    }
                });
            }
        }
        for (name, node) in malformed {
            self.malformed(name, node);
        }
        for (name, line, id, what) in missing {
            self.push(name, line, Problem::MissingObject, tr_args(what, &[&id]));
        }
        self.files_named();
    }

    /// Files named by the index and the orders of the records, and the page of a graphics file.
    fn files_named(&mut self) {
        let mut missing: Vec<(String, usize, String)> = Vec::new();
        if let Some(order) = self.trees.get(INDEX).and_then(|tree| tree.get(PAGES)) {
            for item in items(order) {
                let file = item.text().map(|stem| format!("{PAGES}/{stem}.json"));
                if let Some(file) = file.filter(|file| !self.files.contains_key(file)) {
                    missing.push((INDEX.to_string(), item.line, quoted(&file)));
                }
            }
        }
        for (field, rule) in RULES {
            let folder = format!("data/{field}/");
            let file = format!("{folder}{ORDER}.json");
            let Some(order) = self.trees.get(file.as_str()) else { continue };
            // The records of a file that does not parse are unknown.
            if self.failed.iter().any(|name| name.starts_with(&folder)) {
                continue;
            }
            let held: BTreeSet<&str> = self.trees.iter().filter(|(name, _)| name.starts_with(&folder) && **name != file).flat_map(|(_, tree)| tree.members().iter().map(|(key, _, _)| key.as_str())).collect();
            // The IDs the group files hold, those of the record files of a layout before 5 too:
            // an order of that layout names them as plain numbers, as the reader takes them.
            let mut held_ids: BTreeSet<u64> = held.iter().filter_map(|key| parse_id_key(key)).collect();
            for (name, tree) in self.trees.iter().filter(|(name, _)| name.starts_with(&folder) && ungrouped_file(name)) {
                held_ids.extend(tree.get("id").and_then(number).and_then(|n| n.parse::<u64>().ok()));
                held_ids.extend(name.rsplit('/').next().and_then(|f| f.strip_suffix(".json")).and_then(|stem| stem.parse::<u64>().ok()));
            }
            for item in items(order) {
                let Some(stem) = item.text() else { continue };
                let known = |stem: &str| held.contains(stem) || parse_id_key(stem).or_else(|| stem.parse().ok()).is_some_and(|id| held_ids.contains(&id));
                let wanted = match rule {
                    Rule::Group => (!known(stem)).then(|| quoted(stem)),
                    Rule::List(_) | Rule::Part => Some(list_path(&folder[..folder.len() - 1], stem, true)).filter(|path| !self.files.contains_key(path)).map(|path| quoted(&path)),
                    _ => None,
                };
                if let Some(wanted) = wanted {
                    missing.push((file.clone(), item.line, wanted));
                }
            }
        }
        for name in self.files.keys().filter(|name| name.ends_with(graphics::EXT)) {
            if let Some(page) = graphics::page_file(name).filter(|page| !self.files.contains_key(page)) {
                missing.push((name.clone(), 1, quoted(&page)));
            }
        }
        for (name, line, wanted) in missing {
            self.push(&name, line, Problem::MissingObject, tr_fmt!("Names {}, which the files do not have", wanted));
        }
    }

    /// The IDs the project holds more than once, at the lines of the files that give them (not
    /// in the properties, whose `id`s are numbers of their own).
    fn duplicates(&mut self, prj: &Project) {
        let mut count: BTreeMap<u64, usize> = BTreeMap::new();
        for id in prj.object_ids() {
            *count.entry(id).or_default() += 1;
        }
        let twice: BTreeSet<u64> = count.into_iter().filter(|(_, n)| *n > 1).map(|(id, _)| id).collect();
        if twice.is_empty() {
            return;
        }
        let mut places: BTreeMap<u64, Vec<(&str, usize)>> = BTreeMap::new();
        for (&name, tree) in self.trees.iter().filter(|(name, _)| !snapshot(name) && own_ids(name)) {
            owners(name, tree, &mut |node| {
                let Some(id) = node.get("id").and_then(number).and_then(id_of) else { return };
                if twice.contains(&id) {
                    places.entry(id).or_default().push((name, node_line(node, "id")));
                }
            });
        }
        for id in twice {
            let message = tr_fmt!("The ID {} ({}) is used more than once", id, id_key(id));
            match places.remove(&id) {
                Some(found) => found.into_iter().for_each(|(name, line)| self.push(name, line, Problem::DuplicateId, message.clone())),
                None => self.push(INDEX, 1, Problem::DuplicateId, message),
            }
        }
    }
}

const STRUCTURES: &str = "data/structures.json";
const LAYOUT_FILE: &str = "data/layout.json";
/// The properties: their `id`s and those of the bindings of formats are property numbers.
const PROPERTY_DB: &str = "data/property_db.json";
/// Members whose values other programs wrote, kept as they were read: not checked as the
/// project's own objects.
const FOREIGN: [&str; 2] = ["import_sources", "source_data"];
/// The clients listed whole, instead of a file each in `data/clients/`.
const CLIENTS_FILE: &str = "data/clients.json";
/// The members of a page, a structure box, a report block or a pre-planning segment that name a
/// structure identifier row.
const ASPECTS: [&str; 6] = ["assignment", "function", "installation", "location", "other", "product"];
/// The lists of a page whose items have IDs that are numbers.
const PAGE_ITEMS: [&str; 7] = ["symbols", "wires", "texts", "shapes", "dimensions", "images", "ref_drawings"];
// What a reference names that the files lack.
const SECTION: &str = tr_const!("Names section {}, which the files do not have");
const ENCLOSURE: &str = tr_const!("Names enclosure {}, which the files do not have");
const ITEM: &str = tr_const!("Names panel item {}, which the files do not have");
const LEVEL: &str = tr_const!("Names building level {}, which the files do not have");
const ROW: &str = tr_const!("Names structure identifier row {}, which the files do not have");

/// The finding of an ID written as something else than a number (a text, `true`).
fn malformed_id(name: &str, node: &Node) -> Finding {
    Finding { file: name.to_string(), line: node.line, problem: Problem::MalformedId, message: tr_fmt!("{} is no ID: an ID is a whole number of a client and a counter", malformed_text(node)) }
}

/// A value written where an ID belongs, as a finding shows it.
fn malformed_text(node: &Node) -> String {
    match &node.value {
        Value::String(text) => quoted(text),
        Value::Number(number) => number.clone(),
        Value::Null => "null".into(),
        Value::Object(_) => "{}".into(),
        Value::Array(_) => "[]".into(),
        Value::Bool(value) => value.to_string(),
    }
}

/// The graphics file of a page (`pages/12.graphics.json`).
fn graphics_file(name: &str) -> bool {
    name.starts_with("pages/") && name.ends_with(graphics::EXT)
}

/// The objects of a file with an ID of their own: those with `id` and more members (an object
/// with nothing but an ID names another one, a structure row), and every item of the lists of
/// a page, which leaves out what is at its default (a text at the origin without text).
fn owners<'a>(name: &str, tree: &'a Node, f: &mut impl FnMut(&'a Node)) {
    tree.walk_own(&mut |node| {
        if node.get("id").is_some() && node.members().len() > 1 {
            f(node);
        }
    });
    if page_stem(name).is_some() || graphics_file(name) {
        for item in PAGE_ITEMS.iter().flat_map(|key| tree.get(key).map(items).unwrap_or_default()) {
            if item.get("id").is_some() && item.members().len() == 1 {
                f(item);
            }
        }
    }
}

/// The stem of a page file (`pages/12.json`: `12`), also of one in a subfolder the reader takes
/// as well (`pages/old/12.json`: `old/12`); none for another file.
fn page_stem(name: &str) -> Option<&str> {
    let stem = name.strip_prefix("pages/")?.strip_suffix(".json")?;
    (stem.matches('/').count() <= 1 && !name.ends_with(graphics::EXT)).then_some(stem)
}

/// Whether the IDs of a file are the project's own: not the properties (their `id`s are property
/// numbers) nor the records importers keep in the form of their source.
fn own_ids(name: &str) -> bool {
    name != PROPERTY_DB && !name.starts_with("data/import_sources/") && name != "data/import_sources.json"
}

/// The error of a file that is JSON but not of the form the reader of the project takes: the
/// index, the orders (lists of file stems or keys) and the record files of maps and groups and
/// the pages (objects).
fn form_error(name: &str, content: &[u8]) -> Option<serde_json::Error> {
    if name == INDEX {
        return serde_json::from_slice::<Index>(content).err();
    }
    if page_stem(name).is_some() || graphics_file(name) {
        return serde_json::from_slice::<Fields>(content).err();
    }
    if super::snapshots::is_list(name) {
        return serde_json::from_slice::<BTreeMap<String, String>>(content).err();
    }
    let rest = name.strip_prefix("data/")?;
    let (field, rule) = RULES.iter().find(|(field, _)| rest.strip_prefix(field).is_some_and(|end| end.starts_with('/')))?;
    if name == format!("data/{field}/{ORDER}.json") {
        return serde_json::from_slice::<Vec<String>>(content).err();
    }
    match rule {
        Rule::Map => serde_json::from_slice::<Fields>(content).err(),
        Rule::Group if !ungrouped_file(name) => serde_json::from_slice::<Fields>(content).err(),
        _ => serde_json::from_slice::<Raw>(content).err(),
    }
}

/// The number a node holds, as written.
fn number(node: &Node) -> Option<&str> {
    match &node.value {
        Value::Number(number) => Some(number),
        _ => None,
    }
}

/// The IDs a node holds, alone or in a list, each with its line.
fn numbers(node: &Node) -> Vec<(usize, u64)> {
    let one = |node: &Node| number(node).and_then(id_of).map(|id| (node.line, id));
    match &node.value {
        Value::Array(list) => list.iter().filter_map(one).collect(),
        _ => one(node).into_iter().collect(),
    }
}

/// The values written where IDs belong that are no numbers (a text, `true`), alone or in a
/// list; `null` is no ID given.
fn not_numbers(node: &Node) -> Vec<&Node> {
    let bad = |node: &&Node| matches!(node.value, Value::String(_) | Value::Bool(_));
    match &node.value {
        Value::Array(list) => list.iter().filter(bad).collect(),
        _ => Some(node).filter(bad).into_iter().collect(),
    }
}

/// The items of a list (none for another value).
fn items(node: &Node) -> &[Node] {
    match &node.value {
        Value::Array(list) => list,
        _ => &[],
    }
}

/// The line of the member `key` of an object.
fn node_line(node: &Node, key: &str) -> usize {
    node.members().iter().find(|(k, _, _)| k == key).map_or(node.line, |(_, line, _)| *line)
}

/// Calls `f` with the objects at `path` (keys; the items of a list on the way are each taken).
fn at_path<'a>(node: &'a Node, path: &[&str], f: &mut impl FnMut(&'a Node)) {
    match (&node.value, path) {
        (Value::Array(list), _) => list.iter().for_each(|item| at_path(item, path, f)),
        (_, []) => f(node),
        (_, [key, rest @ ..]) => {
            if let Some(next) = node.get(key) {
                at_path(next, rest, f);
            }
        }
    }
}

#[cfg(test)]
mod tests;
