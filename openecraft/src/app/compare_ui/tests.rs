use super::*;
// uses of the module
use crate::session::Session;
use openecraft_core::compare::changes::Kind;
use openecraft_core::compare::Item;
use openecraft_core::model::Project;
use openecraft_i18n::tr_fmt;

fn frame(session: &mut Session, st: &mut CompareUi) -> CompareOut {
    let ctx = egui::Context::default();
    let mut out = CompareOut::default();
    ctx.run_ui(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 700.))), ..Default::default() }, |ui| {
        out = compare_pane(session, st, "tester", ui);
    })
    .drop_without_applying_deltas();
    out
}

#[test]
fn the_pane_diffs_the_session_with_its_source_without_writing() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let mut other = session.prj.clone();
    other.pages.pop();
    let rev = session.history.rev;
    let mut st = CompareUi::default();
    assert_eq!(frame(&mut session, &mut st), CompareOut::default());
    assert!(st.diffs.is_empty());
    st.set_source("other".into(), other);
    assert_eq!(frame(&mut session, &mut st), CompareOut::default());
    assert!(!st.diffs.is_empty());
    assert_eq!(st.diff_rev, rev);
    assert_eq!(session.history.rev, rev);
}

fn project(session: &Session) -> Project {
    Project::clone(&session.prj)
}

/// Runs `f`, checks that it wrote one undo step that takes the project back exactly, and redoes it.
fn one_step<R>(session: &mut Session, f: impl FnOnce(&mut Session) -> R) -> R {
    let (before, rev) = (project(session), session.history.rev);
    let r = f(session);
    let after = project(session);
    assert_ne!(after, before, "the step changed the project");
    assert_eq!(session.history.rev, rev + 1, "one undo step");
    session.undo();
    assert_eq!(project(session), before);
    session.redo();
    assert_eq!(project(session), after);
    r
}

fn add(name: &str) -> Step {
    Step::AddCheckpoint { name: name.into(), date: "2026-12-07".into(), author: "tester".into(), description: "first".into() }
}

#[test]
fn drawing_twice_writes_nothing() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let mut other = session.prj.clone();
    other.pages.pop();
    let (rev, before) = (session.history.rev, project(&session));
    let mut st = CompareUi::default();
    st.set_source("other".into(), other);
    frame(&mut session, &mut st);
    st.checked.insert(st.diffs[0].item.clone());
    frame(&mut session, &mut st);
    frame(&mut session, &mut st);
    assert_eq!((session.history.rev, session.prj.writes()), (rev, 0));
    assert_eq!(project(&session), before);
}

#[test]
fn a_checkpoint_is_created_and_deleted_in_one_step_each() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let mut st = CompareUi::default();
    (st.checkpoint_name, st.checkpoint_description) = ("B1".into(), "first".into());
    let notice = one_step(&mut session, |s| compare_step(s, &mut st, add("B1"))).unwrap();
    assert_eq!(notice, Some(tr_fmt!("Checkpoint {} created", "B1")));
    let b = &session.prj.revisions[0];
    assert_eq!((b.name.as_str(), b.date.as_str(), b.author.as_str(), b.description.as_str()), ("B1", "2026-12-07", "tester", "first"));
    assert_eq!(b.state, openecraft_core::revision::State::Checkpoint);
    assert!(st.checkpoint_name.is_empty() && st.checkpoint_description.is_empty());
    one_step(&mut session, |s| compare_step(s, &mut st, Step::DeleteCheckpoint(0, "B1".into(), "2026-12-07".into()))).unwrap();
    assert!(session.prj.revisions.is_empty());
}

#[test]
fn a_refused_checkpoint_step_changes_nothing_and_keeps_the_fields() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let mut st = CompareUi::default();
    compare_step(&mut session, &mut st, add("B1")).unwrap();
    (st.checkpoint_name, st.checkpoint_description) = (" ".into(), "first".into());
    let (before, rev) = (project(&session), session.history.rev);
    for step in [add(" "), add("B1"), Step::DeleteCheckpoint(0, "other".into(), "2026-12-07".into()), Step::DeleteCheckpoint(3, "B1".into(), "2026-12-07".into())] {
        assert!(compare_step(&mut session, &mut st, step).is_err());
        assert_eq!(project(&session), before);
        assert_eq!(session.history.rev, rev, "no step recorded");
    }
    assert_eq!((st.checkpoint_name.as_str(), st.checkpoint_description.as_str()), (" ", "first"));
}

#[test]
fn taking_differences_over_is_one_step_with_the_message_of_the_take_over() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let mut other = session.prj.clone();
    let page = other.pages.pop().unwrap();
    let mut st = CompareUi::default();
    st.set_source("other".into(), other);
    frame(&mut session, &mut st);
    let items: Vec<Item> = st.diffs.iter().map(|d| d.item.clone()).collect();
    assert!(items.contains(&Item::Page(page.id)));
    st.checked.insert(items[0].clone());
    let n = items.len();
    let rev = st.diff_rev;
    let notice = one_step(&mut session, |s| compare_step(s, &mut st, Step::TakeOver(rev, items))).unwrap();
    assert_eq!(notice, Some(tr_fmt!("{} differences taken over", n)));
    assert!(st.checked.is_empty());
    assert!(session.prj.pages.iter().all(|p| p.id != page.id));
}

#[test]
fn a_take_over_of_differences_found_before_another_change_is_refused() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let mut other = session.prj.clone();
    other.pages.pop();
    let mut st = CompareUi::default();
    st.set_source("other".into(), other);
    frame(&mut session, &mut st);
    let item = st.diffs[0].item.clone();
    st.checked.insert(item.clone());
    let (rev, items) = (st.diff_rev, vec![item]);
    compare_step(&mut session, &mut st, add("B1")).unwrap();
    let (before, now) = (project(&session), session.history.rev);
    assert!(compare_step(&mut session, &mut st, Step::TakeOver(rev, items.clone())).is_err());
    assert_eq!((project(&session), session.history.rev), (before, now));
    assert!(st.checked.contains(&items[0]), "the ticks stay");
    st.source = None;
    let rev = st.diff_rev;
    assert!(compare_step(&mut session, &mut st, Step::TakeOver(rev, items)).is_err());
}

#[test]
fn a_tick_follows_its_difference_and_goes_when_the_difference_does() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let mut other = session.prj.clone();
    other.pages.pop();
    other.pages.pop();
    let mut st = CompareUi::default();
    st.set_source("other".into(), other);
    frame(&mut session, &mut st);
    let items: Vec<Item> = st.diffs.iter().map(|d| d.item.clone()).filter(|i| matches!(i, Item::Page(_))).collect();
    assert!(items.len() >= 2, "two pages only here");
    // Two rows ticked; then the project changes so that the first difference is gone and the others move up.
    let (gone, kept) = (items[0].clone(), items[1].clone());
    st.checked.insert(gone.clone());
    st.checked.insert(kept.clone());
    let Item::Page(id) = gone else { panic!("a page") };
    openecraft_panes::app::edit_copy(&mut session, "remove_page", |prj| {
        prj.pages.retain(|p| p.id != id);
        Ok(())
    })
    .unwrap();
    frame(&mut session, &mut st);
    assert!(!st.diffs.iter().any(|d| d.item == gone));
    assert_eq!(st.checked.iter().collect::<Vec<_>>(), [&kept], "the tick of the gone difference is dropped, the other stays on its own");
    // A take-over built before the change still names the gone one: refused, nothing taken over.
    let (before, rev) = (project(&session), session.history.rev);
    let rev_now = st.diff_rev;
    assert!(compare_step(&mut session, &mut st, Step::TakeOver(rev_now, vec![gone])).is_err());
    assert_eq!((project(&session), session.history.rev), (before, rev));
}

#[test]
fn a_renamed_device_is_one_changed_row_whose_tick_takes_both_names() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let other = project(&session);
    let tag = other.devices.keys().find(|t| other.device_id(t).is_some()).unwrap().clone();
    let device = other.device_id(&tag);
    openecraft_panes::app::edit_copy(&mut session, "rename_device", |prj| {
        openecraft_core::ops::rename_device(prj, &tag, "-Q99");
        Ok(())
    })
    .unwrap();
    let mut st = CompareUi::default();
    st.set_source("other".into(), other);
    frame(&mut session, &mut st);
    assert_eq!(st.diff_rev, session.history.rev);
    // Records from the source to the project: the old tag is the source's, the new one the project's.
    assert!(!st.changes.iter().any(|c| c.object == "Device" && c.kind != Kind::Changed), "{:?}", st.changes);
    let rows = st.rows();
    let renamed: Vec<&(Row, &[Item])> = rows.iter().filter(|(r, _)| matches!(r, Row::Object(c) if c[0].object == "Device" && c[0].id == device)).collect();
    assert_eq!(renamed.len(), 1, "one row for the device");
    let (Row::Object(records), items) = renamed[0] else { unreachable!() };
    assert!(records.iter().all(|c| c.kind == Kind::Changed));
    assert!(records.iter().any(|c| c.property == "Device tag" && c.old == tag && c.new == "-Q99"), "{records:?}");
    assert!(items.contains(&Item::Device(tag.clone())) && items.contains(&Item::Device("-Q99".into())), "{items:?}");
}

#[test]
fn the_comparison_runs_as_a_job_that_can_be_stopped() {
    use openecraft_jobs::{Runner, Work};
    use std::sync::{Arc, Mutex};
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let mut other = project(&session);
    other.pages.pop();
    let queue: Arc<Mutex<Vec<Work>>> = Arc::default();
    let q = queue.clone();
    let mut st = CompareUi::default();
    st.runner = Some(Runner::new(move |w| q.lock().unwrap().push(w), || {}));
    st.set_source("other".into(), other);
    frame(&mut session, &mut st);
    assert!(st.progress().is_some(), "running");
    assert!(st.diffs.is_empty() && st.diff_rev != session.history.rev);
    st.stop();
    let work = queue.lock().unwrap().pop().unwrap();
    work();
    frame(&mut session, &mut st);
    assert!(st.progress().is_none());
    assert_eq!(st.stopped(), Some(""));
    assert!(st.diffs.is_empty());
    assert!(queue.lock().unwrap().is_empty(), "a stopped comparison is not started again by itself");
    let rev = st.diff_rev;
    assert!(compare_step(&mut session, &mut st, Step::TakeOver(rev, Vec::new())).is_err(), "nothing to take over from a stopped comparison");
    // Started again, it runs to the end, the records one kind of object after the other.
    st.compare_again();
    frame(&mut session, &mut st);
    let work = queue.lock().unwrap().pop().unwrap();
    work();
    frame(&mut session, &mut st);
    assert_eq!((st.stopped(), st.diff_rev), (None, session.history.rev));
    assert!(!st.diffs.is_empty() && st.changes.iter().any(|c| c.object == "Page" && c.kind == Kind::Added));
}

#[test]
fn taking_a_moved_symbol_over_moves_it_back() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let other = project(&session);
    let (from, to) = (1, 2);
    let at = other.pages[from].symbols.iter().position(|s| !s.is_placement()).unwrap();
    let symbol = other.pages[from].symbols[at].id;
    openecraft_panes::app::edit_copy(&mut session, "move_symbol", |prj| {
        let sym = prj.pages[from].symbols.remove(at);
        prj.pages[to].symbols.push(sym);
        Ok(())
    })
    .unwrap();
    let mut st = CompareUi::default();
    st.set_source("other".into(), other.clone());
    frame(&mut session, &mut st);
    let rows = st.rows();
    let moved = rows.iter().find(|(r, _)| matches!(r, Row::Object(c) if c[0].kind == Kind::Moved && c[0].id == Some(symbol))).expect("a moved row");
    let items = moved.1.to_vec();
    assert!(items.contains(&Item::Page(other.pages[from].id)) && items.contains(&Item::Page(other.pages[to].id)), "{items:?}");
    let rev = st.diff_rev;
    compare_step(&mut session, &mut st, Step::TakeOver(rev, items)).unwrap();
    // The symbol is back on its page (taken over with a new id, as its page comes before the one it left).
    let count = |prj: &Project, i: usize| prj.pages[i].symbols.len();
    assert_eq!((count(&session.prj, from), count(&session.prj, to)), (count(&other, from), count(&other, to)));
}

#[test]
fn a_symbol_moved_and_changed_is_one_row_that_takes_both_pages_over() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let other = project(&session);
    let (from, to) = (1, 2);
    let at = other.pages[from].symbols.iter().position(|s| !s.is_placement()).unwrap();
    let symbol = other.pages[from].symbols[at].id;
    openecraft_panes::app::edit_copy(&mut session, "move_symbol", |prj| {
        let mut sym = prj.pages[from].symbols.remove(at);
        sym.pos.x += 10.0;
        prj.pages[to].symbols.push(sym);
        Ok(())
    })
    .unwrap();
    let mut st = CompareUi::default();
    st.set_source("other".into(), other.clone());
    frame(&mut session, &mut st);
    assert!(st.changes.iter().any(|c| c.kind == Kind::Changed && c.id == Some(symbol) && c.property == "Position"), "{:?}", st.changes);
    let rows = st.rows();
    let of_symbol: Vec<&(Row, &[Item])> = rows.iter().filter(|(r, _)| matches!(r, Row::Object(c) if c[0].id == Some(symbol))).collect();
    assert_eq!(of_symbol.len(), 1, "the move and the changed position are one row");
    let (Row::Object(records), items) = of_symbol[0] else { unreachable!() };
    assert_eq!(records[0].kind, Kind::Moved);
    assert!(records.iter().any(|c| c.property == "Position"), "{records:?}");
    assert!(items.contains(&Item::Page(other.pages[from].id)) && items.contains(&Item::Page(other.pages[to].id)), "{items:?}");
    // Taken over, the symbol is back on its page, not gone from the project.
    let items = items.to_vec();
    let rev = st.diff_rev;
    compare_step(&mut session, &mut st, Step::TakeOver(rev, items)).unwrap();
    let count = |prj: &Project, i: usize| prj.pages[i].symbols.len();
    assert_eq!((count(&session.prj, from), count(&session.prj, to)), (count(&other, from), count(&other, to)));
}

#[test]
fn the_rows_follow_the_comparison() {
    let mut session = Session::new(openecraft_core::sample::demo_project(), None);
    let mut other = project(&session);
    other.pages.pop();
    let mut st = CompareUi::default();
    st.set_source("other".into(), other);
    frame(&mut session, &mut st);
    let n = st.rows().len();
    assert!(n > 0);
    frame(&mut session, &mut st);
    assert_eq!(st.rows().len(), n, "drawn again, the same rows");
    // Rows kept from one comparison are not shown for the next.
    st.set_source("same".into(), project(&session));
    assert!(st.rows().is_empty());
    frame(&mut session, &mut st);
    assert!(st.rows().is_empty(), "no differences to the same project");
}
