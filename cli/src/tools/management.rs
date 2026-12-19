//! Project management tools: project database, batch changes of project properties,
//! subprojects, model options, archives, version conversion, verification and reorganisation.

use super::{optional, param, Args, Kind, Tool};
use crate::session::{Session, Upgrade};
use openecraft_core::archive::{self, ArchiveOptions, ARCHIVE_EXT};
use openecraft_core::project_copy;
use openecraft_core::projects::{self, Batch, Database, Entry};
use openecraft_core::storage::{merge, INDEX_EXT};
use openecraft_core::store::{layout, is_split_index, FolderStore, ProjectFolder, ProjectFolderStore};
use openecraft_core::{subproject, transfer};
use openecraft_core::working_copy;
use openecraft_i18n::{tr, tr_const, tr_fmt};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use openecraft_api::builtin::management::{page_list};

pub static TOOLS: &[Tool] = &[
    Tool {
        name: "index_projects",
        help: tr_const!("Reads the project files and archives of a folder (and its subfolders) into the project database"),
        params: &[
            param("folder", Kind::Str, tr_const!("Folder with project files")),
            optional("database", Kind::Str, tr_const!("Project database file (JSON) to update")),
            optional("verify", Kind::Bool, tr_const!("Also verify each project (slower)")),
        ],
        needs_project: false,
        run: index_projects,
    },
    Tool {
        name: "search_projects",
        help: tr_const!("Finds projects in the project database or a folder: terms separated by ';', each key=value, key~text or plain text"),
        params: &[
            optional("query", Kind::Str, tr_const!("Search terms, e.g. company=ACME; customer~plant; conveyor")),
            optional("database", Kind::Str, tr_const!("Project database file (JSON)")),
            optional("folder", Kind::Str, tr_const!("Folder with project files (instead of a database; default: the current folder)")),
        ],
        needs_project: false,
        run: search_projects,
    },
    Tool {
        name: "batch_project_properties",
        help: tr_const!("Changes project properties in many project files at once (fields name, description, company, creator, date, revision or project properties)"),
        params: &[
            optional("files", Kind::Str, tr_const!("Project files, separated by ';'")),
            optional("folder", Kind::Str, tr_const!("All project files of a folder")),
            optional("query", Kind::Str, tr_const!("Only the projects that match these search terms")),
            optional("set", Kind::Object, tr_const!("Values to set (name: value; an empty value removes a property)")),
            optional("remove", Kind::Str, tr_const!("Properties to remove, separated by ','")),
            optional("replace", Kind::Str, tr_const!("Field or property whose value is searched ('*' for all)")),
            optional("find", Kind::Str, tr_const!("Text to replace")),
            optional("with", Kind::Str, tr_const!("Replacement text")),
            optional("rename", Kind::Object, tr_const!("Properties to rename (old name: new name)")),
            optional("dry_run", Kind::Bool, tr_const!("Only show the changes, write nothing")),
        ],
        needs_project: false,
        run: batch_project_properties,
    },
    Tool {
        name: "run_script",
        help: tr_const!("Runs the same steps on several projects one after another, unattended: opens each project, runs the steps on it and writes it back, with a result and a log for each project. A failed project stops the run unless on_error is continue; the command line then ends with a non-zero exit status"),
        params: &[
            optional("steps", Kind::List, tr_const!("The commands in their order, tools such as check, export and save_project too: [{\"command\": \"set_project_info\", \"args\": {\"company\": \"ACME\"}}, …]; {project} in a value is the file name of the project without its extension")),
            optional("script", Kind::Str, tr_const!("Script file with the steps as JSON: a list of steps or an object with steps")),
            optional("files", Kind::Str, tr_const!("Project files, separated by ';'")),
            optional("folder", Kind::Str, tr_const!("All project files of a folder")),
            optional("on_error", Kind::Str, tr_const!("What a failed project does to the run: stop (default; the projects after it are skipped) or continue")),
            optional("dry_run", Kind::Bool, tr_const!("Write no project: the changes of the steps are dropped")),
            super::project::UPGRADE,
            optional("output", Kind::Str, tr_const!("Folder for the log of each project (<project file>.log)")),
        ],
        needs_project: false,
        run: run_script,
    },
    Tool {
        name: "copy_project",
        help: tr_const!("Copies projects into a folder, the whole project or a part of it (scope); without files the open project is copied"),
        params: &[
            param("folder", Kind::Str, tr_const!("Folder the copies go into")),
            optional("files", Kind::Str, tr_const!("Project files, project folders, split projects or archives to copy, separated by ';'")),
            optional("scope", Kind::Str, tr_const!("What the copy holds: full (default), without_reports, header (header data only) or interactive (header data and interactive pages)")),
            optional("name", Kind::Str, tr_const!("Name of the copy and its file (one project only), without the characters file systems refuse")),
        ],
        needs_project: false,
        run: copy_project,
    },
    Tool {
        name: "archive_project",
        help: tr_const!("Writes the project into an archive (.oecz: project, manifest, embedded files, optionally a PDF)"),
        params: &[
            param("path", Kind::Str, tr_const!("Archive file (.oecz)")),
            optional("comment", Kind::Str, tr_const!("Comment stored in the archive")),
            optional("pdf", Kind::Bool, tr_const!("Add a PDF of all pages")),
            optional("compact", Kind::Bool, tr_const!("Leave out checkpoints, release projects and wiring marks")),
        ],
        needs_project: true,
        run: archive_project,
    },
    Tool {
        name: "archive_info",
        help: tr_const!("Shows the manifest of a project archive"),
        params: &[param("path", Kind::Str, tr_const!("Archive file (.oecz)"))],
        needs_project: false,
        run: archive_info,
    },
    Tool {
        name: "convert_project",
        help: tr_const!("Converts a project to the current file format, or to another way of storing it: project file, split project (a folder for version control) or archive"),
        params: &[
            param("path", Kind::Str, tr_const!("Project file (.oec), project folder (.oecproj), index of a split project (.oecp) or archive (.oecz)")),
            optional("output", Kind::Str, tr_const!("Project file to write (default: the file itself; archives: next to it as .oec)")),
            optional("format", Kind::Str, tr_const!("What to write: oec (project file), oecproj (project folder in a folder of its own), oecp (split project in a folder of its own) or oecz (archive); default: by the extension of the output")),
        ],
        needs_project: false,
        run: convert_project,
    },
    Tool {
        name: "reorganize_project",
        help: tr_const!("Rewrites every file of a project folder in the current layout after keeping a copy of the folder beside it, removes the files of pages and records the project no longer has, and checks the project data"),
        params: &[optional("path", Kind::Str, tr_const!("Manifest of the project folder (.oecproj; default: the open project)"))],
        needs_project: false,
        run: reorganize_project,
    },
    Tool {
        name: "merge_project_file",
        help: tr_const!("Merges two versions of a file of a split project record by record (the merge driver of git): the result replaces the file of this side; where both sides differ its values stay and the command fails"),
        params: &[
            param("base", Kind::Str, tr_const!("File of the common ancestor (%O of git)")),
            param("ours", Kind::Str, tr_const!("File of this side, replaced by the result (%A of git)")),
            param("theirs", Kind::Str, tr_const!("File of the other side (%B of git)")),
            param("name", Kind::Str, tr_const!("Path of the file in the project (%P of git): its name says how it is merged")),
        ],
        needs_project: false,
        run: merge_project_file,
    },
    Tool {
        name: "resolve_client_clash",
        help: tr_const!("Before a merge of a project folder or split project in git, after git fetch or after a pull that stopped on the client file and was aborted: when the other side took the client number of this working copy too (two copies that took it before either pushed), this copy takes a new number and renumbers its objects that were not pushed (that the merge base with the revision given does not have: objects pushed only to another branch are renumbered too), with every reference to them; commit the changed files, then merge (git pull --no-rebase: a rebase replays the commits from before the renumbering)"),
        params: &[optional("theirs", Kind::Str, tr_const!("Git revision of the other side (default: the upstream branch of the current one)"))],
        needs_project: true,
        run: resolve_client_clash,
    },
    Tool {
        name: "extract_subproject",
        help: tr_const!("Takes pages out as a subproject file; they stay locked here until the subproject is inserted again"),
        params: &[
            param("name", Kind::Str, tr_const!("Subproject name")),
            param("path", Kind::Str, tr_const!("Subproject file to write (.oec)")),
            optional("pages", Kind::Str, tr_const!("Page names, separated by ','")),
            optional("structure", Kind::Str, tr_const!("Pages whose structure starts with this, e.g. =A1+CAB1")),
            optional("description", Kind::Str, tr_const!("Description")),
        ],
        needs_project: true,
        run: extract_subproject,
    },
    Tool {
        name: "insert_subproject",
        help: tr_const!("Inserts an edited subproject: its pages replace the pages taken out"),
        params: &[param("path", Kind::Str, tr_const!("Subproject file (.oec)"))],
        needs_project: true,
        run: insert_subproject,
    },
    Tool {
        name: "copy_pages_from_project",
        help: tr_const!("Copies pages of another project file into this project with new ids, drawn in this project's standard: symbols, parts, plot frames, title blocks, report schemes and layers of the same name stay this project's; only those it lacks are copied. Pages of the panel layout and of buildings chosen by structure are skipped"),
        params: &[
            param("path", Kind::Str, tr_const!("Project file to copy from")),
            optional("pages", Kind::Str, tr_const!("Page names, separated by ','")),
            optional("structure", Kind::Str, tr_const!("Pages whose structure starts with this, e.g. =A1+CAB1")),
            optional("after", Kind::Str, tr_const!("Page after which the copies are inserted (default: at the end)")),
        ],
        needs_project: true,
        run: copy_pages_from_project,
    },
];

/// Ways to store a project (`convert_project`).
const FORMATS: [&str; 4] = ["oec", INDEX_EXT, ARCHIVE_EXT, layout::EXT];

pub(crate) fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    openecraft_parts::date_from_unix(secs)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| tr_fmt!("Cannot read {}: {}", path.display(), openecraft_i18n::io_error(&e)))
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| tr_fmt!("Cannot write {}: {}", path.display(), openecraft_i18n::io_error(&e)))
}

/// Project files of a folder and its subfolders.
fn project_files(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let mut dirs = vec![folder.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|e| tr_fmt!("Cannot read {}: {}", dir.display(), openecraft_i18n::io_error(&e)))?;
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() {
                dirs.push(path);
            } else if projects::is_project_file(&path.to_string_lossy()) {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

fn scan(folder: &str, verify: Option<openecraft_core::verify::Analyse>) -> Result<Vec<Entry>, String> {
    Ok(project_files(Path::new(folder))?.iter().map(|p| Entry::load(&p.display().to_string(), verify)).collect())
}

fn index_projects(_: &mut Session, a: &Args) -> Result<Value, String> {
    let folder = a.req("folder");
    let found = scan(folder, a.flag("verify").then_some(openecraft_analysis::checked_analysis as openecraft_core::verify::Analyse))?;
    let mut db = match a.str("database") {
        Some(path) if Path::new(path).exists() => Database::from_json(&String::from_utf8_lossy(&read(Path::new(path))?))?,
        _ => Database::default(),
    };
    db.update_folder(&Path::new(folder).display().to_string(), found.clone());
    if let Some(path) = a.str("database") {
        write(Path::new(path), db.to_json().as_bytes())?;
    }
    Ok(json!({ "projects": found, "total": db.entries.len() }))
}

fn search_projects(_: &mut Session, a: &Args) -> Result<Value, String> {
    let db = match (a.str("database"), a.str("folder")) {
        (Some(path), _) => Database::from_json(&String::from_utf8_lossy(&read(Path::new(path))?))?,
        (None, folder) => {
            let folder = folder.unwrap_or(".");
            Database { folders: vec![folder.into()], entries: scan(folder, None)? }
        }
    };
    Ok(json!(db.search(a.str("query").unwrap_or_default())))
}

fn batch_project_properties(s: &mut Session, a: &Args) -> Result<Value, String> {
    let mut b = Batch::default();
    if let Some(Value::Object(set)) = a.value("set") {
        for (k, v) in set {
            let v = match v {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            b.set.insert(k.clone(), v);
        }
    }
    b.remove = a.str("remove").unwrap_or_default().split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
    if let Some(key) = a.str("replace") {
        b.replace.push((key.into(), a.str("find").unwrap_or_default().into(), a.str("with").unwrap_or_default().into()));
    }
    if let Some(Value::Object(rename)) = a.value("rename") {
        b.rename = rename.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string())).collect();
    }
    if b.is_empty() {
        return Err(tr("Nothing to change: pass set, remove, replace or rename").into());
    }
    let mut files: Vec<PathBuf> = a.str("files").unwrap_or_default().split(';').map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from).collect();
    if let Some(folder) = a.str("folder") {
        files.extend(project_files(Path::new(folder))?);
    }
    if files.is_empty() {
        return Err(tr("Pass files or a folder").into());
    }
    let (query, dry, date) = (a.str("query").unwrap_or_default(), a.flag("dry_run"), today());
    let mut out = Vec::new();
    for path in files {
        let name = path.display().to_string();
        if !query.is_empty() && !Entry::load(&name, None).matches(query) {
            continue;
        }
        match b.apply_on_disk(&name, &date, !dry, Some((openecraft_pdf::pdf::document_with, &|p: &openecraft_core::model::Project| s.plugins.reports_of(p)))) {
            Ok((changes, written)) => out.push(json!({ "file": name, "changes": changes, "written": written.is_some() })),
            Err(e) => {
                let mut item = json!({ "file": name, "error": e });
                // A file of an older format is not rewritten: say how to upgrade it here.
                let entry = Entry::load(&name, None);
                if entry.error.is_empty() && entry.format < openecraft_core::model::FORMAT {
                    item["upgrade"] = json!(if entry.archive { tr("Convert the archive with convert_project first") } else { tr("Open it with upgrade and save it, or convert it with convert_project") });
                }
                out.push(item);
            }
        }
    }
    Ok(json!(out))
}

/// A step of `run_script`: the tool or command and its parameters.
type Step = (String, Map<String, Value>);

/// The steps of `run_script` from `steps` or the file `script`, checked before any project is opened.
fn script_steps(s: &Session, a: &Args) -> Result<Vec<Step>, String> {
    // Empty values, as MCP clients send for those not given, are none.
    let steps = a.value("steps").filter(|v| !v.is_null() && v.as_array().is_none_or(|l| !l.is_empty()));
    let script = a.str("script").map(str::trim).filter(|p| !p.is_empty());
    let listed = match (steps, script) {
        (Some(steps), None) => steps.clone(),
        (None, Some(path)) => {
            let bytes = read(Path::new(path))?;
            // A script saved by Windows tools may start with a byte order mark.
            let text = String::from_utf8_lossy(&bytes);
            match serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).map_err(|e| tr_fmt!("{} is no script of steps as JSON: {}", path, e))? {
                Value::Object(mut o) => o.remove("steps").unwrap_or_default(),
                v => v,
            }
        }
        _ => return Err(tr("Pass either steps or a script").into()),
    };
    let Value::Array(list) = listed else { return Err(tr("The steps are a list: [{\"command\": …, \"args\": {…}}, …]").into()) };
    let mut out = Vec::new();
    for (i, step) in list.iter().enumerate() {
        let name = step.get("command").and_then(Value::as_str).unwrap_or_default();
        let mut args = match step.get("args") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(args)) => args.clone(),
            Some(_) => return Err(tr_fmt!("Step {}: args is an object", i)),
        };
        if name == "run_script" {
            return Err(tr_fmt!("Step {}: a script does not run run_script", i));
        }
        if name == "save_project" && a.flag("dry_run") {
            return Err(tr_fmt!("Step {}: a dry run writes no project, not with save_project either", i));
        }
        let entry = super::lookup(s, name).ok_or_else(|| openecraft_api::coded(openecraft_api::ErrorKind::NotFound, tr_fmt!("Step {}: unknown command {}", i, name)))?;
        crate::mcp::check_step(s, name, &args).map_err(|e| openecraft_api::coded(openecraft_api::kind_of(&e), tr_fmt!("Step {} ({}): {}", i, name, e)))?;
        openecraft_api::params::check(entry.params(), &openecraft_api::builtin::current_names(name, &args)).map_err(|e| openecraft_api::coded(openecraft_api::kind_of(&e), tr_fmt!("Step {} ({}): {}", i, name, e)))?;
        // The steps name their files as they would alone.
        if let Some(root) = &s.mcp_root {
            crate::mcp::confine_call(root, name, &mut args)?;
        }
        out.push((name.to_string(), args));
    }
    Ok(out)
}

/// `run_script`: the steps on each project in a session of its own, so that the project open in this one stays.
fn run_script(s: &mut Session, a: &Args) -> Result<Value, String> {
    let steps = script_steps(s, a)?;
    // Each project with the name of its log: its path in the folder, so that projects of the same name in
    // different subfolders keep their own.
    let mut files: Vec<(PathBuf, PathBuf)> = a.str("files").unwrap_or_default().split(';').map(str::trim).filter(|f| !f.is_empty()).map(|f| (PathBuf::from(f), PathBuf::from(Path::new(f).file_name().unwrap_or_default()))).collect();
    if let Some(folder) = a.str("folder").filter(|f| !f.trim().is_empty()) {
        files.extend(run_files(Path::new(folder))?);
    }
    if files.is_empty() {
        return Err(tr("Pass files or a folder").into());
    }
    let keep_going = match a.str("on_error").map(str::trim).filter(|v| !v.is_empty()).unwrap_or("stop") {
        "stop" => false,
        "continue" => true,
        other => return Err(openecraft_api::coded(openecraft_api::ErrorKind::NotFound, tr_fmt!("on_error is stop or continue, not {}", other))),
    };
    let logs = a.str("output").filter(|o| !o.trim().is_empty()).map(PathBuf::from);
    let (mut results, mut failed, mut stopped_at) = (Vec::new(), 0, None::<String>);
    for (file, log_name) in &files {
        let name = file.display().to_string();
        let result = match &stopped_at {
            Some(at) => json!({ "file": name, "skipped": true, "log": [format!("skipped: the run stopped at {at}")] }),
            None => {
                let mut run = s.lend();
                run.dry_run = a.flag("dry_run");
                // A project folder too is written once, after the last step: a step that fails leaves it as it was.
                run.hold_writes = true;
                let result = run_on_project(&mut run, file, &steps, a.flag("upgrade"));
                s.give_back(run);
                if result["ok"] == false {
                    failed += 1;
                    stopped_at = (!keep_going).then(|| name.clone());
                }
                result
            }
        };
        if let Some(dir) = &logs {
            let lines: Vec<&str> = result["log"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let mut log = dir.join(log_name).into_os_string();
            log.push(".log");
            let log = PathBuf::from(log);
            if let Some(parent) = log.parent() {
                std::fs::create_dir_all(parent).map_err(|e| tr_fmt!("Cannot write {}: {}", parent.display(), openecraft_i18n::io_error(&e)))?;
            }
            write(&log, format!("{}\n", lines.join("\n")).as_bytes())?;
        }
        results.push(result);
    }
    let mut out = json!({ "projects": results.len(), "failed": failed, "results": results });
    // `{project}` is the file name: projects of the same name would write the same files.
    let mut stems: Vec<String> = files.iter().map(|(f, _)| f.file_stem().unwrap_or_default().to_string_lossy().to_lowercase()).collect();
    stems.sort();
    if let Some(same) = stems.windows(2).find(|w| w[0] == w[1]).filter(|_| steps.iter().any(|(_, args)| Value::Object(args.clone()).to_string().contains("{project}"))) {
        out["warning"] = json!(tr_fmt!("Several projects have the file name {}: the files the steps name after it are the same for them", same[0]));
    }
    Ok(out)
}

/// The projects of `folder` and its subfolders for `run_script`, with their paths in it; not the kept originals of
/// upgraded projects (`.bak`), hidden folders (`.git`, `.cache`) and archives, which are not written back.
fn run_files(folder: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let kept = |c: std::path::Component| {
        let name = c.as_os_str().to_string_lossy();
        name.starts_with('.') || name.to_lowercase().ends_with(".bak")
    };
    Ok(project_files(folder)?
        .into_iter()
        .filter(|f| !f.extension().is_some_and(|e| e.eq_ignore_ascii_case(ARCHIVE_EXT)))
        .filter_map(|f| {
            let rel = f.strip_prefix(folder).ok()?.to_path_buf();
            (!rel.parent().is_some_and(|p| p.components().any(kept))).then_some((f, rel))
        })
        .collect())
}

/// One project of `run_script`: its result with the answers of the steps and its log (lines for people and
/// scripts, not translated); a failure names the step (counted from 0, `write` for writing the project back, none
/// when it did not open) and the code of its error.
fn run_on_project(run: &mut Session, file: &Path, steps: &[Step], upgrade: bool) -> Value {
    let (mut answers, mut log) = (Vec::new(), vec![format!("open {}", file.display())]);
    let project = file.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let mut step = Value::Null;
    let mut ran = || -> Result<(), String> {
        run.open_as(&file.display().to_string(), if upgrade { Upgrade::Agreed } else { Upgrade::Convert })?;
        for (i, (name, step_args)) in steps.iter().enumerate() {
            step = json!(i);
            let entry = super::lookup(run, name).ok_or_else(|| tr_fmt!("Unknown command: {}. Run openecraft-cli help for a list.", name))?;
            let mut args: Map<String, Value> = step_args.iter().map(|(k, v)| (k.clone(), with_project(v, &project))).collect();
            // A file name of dots would lead out of the folder a path names.
            if &args != step_args && (project.contains(['/', '\\']) || project.chars().all(|c| c == '.')) {
                return Err(openecraft_api::coded(openecraft_api::ErrorKind::Refused, tr_fmt!("The file name {} cannot name the files of the steps", project)));
            }
            // The files named after the project stay in the folder of the MCP server too.
            if let Some(root) = run.mcp_root.clone() {
                crate::mcp::confine_call(&root, name, &mut args)?;
            }
            answers.push(super::call(run, entry, &args)?);
            log.push(format!("{name}: ok"));
        }
        step = json!("write");
        if !run.dry_run && run.unsaved() {
            run.write_back()?;
            log.push("written".into());
        }
        Ok(())
    };
    let outcome = ran();
    let mut out = json!({ "file": file.display().to_string(), "ok": outcome.is_ok(), "results": answers });
    if let Err(e) = outcome {
        let code = openecraft_api::kind_of(&e).code();
        let at = match &step {
            Value::Number(i) => i.as_u64().and_then(|i| steps.get(i as usize)).map(|(name, _)| name.clone()),
            Value::String(w) => Some(w.clone()),
            _ => None,
        };
        log.push(match at {
            Some(at) => format!("{at}: failed ({code}): {e}"),
            None => format!("failed ({code}): {e}"),
        });
        out["error"] = json!(e);
        out["code"] = json!(code);
        out["step"] = step;
    }
    out["log"] = json!(log);
    out
}

/// `{project}` in the texts of `value` replaced by `project`.
fn with_project(value: &Value, project: &str) -> Value {
    match value {
        Value::String(text) => Value::String(text.replace("{project}", project)),
        Value::Array(list) => Value::Array(list.iter().map(|v| with_project(v, project)).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), with_project(v, project))).collect()),
        other => other.clone(),
    }
}

fn copy_project(s: &mut Session, a: &Args) -> Result<Value, String> {
    let folder = a.req("folder").trim();
    if folder.is_empty() {
        return Err(tr("Give the folder the copies go into").into());
    }
    let to = Path::new(folder);
    // Empty values, as MCP clients send for those not given, are none.
    let given = |key: &str| a.str(key).filter(|v| !v.trim().is_empty());
    let scope = project_copy::Scope::parse(given("scope").unwrap_or("full"))?;
    let name = given("name");
    let files: Vec<PathBuf> = a.str("files").unwrap_or_default().split(';').map(str::trim).filter(|f| !f.is_empty()).map(PathBuf::from).collect();
    if files.len() > 1 && name.is_some() {
        return Err(tr("A name is given to the copy of one project only").into());
    }
    // The copy of an archive with a PDF gets a PDF again.
    let opts = ArchiveOptions { date: today(), pdf: Some(openecraft_pdf::pdf::document_with), ..Default::default() };
    if files.is_empty() {
        // The open project as it is now, unsaved changes included; an open archive is
        // copied as an archive; without a file it is named after the project.
        let prj = s.project()?;
        let src = s.path.clone().or_else(|| s.archive.clone()).unwrap_or_else(|| PathBuf::from(projects::file_name(&prj.info.name, layout::EXT)));
        let bytes = s.archive.as_deref().filter(|a| *a == src).and_then(|a| std::fs::read(a).ok()).filter(|b| archive::is_archive(b));
        let reports = s.plugins.reports_of(prj);
        let copy = project_copy::copy(prj, scope);
        let pages = copy.pages.len();
        let original = project_copy::Original { path: &src, archive: bytes.as_deref() };
        let path = project_copy::write_copy(copy, &original, scope, to, name, &opts, &reports)?;
        return Ok(json!([{ "file": path.display().to_string(), "scope": scope.key(), "pages": pages }]));
    }
    let mut out = Vec::new();
    for file in files {
        // A project folder or split project by the folder it is in.
        let file = if file.is_dir() { projects::dropped_project(&file, |_| false).unwrap_or(file) } else { file };
        let item = match project_copy::copy_into(&file, to, scope, name, &opts, &|p| s.plugins.reports_of(p)) {
            Ok(path) => json!({ "from": file.display().to_string(), "file": path.display().to_string(), "scope": scope.key() }),
            Err(e) => json!({ "from": file.display().to_string(), "error": e }),
        };
        out.push(item);
    }
    Ok(json!(out))
}

fn archive_project(s: &mut Session, a: &Args) -> Result<Value, String> {
    let opts = ArchiveOptions { comment: a.str("comment").unwrap_or_default().into(), date: today(), pdf: a.flag("pdf").then_some(openecraft_pdf::pdf::document_with), compact: a.flag("compact") };
    let prj = s.project()?;
    let reports = s.plugins.reports_of(prj);
    // A project folder is archived as the files of the folder.
    let bytes = match s.path.as_deref().filter(|p| layout::is_manifest(p) && p.is_file()) {
        Some(folder) => ProjectFolder::open(folder)?.archive_with(prj, &opts, reports)?,
        None => archive::archive_with(prj, &opts, reports)?,
    };
    let path = Path::new(a.req("path"));
    write(path, &bytes)?;
    let m = archive::manifest(&bytes)?;
    Ok(json!({ "path": path.display().to_string(), "bytes": bytes.len(), "files": m.files }))
}

fn archive_info(_: &mut Session, a: &Args) -> Result<Value, String> {
    let m = archive::manifest(&read(Path::new(a.req("path")))?)?;
    Ok(serde_json::to_value(m).unwrap_or_default())
}

fn convert_project(s: &mut Session, a: &Args) -> Result<Value, String> {
    let path = Path::new(a.req("path"));
    let format = a.str("format");
    // A project folder converted in place is saved over next; any other source is only read.
    let in_place = layout::is_manifest(path) && matches!(format, None | Some(layout::EXT)) && a.str("output").is_none_or(|o| Path::new(o) == path);
    let (prj, conv, is_archive) = if in_place { crate::session::read_project_to_write(path)? } else { crate::session::read_project(path)? };
    if let Some(f) = format.filter(|f| !FORMATS.contains(f)) {
        return Err(tr_fmt!("Unknown format {}: give oec, oecproj, oecp or oecz", f));
    }
    let output = match (a.str("output"), format) {
        (Some(o), _) => PathBuf::from(o),
        // A split project gets a folder of its own, named like the file.
        (None, Some(INDEX_EXT)) if !is_split_index(path) => {
            let stem = path.file_stem().unwrap_or_default();
            let mut file = stem.to_owned();
            file.push(format!(".{INDEX_EXT}"));
            path.with_file_name(stem).join(file)
        }
        // A project folder too.
        (None, Some(layout::EXT)) if !layout::is_manifest(path) => {
            let stem = path.file_stem().unwrap_or_default();
            let mut file = stem.to_owned();
            file.push(format!(".{}", layout::EXT));
            path.with_file_name(stem).join(file)
        }
        (None, Some(f)) => path.with_extension(f),
        (None, None) if is_archive => path.with_extension("oec"),
        (None, None) => path.to_path_buf(),
    };
    // The converted file may replace the original: keep that as a backup (an archive
    // only when it is written over in place).
    if !is_archive || crate::session::same_file(&output, path) {
        crate::session::backup_original(path, &conv)?;
        if openecraft_core::store::raises(conv.from, &prj) && crate::session::same_file(&output, path) {
            openecraft_core::store::keep_original(path, conv.from)?;
        }
    }
    let by_extension = || output.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    match format.map(String::from).unwrap_or_else(by_extension).as_str() {
        INDEX_EXT => {
            FolderStore::create(&output, &prj)?;
        }
        // A project folder converted in place is saved over, keeping its project ID.
        layout::EXT if layout::is_manifest(path) && output == path => {
            // A conversion that writes the item files anew records them as revisions.
            let mut writer = s.new_writer();
            writer.set_origin(s.origin);
            writer.command = "convert_project".into();
            let saved = ProjectFolderStore::save_to(&output, &prj, Some(&mut writer));
            writer.close();
            for note in writer.take_notes() {
                s.warn(note.message());
            }
            saved?;
        }
        layout::EXT => {
            ProjectFolderStore::create(&output, &prj)?;
        }
        ARCHIVE_EXT => {
            let opts = ArchiveOptions { date: today(), ..Default::default() };
            let bytes = if layout::is_manifest(path) { ProjectFolder::open(path)?.archive_with(&prj, &opts, openecraft_analysis::builtin_reports(&prj))? } else { archive::archive_with(&prj, &opts, openecraft_analysis::builtin_reports(&prj))? };
            write(&output, &bytes)?
        }
        _ => write(&output, prj.checked_json()?.as_bytes())?,
    }
    // The open project read from that file no longer writes over an older format.
    s.converted_on_disk(&output);
    Ok(json!({ "from": conv.from.shown(), "to": prj.format.shown(), "steps": conv.steps, "output": output.display().to_string() }))
}

fn reorganize_project(s: &mut Session, a: &Args) -> Result<Value, String> {
    let path = a.str("path").map(PathBuf::from).or_else(|| s.path.clone()).ok_or_else(|| tr("Name the project folder with path or open it first").to_string())?;
    if !layout::is_manifest(&path) {
        return Err(tr_fmt!("{} is no project folder (.oecproj)", path.display()));
    }
    // The copy goes beside the folder: an MCP server confined to a folder keeps it inside.
    if let Some(root) = s.mcp_root.as_deref() {
        let beside = crate::mcp::resolve(&path).parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default();
        if !beside.starts_with(crate::mcp::resolve(root)) {
            return Err(format!("{} is outside {}, the folder this MCP server may use (OPENECRAFT_MCP_ROOT)", beside.display(), root.display()));
        }
    }
    let open = s.path.as_deref().is_some_and(|p| crate::session::same_file(p, &path));
    if open && s.unsaved() {
        return Err(tr("Save the open project first").into());
    }
    let (backup, saved, loaded) = layout::reorganize(&path)?;
    let check = openecraft_api::builtin::management::data_check(&loaded.project);
    // The open project is read again from the files as they are now.
    if open {
        s.open(&path.display().to_string())?;
    }
    Ok(json!({ "path": path.display().to_string(), "backup": backup.display().to_string(), "from": loaded.conversion.from.shown(), "to": loaded.project.file_format().shown(), "files_changed": saved.changed, "check": check }))
}

fn merge_project_file(_: &mut Session, a: &Args) -> Result<Value, String> {
    let (ours, name) = (Path::new(a.req("ours")), a.req("name"));
    let theirs = read(Path::new(a.req("theirs")))?;
    let ours_bytes = read(ours)?;
    if let Some((number, mine, other)) = merge::client_clash(name, &ours_bytes, &theirs) {
        return Err(tr_fmt!("Client number {} was taken by two working copies, of the computers {} and {}: abort the merge, run resolve_client_clash in a copy of one of those two branches and commit, then merge again (a merge, not a rebase: git pull --no-rebase)", number, mine, other));
    }
    let merged = merge::merge_file(name, &read(Path::new(a.req("base")))?, &ours_bytes, &theirs)?;
    write(ours, &merged.content)?;
    if merged.conflicts.is_empty() {
        Ok(json!({ "file": name, "conflicts": [] }))
    } else {
        Err(tr_fmt!("{}: {} conflicts, the values of this side were kept: {}", name, merged.conflicts.len(), merged.conflicts.join(", ")))
    }
}

fn resolve_client_clash(s: &mut Session, a: &Args) -> Result<Value, String> {
    // A record of this run alone names no number of the files: the clash cannot be told.
    let computer = working_copy::with_installed(|record| record.keeps().then(|| record.computer().clone())).flatten().ok_or_else(|| tr("This computer keeps no record of its working copies"))?;
    resolve_clash_with(s, a.str("theirs").unwrap_or("@{upstream}"), &computer)
}

/// [`resolve_client_clash`] of the open project folder or split project with the revision
/// `rev` of its git repository, as the working copy of `computer`.
pub(crate) fn resolve_clash_with(s: &mut Session, rev: &str, computer: &working_copy::Computer) -> Result<Value, String> {
    let entry = s.path.clone().filter(|p| layout::is_manifest(p) || is_split_index(p)).ok_or_else(|| tr("The project is not a project folder or split project"))?;
    let key = layout::project_key(&entry).ok_or_else(|| tr("The project is not a project folder or split project"))?;
    let dir = entry.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = entry.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // The files of the work tree would hold what a merge under way already brought in.
    for head in ["MERGE_HEAD", "REBASE_HEAD", "CHERRY_PICK_HEAD"] {
        if git_status(dir, &["rev-parse", "-q", "--verify", head])?.0 == 0 {
            return Err(tr("A merge, rebase or cherry-pick is under way: abort it first (git merge --abort, git rebase --abort or git cherry-pick --abort), then run resolve_client_clash").into());
        }
    }
    for state in ["rebase-merge", "rebase-apply"] {
        let path = String::from_utf8_lossy(&git(dir, &["rev-parse", "--git-path", state], None)?).trim().to_string();
        if dir.join(&path).exists() {
            return Err(tr("A merge, rebase or cherry-pick is under way: abort it first (git merge --abort, git rebase --abort or git cherry-pick --abort), then run resolve_client_clash").into());
        }
    }
    // A squash merge or a revert that stopped, or a stash popped with conflicts, leaves no MERGE_HEAD.
    let squash = String::from_utf8_lossy(&git(dir, &["rev-parse", "--git-path", "SQUASH_MSG"], None)?).trim().to_string();
    let reverting = git_status(dir, &["rev-parse", "-q", "--verify", "REVERT_HEAD"])?.0 == 0;
    if reverting || dir.join(&squash).exists() || !git(dir, &["ls-files", "-u", "--", "."], None)?.is_empty() {
        return Err(tr("A squash merge, a revert or files not merged yet are under way: undo it first (git reset --merge, or git revert --abort), then run resolve_client_clash").into());
    }
    if String::from_utf8_lossy(&git(dir, &["rev-parse", "--is-shallow-repository"], None)?).trim() == "true" {
        return Err(tr("The repository is shallow, so the objects that were pushed cannot be told: fetch its history first (git fetch --unshallow)").into());
    }
    // A revision is never read as an option of git.
    if rev.starts_with('-') {
        return Err(tr_fmt!("Not a git revision: {}", rev));
    }
    let rev = match git_status(dir, &["rev-parse", "-q", "--verify", &format!("{rev}^{{commit}}")])? {
        (0, out, _) => String::from_utf8_lossy(&out).trim().to_string(),
        _ => return Err(tr_fmt!("Not a git revision: {}", rev)),
    };
    // The project as the revision holds it: its entry named as git keeps it, its own files only.
    let project_at = |rev: &str| -> Result<Option<openecraft_core::model::Project>, String> {
        let names = String::from_utf8_lossy(&git(dir, &["ls-tree", "-z", "--name-only", rev, "--", "."], None)?).split('\0').map(str::to_string).collect::<Vec<_>>();
        let entry = entry_in(&names, &name);
        if !names.contains(&entry) {
            return Ok(None);
        }
        let files = git_files(dir, rev, &project_paths(&entry), &|path| reads_content(&entry, path))?;
        layout::read_files(&entry, &files).map(Some)
    };
    let theirs = project_at(&rev)?.ok_or_else(|| tr_fmt!("{} is missing at this revision", name))?;
    let base = match git_status(dir, &["merge-base", "HEAD", &rev])? {
        (0, out, _) => project_at(String::from_utf8_lossy(&out).trim())?,
        // No common ancestor: nothing was shared.
        (1, out, err) if out.is_empty() && err.is_empty() => None,
        (_, _, err) => return Err(tr_fmt!("git {} failed: {}", "merge-base", String::from_utf8_lossy(&err).trim())),
    };
    let json = |prj: &openecraft_core::model::Project| serde_json::from_str::<Value>(&prj.checked_json()?).map_err(|e| e.to_string());
    let args = json!({
        "theirs": json(&theirs)?,
        "base": base.as_ref().map(json).transpose()?,
        "computer": computer.id_in(&key),
        "counters": computer.counters.get(&key).cloned().unwrap_or_default(),
        "project": key,
    });
    let command = s.plugins.command("renumber_working_copy").cloned().ok_or_else(|| tr("The plugin Project management is switched off").to_string())?;
    s.run_command(&command, args.as_object().unwrap_or(&serde_json::Map::new()))
}

/// The name of the manifest or index `name` among the names of a revision's folder: as git
/// keeps it, also when the project was opened under another case of it.
fn entry_in(names: &[String], name: &str) -> String {
    if names.iter().any(|n| n == name) {
        return name.to_string();
    }
    names.iter().find(|n| n.eq_ignore_ascii_case(name)).cloned().unwrap_or_else(|| name.to_string())
}

/// Runs git in `dir`: its exit code, output and error output.
fn git_status(dir: &Path, args: &[&str]) -> Result<(i32, Vec<u8>, Vec<u8>), String> {
    let out = std::process::Command::new("git").arg("-C").arg(dir).args(args).stdin(std::process::Stdio::null()).output().map_err(|e| tr_fmt!("Cannot run git: {}", openecraft_i18n::io_error(&e)))?;
    Ok((out.status.code().unwrap_or(-1), out.stdout, out.stderr))
}

/// Runs git in `dir` with `input` on its standard input; its output, or what it said.
pub(crate) fn git(dir: &Path, args: &[&str], input: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("git").arg("-C").arg(dir).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| tr_fmt!("Cannot run git: {}", openecraft_i18n::io_error(&e)))?;
    let stdin = child.stdin.take();
    let feeder = std::thread::spawn(move || {
        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            let _ = stdin.write_all(&input);
        }
    });
    let out = child.wait_with_output().map_err(|e| tr_fmt!("Cannot run git: {}", openecraft_i18n::io_error(&e)))?;
    let _ = feeder.join();
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(tr_fmt!("git {} failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// The paths (git pathspecs, below the folder of the manifest or index `entry`, named as git
/// keeps it) that the project reader needs of a revision: the entry and the folders of the
/// project. Other files of the folder (other projects, exports) are not listed.
fn project_paths(entry: &str) -> Vec<String> {
    let folders: &[&str] = if layout::is_manifest(Path::new(entry)) { &["project.json", "pages", "data", "library", "documents", "models"] } else { &["pages", "data", "files"] };
    std::iter::once(entry.to_string()).chain(folders.iter().map(|f| f.to_string())).collect()
}

/// Whether the content of `path` is read: the entry and the JSON files; documents, models and
/// embedded files are listed empty, so that their bytes are never loaded.
fn reads_content(entry: &str, path: &str) -> bool {
    path.eq_ignore_ascii_case(entry) || path.ends_with(".json")
}

/// The files below `dir` at the revision `rev` of its git repository, by their paths in `dir`:
/// those of the pathspecs `paths`, empty unless `read` says their content is read.
pub(crate) fn git_files(dir: &Path, rev: &str, paths: &[String], read: &dyn Fn(&str) -> bool) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    let mut args = vec!["ls-tree", "-r", "-z", rev, "--"];
    args.extend(paths.iter().map(String::as_str));
    let listing = git(dir, &args, None)?;
    let (mut blobs, mut files) = (Vec::new(), std::collections::BTreeMap::new());
    for entry in listing.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let entry = String::from_utf8_lossy(entry);
        let Some((meta, path)) = entry.split_once('\t') else { continue };
        if let [_, "blob", oid] = meta.split(' ').collect::<Vec<_>>()[..] {
            if read(path) {
                blobs.push((path.to_string(), oid.to_string()));
            } else {
                files.insert(path.to_string(), Vec::new());
            }
        }
    }
    let input: String = blobs.iter().map(|(_, oid)| format!("{oid}\n")).collect();
    let out = git(dir, &["cat-file", "--batch"], Some(input.into_bytes()))?;
    let mut at = 0;
    for (path, _) in blobs {
        let end = out[at..].iter().position(|b| *b == b'\n').map(|n| at + n).ok_or_else(|| tr_fmt!("git {} failed: {}", "cat-file", path))?;
        let header = String::from_utf8_lossy(&out[at..end]).to_string();
        let size: usize = header.rsplit(' ').next().and_then(|n| n.parse().ok()).ok_or_else(|| tr_fmt!("git {} failed: {}", "cat-file", header))?;
        let content = out.get(end + 1..end + 1 + size).ok_or_else(|| tr_fmt!("git {} failed: {}", "cat-file", header))?;
        files.insert(path, content.to_vec());
        at = end + 2 + size;
    }
    Ok(files)
}

fn extract_subproject(s: &mut Session, a: &Args) -> Result<Value, String> {
    let prj = s.project()?;
    let pages = subproject::select_pages(prj, &page_list(a), a.str("structure").unwrap_or_default())?;
    let mut edited = prj.clone();
    let sub = subproject::extract(&mut edited, a.req("name"), a.str("description").unwrap_or_default(), &pages, &today())?;
    let path = Path::new(a.req("path"));
    let json = sub.checked_json()?;
    // The step first: a refused one (a protected page) writes no file. A file that cannot be written fails the tool,
    // which takes the step back (`tools::call`).
    s.edit_typed("extract_subproject", |_| Ok((edited, ())))?;
    write(path, json.as_bytes())?;
    Ok(json!({ "path": path.display().to_string(), "pages": sub.pages.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), "devices": sub.devices.len() }))
}

fn insert_subproject(s: &mut Session, a: &Args) -> Result<Value, String> {
    let (sub, _, _) = crate::session::read_project(Path::new(a.req("path")))?;
    let r = super::edit_copy(s, "insert_subproject", |prj| subproject::insert(prj, &sub, &today()))?;
    Ok(json!({ "name": r.name, "pages_removed": r.pages_removed, "pages_inserted": r.pages_inserted, "devices": r.devices, "parts": r.parts, "renumbered": r.renumbered }))
}

fn copy_pages_from_project(s: &mut Session, a: &Args) -> Result<Value, String> {
    let path = Path::new(a.req("path"));
    let (from, _, _) = crate::session::read_project(path)?;
    // Pages chosen by structure leave those of the panel layout and of buildings out; a
    // page named so is refused by copy_pages.
    let named = subproject::select_pages(&from, &page_list(a), "")?;
    let mut skipped = Vec::new();
    let mut pages = named.clone();
    for id in subproject::select_pages(&from, &[], a.str("structure").unwrap_or_default())? {
        let Some(pg) = from.pages.iter().find(|p| p.id == id) else { continue };
        if named.contains(&id) {
            continue;
        }
        if transfer::copies(pg.kind) {
            pages.push(id);
        } else {
            skipped.push(pg.name.clone());
        }
    }
    pages.sort_by_key(|id| from.pages.iter().position(|p| p.id == *id));
    let prj = s.project()?;
    let at = match a.str("after").map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => openecraft_core::structure::find_page(prj, n)?.ok_or_else(|| tr_fmt!("No page {}", n))? + 1,
        None => prj.pages.len(),
    };
    let (source, target) = (openecraft_core::ref_drawing::base_folder(path), s.path.as_deref().and_then(openecraft_core::ref_drawing::base_folder));
    let folders = transfer::Folders { from: source.as_deref(), to: target.as_deref() };
    let r = super::edit_copy(s, "copy_pages_from_project", |prj| transfer::copy_pages_between(&from, &pages, prj, at, folders))?;
    let prj = s.project()?;
    let names: Vec<String> = r.pages.iter().filter_map(|id| prj.pages.iter().find(|p| p.id == *id)).map(|p| p.name.clone()).collect();
    let renamed: Vec<Value> = r.renamed.iter().map(|(from, to)| json!({ "from": from, "to": to })).collect();
    Ok(json!({ "pages": names, "skipped": skipped, "objects": r.objects.len(), "renamed": renamed, "unlinked_reference_drawings": r.unlinked, "unconditioned_options": r.unconditioned, "copied_definitions": { "symbols": r.symbols, "parts": r.parts, "frames": r.frames, "title_blocks": r.title_blocks, "schemes": r.schemes, "report_definitions": r.report_defs, "page_types": r.page_types, "layers": r.layers, "line_types": r.line_types, "connection_classes": r.connection_classes, "options": r.options, "networks": r.networks, "properties": r.properties } }))
}

#[cfg(test)]
mod tests;
