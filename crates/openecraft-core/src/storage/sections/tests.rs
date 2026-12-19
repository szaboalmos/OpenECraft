use super::*;
use crate::sample::{bench_project, demo_project, EXAMPLES};
use crate::storage::{join, split, Files, EMBEDDED};
use std::time::Instant;

/// The graphics files of `files` by the section of their page, and the embedded files.
fn drawn_and_documents(files: &Files) -> (BTreeMap<String, Vec<u8>>, BTreeMap<String, Vec<u8>>) {
    let drawn = files.iter().filter_map(|(name, content)| Some((graphics::page_file(name)?, content.clone()))).collect();
    let documents = files.iter().filter(|(name, _)| name.starts_with(EMBEDDED)).map(|(n, c)| (n.clone(), c.clone())).collect();
    (drawn, documents)
}

/// The project of `files` from its sections in `codec`.
fn round_trip(files: &Files, codec: Codec) -> (Project, Project) {
    let (from_files, _) = join(files).unwrap();
    let mut encoded_from = from_files.clone();
    let encoded = encode(&mut encoded_from, codec).unwrap().unwrap();
    assert!(encoded_from == from_files, "encoding leaves the project as it was");
    let (drawn, documents) = drawn_and_documents(files);
    let documents = documents.into_iter().filter(|(name, _)| encoded.documents.contains(name) || drawn.values().any(|d| super::super::named_embedded(d).contains(name))).collect();
    let sections: Vec<(&str, &[u8])> = encoded.sections.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    (decode(&sections, codec, &drawn, &documents).unwrap(), from_files)
}

/// The codecs of this build: MessagePack only with the feature `msgpack`.
fn codecs() -> Vec<Codec> {
    #[allow(unused_mut)]
    let mut codecs = vec![Codec::Json];
    #[cfg(feature = "msgpack")]
    codecs.push(Codec::MessagePack);
    codecs
}

#[test]
fn the_sections_of_every_example_decode_to_its_project_in_every_codec() {
    let mut with_files = demo_project();
    let id = with_files.new_id();
    let mut doc = Page::new(id, "8", "Data sheet", crate::model::PageKind::Document);
    *doc.graphics_mut().document_mut() = Some(Document::new("sheet.pdf", b"%PDF-1.4 test"));
    with_files.pages.push(doc);
    for prj in [demo_project(), with_files].into_iter().chain(EXAMPLES.iter().map(|e| (e.build)())) {
        let files = split(&prj).unwrap();
        for codec in codecs() {
            let (decoded, from_files) = round_trip(&files, codec);
            assert!(decoded == from_files, "{} in {codec:?}", prj.info.name);
        }
    }
}

#[test]
fn a_working_copy_keeps_its_counter_out_of_the_sections() {
    let mut prj = demo_project();
    prj.use_client(5);
    let next = prj.next_id;
    let encoded = encode(&mut prj, Codec::Json).unwrap().unwrap();
    assert_eq!(prj.next_id, next);
    let rest: Project = Codec::Json.decode(&encoded.sections[0].1).unwrap();
    assert_eq!(rest.next_id, Project::default().next_id);
    assert!(rest.pages.is_empty() && encoded.sections.len() == prj.pages.len() + 1);
}

#[test]
fn the_sections_hold_the_project_as_given_not_completed() {
    let mut prj = demo_project();
    prj.names = Default::default();
    assert!(!prj.device_ids_current());
    let given = encode(&mut prj.clone(), Codec::Json).unwrap().unwrap();
    let completed = encode(&mut prj.complete().into_owned(), Codec::Json).unwrap().unwrap();
    assert_ne!(given.sections[0].1, completed.sections[0].1, "the names the files lack are not added");
}

#[test]
fn a_project_whose_pages_share_an_id_has_no_sections() {
    let mut prj = demo_project();
    let twin = prj.pages[0].clone();
    prj.pages.push(twin);
    assert!(encode(&mut prj, Codec::Json).unwrap().is_none());
}

#[test]
fn a_section_that_does_not_decode_or_a_missing_document_is_an_error() {
    for codec in codecs() {
        let mut prj = demo_project();
        let encoded = encode(&mut prj, codec).unwrap().unwrap();
        let mut sections: Vec<(&str, &[u8])> = encoded.sections.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        sections[1].1 = &[0xc1];
        assert!(decode(&sections, codec, &BTreeMap::new(), &BTreeMap::new()).is_err(), "{codec:?}");
        assert!(decode(&sections[1..], codec, &BTreeMap::new(), &BTreeMap::new()).is_err(), "no rest in {codec:?}");
    }
    // An embedded file a section names that is not given.
    let mut prj = demo_project();
    let id = prj.new_id();
    let mut sheet = Page::new(id, "8", "Data sheet", crate::model::PageKind::Document);
    *sheet.graphics_mut().document_mut() = Some(Document::new("sheet.pdf", b"%PDF-1.4 test"));
    prj.pages.push(sheet);
    let files = split(&prj).unwrap();
    let (prj, _) = join(&files).unwrap();
    let (drawn, documents) = drawn_and_documents(&files);
    assert!(!documents.is_empty());
    let mut encoded_from = prj.clone();
    let encoded = encode(&mut encoded_from, Codec::Json).unwrap().unwrap();
    let sections: Vec<(&str, &[u8])> = encoded.sections.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    assert!(decode(&sections, Codec::Json, &drawn, &documents).is_ok());
    assert!(decode(&sections, Codec::Json, &drawn, &BTreeMap::new()).is_err(), "the embedded file is missing");
}

#[test]
fn page_files_with_graphics_of_their_own_are_told() {
    let prj = demo_project();
    let mut files = split(&prj).unwrap();
    assert!(fit(&files, &prj));
    let page = files.keys().find(|n| n.starts_with("pages/") && !n.ends_with(graphics::EXT)).unwrap().clone();
    let mut fields: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&files[&page]).unwrap();
    fields.insert("shapes".into(), serde_json::json!([]));
    files.insert(page, serde_json::to_vec(&fields).unwrap());
    assert!(!fit(&files, &prj));
}

#[test]
fn page_files_not_named_after_their_page_or_pages_in_the_index_are_told() {
    let prj = demo_project();
    let files = split(&prj).unwrap();
    // A page file renamed: its section would look for the graphics file of another name.
    let mut renamed = files.clone();
    let page = page_section(prj.pages[0].id);
    let content = renamed.remove(&page).unwrap();
    renamed.insert(format!("{PAGES}/renamed.json"), content);
    assert!(!fit(&renamed, &prj));
    // A page held in the index has no page file.
    let mut inline = files.clone();
    inline.remove(&page);
    assert!(!fit(&inline, &prj));
    // A page file of no page.
    let mut extra = files.clone();
    extra.insert(page_section(u64::MAX), b"{}".to_vec());
    assert!(!fit(&extra, &prj));
    // Two page files that hold each other's page: each would take the graphics file of the
    // other.
    let mut swapped = files;
    let other = page_section(prj.pages[1].id);
    let (first, second) = (swapped[&page].clone(), swapped[&other].clone());
    swapped.insert(page, second);
    swapped.insert(other, first);
    assert!(!fit(&swapped, &prj));
}

#[test]
fn a_page_section_names_its_page() {
    assert_eq!(page_id(&page_section(42)), Some(42));
    for name in ["pages/042.json", "pages/42.graphics.json", "pages/a/42.json", "pages/42", "data/42.json", "pages/+42.json"] {
        assert_eq!(page_id(name), None, "{name}");
    }
}

/// The measurement of plan 3.27 PR 2 (question 1): the sections of the benchmark plant in
/// named MessagePack against JSON, encoded and decoded on all threads, beside the open from
/// its files (`storage::join`). Release build, with the feature `msgpack` for MessagePack:
///
///     cargo test --release -p openecraft-core --features msgpack sections::tests::codecs_measured -- --ignored --nocapture
///
/// `OEC_CACHE_PAGES` sets the pages (5,000).
#[test]
#[ignore]
fn codecs_measured() {
    let pages = std::env::var("OEC_CACHE_PAGES").ok().and_then(|n| n.parse().ok()).unwrap_or(5_000);
    let prj = bench_project(pages, 7);
    let files = split(&prj).unwrap();
    let size: usize = files.values().map(Vec::len).sum();
    let at = Instant::now();
    let (from_files, _) = join(&files).unwrap();
    println!("{pages} pages, {} files, {} MB: join of the files {:?} ({} threads)", files.len(), size >> 20, at.elapsed(), threads());
    let (drawn, documents) = drawn_and_documents(&files);
    for codec in codecs() {
        let mut prj = from_files.clone();
        let at = Instant::now();
        let encoded = encode(&mut prj, codec).unwrap().unwrap();
        let encoding = at.elapsed();
        let bytes: usize = encoded.sections.iter().map(|(_, b)| b.len()).sum();
        let sections: Vec<(&str, &[u8])> = encoded.sections.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        let mut times = Vec::new();
        for _ in 0..3 {
            let at = Instant::now();
            let decoded = decode(&sections, codec, &drawn, &documents).unwrap();
            times.push(at.elapsed());
            assert!(decoded == from_files);
        }
        times.sort();
        println!("{codec:?}: {:.1} MB, encoded in {encoding:?}, decoded in {:?} (best of 3, {:?} median)", bytes as f64 / 1_048_576.0, times[0], times[1]);
    }
}
