//! Project maintenance (roadmap 3.23): what the project no longer uses, listed and
//! removed in one go (`compress`), and accepted check messages no finding matches any
//! more (`resolved_state`). What the pages of a revision still show stays.

use crate::issue::Issue;
use crate::model::structure::Aspect;
use crate::model::Project;
use crate::structure::PageAspectKind;
use crate::{parts, props, properties, structure, translation};
use std::collections::BTreeSet;

/// What [`compress`] removes.
#[derive(Clone, Copy, Debug)]
pub struct Opts {
    pub parts: bool,
    pub structure: bool,
    pub translations: bool,
    pub schemes: bool,
    pub unknown: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { parts: true, structure: true, translations: true, schemes: true, unknown: true }
    }
}

/// Items of the project, by kind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Items {
    /// Part numbers.
    pub parts: Vec<String>,
    /// Structure identifiers and page codes with their prefix (`=A1`, `&EFS`).
    pub structure: Vec<String>,
    /// Source lines of the dictionary.
    pub translations: Vec<String>,
    /// Names of property arrangements.
    pub schemes: Vec<String>,
}

/// What [`compress`] removes (`remove`, with the number of unknown property rows) and what
/// it keeps although the current pages do not use it, because a revision shows it (`kept`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub remove: Items,
    pub unknown: usize,
    pub kept: Items,
    identifiers: Vec<(Aspect, String)>,
    codes: Vec<(&'static PageAspectKind, String)>,
}

/// What [`compress`] would remove, without changing the project.
pub fn plan(prj: &Project, opts: &Opts) -> Plan {
    // The pages of the revisions as a project of their own: what they use stays. The projects the revisions keep are their own.
    let shown = Project { pages: prj.revisions.iter().flat_map(|r| r.pages.0.iter().cloned()).collect(), ..Default::default() };
    let mut p = Plan::default();
    if opts.parts {
        (p.remove.parts, p.kept.parts) = parts::unused_and_shown(prj);
    }
    if opts.structure {
        let in_revisions: BTreeSet<(Aspect, String)> = structure::overview(&shown).into_iter().filter(|u| u.pages > 0 || u.devices > 0).map(|u| (u.aspect, u.id)).collect();
        let overview = structure::overview(prj);
        let held = |aspect: Aspect| -> BTreeSet<String> {
            // Used directly, or named by report blocks, planning segments and page templates.
            let mut ids: BTreeSet<String> = overview.iter().filter(|u| u.aspect == aspect && (u.pages > 0 || u.devices > 0)).map(|u| u.id.clone()).collect();
            let dts = prj.page_templates.iter().map(|t| t.structure.get(aspect).to_string());
            let texts = |f: &str, l: &str| match aspect {
                Aspect::Function => f.to_string(),
                Aspect::Location => l.to_string(),
                _ => String::new(),
            };
            let named = prj.report_blocks.iter().map(|b| texts(&b.function, &b.location)).chain(prj.preplanning.segments.iter().map(|s| texts(&s.function, &s.location)));
            ids.extend(dts.chain(named).filter(|id| !id.is_empty()));
            // The levels above a used identifier are used too (`=A1` of `=A1.B`).
            for id in ids.clone() {
                let mut at = id.as_str();
                while let Some((up, _, _)) = crate::model::structure::split_level(aspect, at) {
                    ids.insert(up.to_string());
                    at = up;
                }
            }
            ids
        };
        let held: Vec<(Aspect, BTreeSet<String>)> = Aspect::ALL.into_iter().map(|a| (a, held(a))).collect();
        let is_held = |a: Aspect, id: &str| held.iter().any(|(x, ids)| *x == a && ids.contains(id));
        for u in overview.into_iter().filter(|u| u.defined && !is_held(u.aspect, &u.id)) {
            let name = format!("{}{}", u.aspect.prefix(), u.id);
            if in_revisions.contains(&(u.aspect, u.id.clone())) {
                p.kept.structure.push(name);
            } else {
                p.remove.structure.push(name);
                p.identifiers.push((u.aspect, u.id));
            }
        }
        let codes_in_revisions: BTreeSet<(&str, String)> = structure::code_overview(&shown).into_iter().filter(|u| u.pages > 0).map(|u| (u.kind.key, u.id)).collect();
        for u in structure::code_overview(prj).into_iter().filter(|u| u.defined && u.pages == 0) {
            let name = format!("{}{}", u.kind.prefix, u.id);
            if codes_in_revisions.contains(&(u.kind.key, u.id.clone())) {
                p.kept.structure.push(name);
            } else {
                p.remove.structure.push(name);
                p.codes.push((u.kind, u.id));
            }
        }
    }
    if opts.translations {
        let (lines, in_revisions) = (translation::source_lines(prj), translation::source_lines(&shown));
        for line in prj.languages.dictionary.keys().filter(|l| !lines.contains(*l)) {
            if in_revisions.contains(line) { &mut p.kept.translations } else { &mut p.remove.translations }.push(line.clone());
        }
    }
    if opts.schemes {
        let in_revisions = shown.scheme_usage();
        for s in props::unused_schemes(prj) {
            if in_revisions.contains_key(&s.name) { &mut p.kept.schemes } else { &mut p.remove.schemes }.push(s.name.clone());
        }
    }
    if opts.unknown {
        p.unknown = properties::unknown_rows(prj);
    }
    p
}

/// Removes what the project no longer uses: parts no device has, structure identifiers and
/// page codes nothing uses, dictionary entries of texts that are gone, property arrangements
/// nothing takes and property rows no definition explains. Returns what it removed and kept.
pub fn compress(prj: &mut Project, opts: &Opts) -> Plan {
    let p = plan(prj, opts);
    prj.parts.retain(|part| !p.remove.parts.contains(&part.number));
    for (aspect, id) in &p.identifiers {
        prj.structures.remove(*aspect, id);
    }
    for (kind, id) in &p.codes {
        prj.structures.remove_code(kind.key, id);
    }
    prj.languages.dictionary.retain(|line, _| !p.remove.translations.contains(line));
    for name in &p.remove.schemes {
        props::remove_scheme(prj, name);
    }
    if opts.unknown {
        properties::remove_unknown_rows(prj);
    }
    p
}

/// The ids of the accepted messages that no finding of the checks in `ran` matches any more
/// (`issues`: what those checks found). Messages of other checks (switched off, of a
/// plugin that did not run) and of message levels switched off stay: they cannot be told.
pub fn resolved_state(prj: &Project, issues: &[Issue], ran: &[String]) -> Vec<String> {
    let off = |code: &str| prj.check_settings.level(code) == Some(crate::model::checks::Level::Off);
    crate::checks::stale_accepted(prj, issues)
        .into_iter()
        .filter(|a| {
            let code = a.id.split(':').next().unwrap_or_default();
            let check = code.split('.').next().unwrap_or_default();
            ran.iter().any(|r| r == check) && !off(code)
        })
        .map(|a| a.id.clone())
        .collect()
}

/// Drops the accepted messages `ids`. Returns how many.
pub fn remove_resolved_state(prj: &mut Project, ids: &[String]) -> usize {
    let before = prj.check_settings.accepted.len();
    prj.check_settings.accepted.retain(|a| !ids.contains(&a.id));
    before - prj.check_settings.accepted.len()
}

#[cfg(test)]
mod tests;
