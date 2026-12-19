//! The project in sections, the content of the open cache (plan 3.27, section 2): what
//! each page file holds, and what the other files hold together, in the store form
//! (structure identifiers as the ids of their rows, names as rows). A section is decoded on
//! its own and on any thread; the identifiers are resolved once on the assembled project, so
//! a renamed structure row reaches every page without a change of its section.
//!
//! - Every section is what its own files hold, never what the project made of them
//!   ([`of_files`]): normalising drops structure rows, ids and property values nothing uses
//!   and fits the pins of symbols to their definitions, all by what the other files hold at
//!   that moment, and a later open may combine the section with other files (plan 3.27,
//!   section 3). Only a save takes them from the project it wrote into the files ([`encode`]).
//! - A page section holds the engineering of the page ([`graphics_apart`]); its drawing
//!   stays in its graphics file, read with the sections ([`decode`]). The cache never
//!   holds graphics.
//! - Embedded documents are named as in the files (`file:files/<hash>.<ext>`) and read from
//!   `documents/` when the sections are decoded.
//! - The codec is JSON: the model needs a self-describing form (`#[serde(flatten)]`,
//!   untagged enums, fields left out at their default); a positional form would shift a
//!   value into the next field. Named MessagePack (structs as maps) decoded the benchmark
//!   plant only about 7 % faster (`codecs_measured`, `docs/architecture/storage.md`), not
//!   the twice as fast the plan asked for, so it stays a codec of the tests.
//! - Decoding gives the project as reading its files does: resolved and normalised.

use super::{embedded_path, graphics, FILE_REF, PAGES};
use crate::document::{base64_encode, Document};
use crate::model::document::{with_reader, with_writer};
use crate::model::structure_refs::{self, Rows};
use crate::model::{graphics_apart, Page, Project};
use crate::parallel::{par_map, threads};
use openecraft_i18n::tr_fmt;
use openecraft_parts::Shared;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// The name of the section of everything but the pages: the index, `data/` and the library.
pub const REST: &str = "project";

/// How the sections are encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    /// JSON without spaces.
    Json,
    /// MessagePack with structs as maps by field name (`rmp_serde::to_vec_named`), measured
    /// against JSON; only with the feature `msgpack`.
    #[cfg(feature = "msgpack")]
    MessagePack,
}

impl Codec {
    pub fn encode<T: Serialize + ?Sized>(self, value: &T) -> Result<Vec<u8>, String> {
        match self {
            Codec::Json => serde_json::to_vec(value).map_err(|e| e.to_string()),
            #[cfg(feature = "msgpack")]
            Codec::MessagePack => rmp_serde::to_vec_named(value).map_err(|e| e.to_string()),
        }
    }

    pub fn decode<T: DeserializeOwned>(self, bytes: &[u8]) -> Result<T, String> {
        match self {
            Codec::Json => serde_json::from_slice(bytes).map_err(|e| e.to_string()),
            #[cfg(feature = "msgpack")]
            Codec::MessagePack => rmp_serde::from_slice(bytes).map_err(|e| e.to_string()),
        }
    }
}

/// The sections of a project: [`REST`] first, then a page section per page file in the
/// order of the pages, and the embedded files they name (`files/<hash>.<ext>`).
#[derive(Debug, Default)]
pub struct Encoded {
    pub sections: Vec<(String, Vec<u8>)>,
    pub documents: BTreeSet<String>,
}

/// The sections of `files`, the files `prj` was read from (library items restored into them), in
/// JSON as the files hold them: the page files as they stand and the others together
/// ([`super::join_rest`]). None when the sections would not give the project ([`fit`]) or the
/// files are of an older layout or format.
pub fn of_files(mut files: super::Files, prj: &Project) -> Option<Encoded> {
    if !fit(&files, prj) {
        return None;
    }
    let rest = super::join_rest(&files).ok()??;
    let mut sections = vec![(REST.to_string(), rest)];
    for pg in &prj.pages {
        let name = page_section(pg.id);
        let content = files.remove(&name)?;
        sections.push((name, content));
    }
    let documents = sections.iter().flat_map(|(_, content)| super::named_embedded(content)).collect();
    Some(Encoded { sections, documents })
}

/// The name of the section of a page: the name of its file.
pub fn page_section(id: u64) -> String {
    format!("{PAGES}/{id}.json")
}

/// The id of the page whose section (and file) is `section`: the inverse of [`page_section`].
pub fn page_id(section: &str) -> Option<u64> {
    let id = section.strip_prefix(PAGES)?.strip_prefix('/')?.strip_suffix(".json")?.parse().ok()?;
    (page_section(id) == section).then_some(id)
}

/// The sections of `prj`, the project a save wrote into its files (a working copy's counter left
/// out, as `storage::split` does); none for a project whose pages share an id (they stay in the
/// index, not in files of their own). `prj` is as it was afterwards.
pub fn encode(prj: &mut Project, codec: Codec) -> Result<Option<Encoded>, String> {
    if prj.pages.iter().map(|pg| pg.id).collect::<BTreeSet<_>>().len() != prj.pages.len() {
        return Ok(None);
    }
    let rows = Rows::of_project(prj);
    let pages = std::mem::take(&mut prj.pages);
    let next_id = prj.next_id;
    if prj.client != 0 {
        prj.next_id = Project::default().next_id;
    }
    let rest = encode_part(&rows, || codec.encode(&*prj));
    prj.next_id = next_id;
    let chunks: Vec<&[Page]> = pages.chunks(pages.len().div_ceil(threads()).max(1)).collect();
    let structures = &prj.structures;
    let encoded = par_map(&chunks, |chunk| {
        let rows = Rows::of(structures);
        chunk.iter().map(|pg| encode_part(&rows, || structure_refs::pages_scope(|| graphics_apart(|| codec.encode(pg))))).collect::<Vec<_>>()
    });
    prj.pages = pages;
    let (rest, mut documents) = rest?;
    let mut out = Encoded { sections: vec![(REST.to_string(), rest)], documents: BTreeSet::new() };
    for (pg, part) in prj.pages.iter().zip(encoded.into_iter().flatten()) {
        let (bytes, named) = part?;
        out.sections.push((page_section(pg.id), bytes));
        documents.extend(named);
    }
    out.documents = documents;
    Ok(Some(out))
}

/// `encode` in the store form of `rows`, the embedded documents named by their files.
fn encode_part(rows: &Rows, encode: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<(Vec<u8>, BTreeSet<String>), String> {
    let named = Rc::new(RefCell::new(BTreeSet::new()));
    let sink = named.clone();
    let writer = Box::new(move |doc: &Document| {
        let path = stored_path(doc)?;
        sink.borrow_mut().insert(path.clone());
        Some(format!("{FILE_REF}{path}"))
    });
    let bytes = structure_refs::store_form(rows, || with_writer(writer, encode))?;
    let named = named.borrow().clone();
    Ok((bytes, named))
}

/// The file (`files/<hash>.<ext>`) the files of the project hold a document in; none for one
/// kept in the JSON (empty, or content that cannot be decoded), as `storage::split` does.
fn stored_path(doc: &Document) -> Option<String> {
    if doc.data.is_empty() {
        return None;
    }
    let bytes = doc.bytes().ok()?;
    Some(embedded_path(&doc.extension(), &bytes).1)
}

/// A section decoded: the project of [`REST`] or a page.
enum Part {
    Rest(Box<Project>),
    Page(Box<Page>),
}

/// The project of `sections` (as [`encode`] made them, `codec`), with the graphics files
/// `drawn` (content by page section) and the embedded files `documents` (content by
/// `files/<hash>.<ext>`): resolved and normalised, as reading its files gives it. An
/// embedded file a section names that `documents` lacks is an error.
pub fn decode(sections: &[(&str, &[u8])], codec: Codec, drawn: &BTreeMap<String, Vec<u8>>, documents: &BTreeMap<String, Vec<u8>>) -> Result<Project, String> {
    let mut prj = decode_resolved(sections, codec, drawn, documents)?;
    prj.normalize();
    Ok(prj)
}

/// [`decode`] without the normalisation: for the sections of a normalised project, whose
/// open takes what normalising derives from an index of the cache (`storage::indexes`).
pub fn decode_resolved(sections: &[(&str, &[u8])], codec: Codec, drawn: &BTreeMap<String, Vec<u8>>, documents: &BTreeMap<String, Vec<u8>>) -> Result<Project, String> {
    let content: Arc<BTreeMap<String, Shared<String>>> = Arc::new(documents.iter().map(|(path, bytes)| (path.clone(), Shared::from(base64_encode(bytes)))).collect());
    let missing = Arc::new(Mutex::new(None::<String>));
    let parts = crate::phases::time("decode", || par_map(sections, |(name, bytes)| -> Result<(Part, usize), String> {
        let (content, missing) = (content.clone(), missing.clone());
        let reader = Box::new(move |stored: &str| {
            let path = stored.strip_prefix(FILE_REF)?;
            let data = content.get(path).cloned();
            if data.is_none() {
                if let Ok(mut m) = missing.lock() {
                    m.get_or_insert_with(|| path.to_string());
                }
            }
            data
        });
        with_reader(reader, || {
            if *name == REST {
                return structure_refs::reading_part(|| codec.decode::<Project>(bytes)).map(|(prj, n)| (Part::Rest(Box::new(prj)), n));
            }
            structure_refs::reading_part(|| {
                structure_refs::pages_scope(|| {
                    let mut pg: Page = codec.decode(bytes)?;
                    if let Some(file) = drawn.get(*name) {
                        graphics::read_into(&mut pg, file).map_err(|e| format!("{name}: {e}"))?;
                    }
                    Ok(pg)
                })
            })
            .map(|(pg, n)| (Part::Page(Box::new(pg)), n))
        })
    }));
    let (mut prj, mut pages, mut waiting) = (None, Vec::new(), 0);
    for part in parts {
        let (part, n) = part?;
        waiting += n;
        match part {
            Part::Rest(rest) => prj = Some(*rest),
            Part::Page(pg) => pages.push(*pg),
        }
    }
    if let Some(path) = missing.lock().ok().and_then(|m| m.clone()) {
        return Err(tr_fmt!("The project file {} is missing", path));
    }
    let mut prj = prj.ok_or_else(|| tr_fmt!("The project file {} is missing", REST))?;
    prj.pages = pages;
    crate::phases::time("resolve", || prj.resolve_parts(waiting));
    Ok(prj)
}

/// Whether the sections of `prj`, the project of `files`, give it as the files do: every page
/// has a page file of its own named after its id (`pages/<id>.json`) that holds that id (a
/// page held in the index, or a file named otherwise, would not find its graphics file by
/// its section), and the page files hold the engineering of their pages only (one of an
/// earlier layout, or the merge of one, may hold graphics too, which reading the files joins
/// with those of the graphics file, `graphics::join_into`, and a section would not).
pub fn fit(files: &super::Files, prj: &Project) -> bool {
    let ids: BTreeSet<u64> = prj.pages.iter().map(|pg| pg.id).collect();
    let pages: Vec<(u64, &Vec<u8>)> = files.iter().filter_map(|(name, content)| Some((page_id(name)?, content))).collect();
    ids.len() == prj.pages.len()
        && pages.len() == ids.len()
        && par_map(&pages, |(id, content)| ids.contains(id) && graphics::engineering_only(content) == Some(*id)).into_iter().all(|apart| apart)
}

#[cfg(test)]
mod tests;
