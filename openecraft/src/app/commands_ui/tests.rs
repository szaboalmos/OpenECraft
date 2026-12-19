use super::*;
// uses of the module

#[test]
fn commands_in_settings_keep_the_window_contents_open() {
    let ctx = egui::Context::default();
    let mut open = true;
    for frame in 0..4 {
        ctx.run_ui(egui::RawInput { time: Some(frame as f64), ..Default::default() }, |ui| {
            let response = egui::Window::new(tr("Settings")).collapsible(false).open(&mut open).show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr("Updates"));
                    close_command_menu(ui);
                    assert!(!ui.will_parent_close());
                });
            }).unwrap();
            assert!(response.inner.is_some(), "Settings lost its contents in frame {frame}");
        }).textures_delta.clear();
        assert!(open);
    }
}

#[test]
fn commands_in_menus_still_close_the_menu() {
    let ctx = egui::Context::default();
    let mut open = true;
    let mut shown = false;
    ctx.run_ui(egui::RawInput::default(), |ui| {
        let button = ui.button(tr("Help"));
        egui::Popup::menu(&button).open_bool(&mut open).show(|ui| {
            shown = true;
            ui.horizontal(|ui| {
                close_command_menu(ui);
                assert!(ui.will_parent_close());
            });
        });
    }).textures_delta.clear();
    assert!(shown);
    assert!(!open);
}

#[test]
fn home_paste_keeps_the_coordinates_on_another_page_and_in_another_project() {
    use openecraft_core::model::{PageKind, Wire};
    let ctx = egui::Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    let blank = || {
        let mut prj = Project::default();
        ops::add_page(&mut prj, PageKind::Schematic, 1);
        prj
    };
    let (a, b) = (openecraft_core::geom::p(100.0, 100.0), openecraft_core::geom::p(100.0, 140.0));
    let mut prj = blank();
    prj.pages[0].wires.push(Wire { id: 500, a, b, ..Default::default() });
    prj.fix_next_id();
    app.replace_project(prj, None);
    app.active_doc = Pane::Page;
    app.session.page = 0;
    app.editor.selection = std::collections::BTreeSet::from([500]);
    app.exec(&ctx, Cmd::Copy);
    let wires = |app: &App, page: usize| app.session.prj.pages[page].wires.iter().map(|w| (w.a, w.b)).collect::<Vec<_>>();
    app.session.page = 1;
    app.exec(&ctx, Cmd::Paste);
    assert_eq!(wires(&app, 1), [(a, b)]);
    // Its first page has the id of the page copied from, but it is another page.
    let other = blank();
    let copied_from = app.session.prj.pages[0].id;
    assert_eq!(other.pages[0].id, copied_from);
    app.replace_project(other, None);
    app.session.page = 0;
    app.exec(&ctx, Cmd::Paste);
    assert_eq!(wires(&app, 0), [(a, b)]);
}

#[test]
fn undo_analyses_the_project_before_the_panes_read_it() {
    use openecraft_core::installation as inst;
    let ctx = egui::Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.replace_project(openecraft_core::sample::example("electrical_room").expect("example"), None);
    app.session.refresh(&app.plugins, false);
    while app.session.opening().is_some() {
        app.session.opening_shown();
        app.session.refresh(&app.plugins, false);
    }
    // A socket outlet put into a room and into the schematic of a circuit.
    let breaker = inst::breakers(&app.session.prj, &app.session.analysis.netlist).into_iter().next().expect("breaker").tag;
    {
        let mut prj = app.session.prj.test_edit();
        let ri = prj.layout.enclosures.iter().position(|e| e.is_room()).expect("room");
        let (lo, _) = openecraft_core::panel::bounds(&openecraft_core::panel::outline(&prj.layout.enclosures[ri]));
        let q = openecraft_core::panel::site_poses(&prj)[ri].apply([lo[0] + 10.0, 0.0, lo[1] + 1000.0]);
        let id = inst::place_at(&mut prj, ri, "GEN.SOCKET-F-UP", [q[0], q[2]], None).expect("placed");
        inst::into_schematic(&mut prj, &breaker, id, &inst::Options::default()).expect("in the schematic");
    }
    app.session.commit(true);
    app.session.refresh(&app.plugins, false);
    app.run(&ctx, Cmd::Undo);
    let an = &app.session.analysis;
    inst::circuits(&app.session.prj, &an.netlist, &an.connections, None);
    app.run(&ctx, Cmd::Redo);
    let an = &app.session.analysis;
    inst::circuits(&app.session.prj, &an.netlist, &an.connections, None);
}

#[test]
fn undo_from_the_ribbon_leaves_the_device_index_to_the_next_frame() {
    use openecraft_core::installation as inst;
    let ctx = egui::Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.replace_project(openecraft_core::sample::example("electrical_room").expect("example"), None);
    app.session.refresh(&app.plugins, false);
    while app.session.opening().is_some() {
        app.session.opening_shown();
        app.session.refresh(&app.plugins, false);
    }
    let devices = |app: &App| app.session.index.devices.keys().cloned().collect::<Vec<String>>();
    let before = devices(&app);
    let breaker = inst::breakers(&app.session.prj, &app.session.analysis.netlist).into_iter().next().expect("breaker").tag;
    {
        let mut prj = app.session.prj.test_edit();
        let ri = prj.layout.enclosures.iter().position(|e| e.is_room()).expect("room");
        let (lo, _) = openecraft_core::panel::bounds(&openecraft_core::panel::outline(&prj.layout.enclosures[ri]));
        let q = openecraft_core::panel::site_poses(&prj)[ri].apply([lo[0] + 10.0, 0.0, lo[1] + 1000.0]);
        let id = inst::place_at(&mut prj, ri, "GEN.SOCKET-F-UP", [q[0], q[2]], None).expect("placed");
        inst::into_schematic(&mut prj, &breaker, id, &inst::Options::default()).expect("in the schematic");
    }
    app.session.commit(true);
    app.session.refresh(&app.plugins, false);
    let placed = devices(&app);
    assert_ne!(before, placed);
    // As in `ui`: the index is held while the ribbon runs the command, put back after.
    let frame =|app: &mut App, cmd| {
        let idx = std::mem::take(&mut app.session.index);
        app.run(&ctx, cmd);
        app.session.index = idx;
        app.session.refresh(&app.plugins, false);
    };
    frame(&mut app, Cmd::Undo);
    assert_eq!(devices(&app), before);
    frame(&mut app, Cmd::Redo);
    assert_eq!(devices(&app), placed);
}

/// An app with the demo project whose page editor has a view to go back to.
fn app_with_a_view_left() -> (App, egui::Context) {
    let ctx = egui::Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.replace_project(openecraft_core::sample::demo_project(), None);
    app.active_doc = Pane::Page;
    app.session.page = 0;
    app.editor.fit_pending = false;
    app.editor.track_view(&app.session.prj, 0, 0.0);
    app.editor.zoom *= 2.0;
    app.editor.track_view(&app.session.prj, 0, 1.0);
    assert!(app.cmd_enabled(Cmd::ViewBack));
    (app, ctx)
}

/// A key pressed while the text field `hello world` has the keyboard with its cursor at
/// `at`: the text and the cursor after it.
fn typed_key(app: &mut App, ctx: &egui::Context, key: egui::Key, modifiers: egui::Modifiers, at: usize) -> (String, usize) {
    use egui::text::{CCursor, CCursorRange, CharIndex};
    use egui::text_edit::TextEditState;
    let id = egui::Id::unique("typed");
    let mut text = String::from("hello world");
    let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)));
    ctx.run_ui(egui::RawInput { screen_rect: screen, ..Default::default() }, |ui| {
        ui.add(egui::TextEdit::singleline(&mut text).id(id)).request_focus();
    })
    .textures_delta
    .clear();
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(CharIndex(at)))));
    state.store(ctx, id);
    let event = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let input = egui::RawInput { screen_rect: screen, events: vec![egui::Event::ModifiersChanged(modifiers), event], ..Default::default() };
    ctx.run_ui(input, |ui| {
        app.command_keys(ui.ctx());
        ui.add(egui::TextEdit::singleline(&mut text).id(id));
    })
    .textures_delta
    .clear();
    let cursor = TextEditState::load(ctx, id).and_then(|s| s.cursor.char_range()).expect("cursor");
    (text, cursor.primary.index.0)
}

#[test]
fn view_back_leaves_alt_left_to_a_text_field_with_the_keyboard() {
    let (mut app, ctx) = app_with_a_view_left();
    let zoom = app.editor.zoom;
    let (_, cursor) = typed_key(&mut app, &ctx, egui::Key::ArrowLeft, egui::Modifiers::ALT, 11);
    assert_eq!(cursor, 6, "a word to the left");
    assert_eq!(app.editor.zoom, zoom);
    assert!(!app.editor.can_step_view(&app.session.prj, true), "no step was made");
}

#[test]
fn delete_completely_leaves_ctrl_delete_to_a_text_field_with_the_keyboard() {
    let (mut app, ctx) = app_with_a_view_left();
    let id = app.session.prj.pages.iter().flat_map(|p| &p.symbols).map(|s| s.id).next().expect("a symbol");
    let page = app.session.prj.pages.iter().position(|p| p.symbols.iter().any(|s| s.id == id)).unwrap();
    app.session.page = page;
    app.editor.selection = std::collections::BTreeSet::from([id]);
    assert!(app.cmd_enabled(Cmd::DeleteCompletely));
    let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
    let (text, _) = typed_key(&mut app, &ctx, egui::Key::Delete, ctrl, 0);
    assert!(!text.starts_with("hello"), "the next word went: {text:?}");
    assert!(app.session.prj.pages[page].symbols.iter().any(|s| s.id == id), "the device stays");
}

#[test]
fn ctrl_delete_still_deletes_completely_while_a_checkbox_has_the_keyboard() {
    let (mut app, ctx) = app_with_a_view_left();
    let id = app.session.prj.pages.iter().flat_map(|p| &p.symbols).map(|s| s.id).next().expect("a symbol");
    let page = app.session.prj.pages.iter().position(|p| p.symbols.iter().any(|s| s.id == id)).unwrap();
    app.session.page = page;
    app.editor.selection = std::collections::BTreeSet::from([id]);
    let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)));
    let mut on = false;
    ctx.run_ui(egui::RawInput { screen_rect: screen, ..Default::default() }, |ui| {
        ui.checkbox(&mut on, tr("Grid")).request_focus();
    })
    .textures_delta
    .clear();
    let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
    let event = egui::Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: ctrl };
    let input = egui::RawInput { screen_rect: screen, events: vec![egui::Event::ModifiersChanged(ctrl), event], ..Default::default() };
    ctx.run_ui(input, |ui| {
        assert!(ui.ctx().egui_wants_keyboard_input() && !ui.ctx().text_edit_focused());
        app.command_keys(ui.ctx());
        ui.checkbox(&mut on, tr("Grid"));
    })
    .textures_delta
    .clear();
    assert!(!app.session.prj.pages[page].symbols.iter().any(|s| s.id == id), "no text field: the device went");
}

#[test]
fn view_back_waits_while_the_panel_layout_is_worked_in() {
    let (mut app, ctx) = app_with_a_view_left();
    app.active_doc = Pane::LayoutView;
    let workspace = app.workspace;
    assert!(!app.cmd_enabled(Cmd::ViewBack));
    app.run(&ctx, Cmd::ViewBack);
    assert_eq!((app.active_doc, app.workspace, app.session.page), (Pane::LayoutView, workspace, 0));
    assert!(!app.editor.can_step_view(&app.session.prj, true), "no step was made");
}

/// A frame of the second page (pane 1) on page `i`, as its draw records it.
fn draw_second(app: &mut App, i: usize, t: f64) {
    let slot = app.views.slots.iter_mut().find(|s| s.view == 1).expect("second page");
    slot.editor.fit_pending = false;
    slot.editor.track_view(&app.session.prj, i, t);
}

/// The demo project with its page frozen on page 0, which sent two cross references
/// to the second page: to page 1, then to page 2.
fn frozen_page_with_two_jumps() -> (App, egui::Context) {
    let ctx = egui::Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.replace_project(openecraft_core::sample::demo_project(), None);
    app.active_doc = Pane::Page;
    app.session.page = 0;
    app.editor.fit_pending = false;
    app.editor.track_view(&app.session.prj, 0, 0.0);
    assert!(!app.cmd_enabled(Cmd::ViewBack));
    app.run(&ctx, Cmd::FreezePage);
    app.goto(1, 0);
    draw_second(&mut app, 1, 3.0);
    app.goto(2, 0);
    draw_second(&mut app, 2, 4.0);
    assert_eq!(app.session.page, 0, "the frozen page stays");
    (app, ctx)
}

fn page_of_second(app: &App) -> Option<u64> {
    app.views_to_store().into_iter().find(|s| s.0 == 1).map(|s| s.1)
}

#[test]
fn view_back_acts_on_the_page_pane_a_frozen_page_sent_a_cross_reference_to() {
    let (mut app, ctx) = frozen_page_with_two_jumps();
    app.views.slots.iter_mut().find(|s| s.view == 1).unwrap().editor.selection.insert(1);
    // View back undoes the jump in the second page, not in the frozen one.
    assert!(app.cmd_enabled(Cmd::ViewBack));
    app.run(&ctx, Cmd::ViewBack);
    assert_eq!(app.session.page, 0);
    assert_eq!(page_of_second(&app), Some(app.session.prj.pages[1].id));
    assert!(app.views.slots.iter().find(|s| s.view == 1).unwrap().editor.selection.is_empty(), "another page: nothing selected");
    draw_second(&mut app, 1, 5.0);
    assert!(app.cmd_enabled(Cmd::ViewForward));
    // Working in another page pane ends it: the frozen page has no view to go back to.
    assert_eq!(app.enter_page_view(Pane::PageView(1), true), None);
    assert_eq!(app.enter_page_view(Pane::Page, true), None);
    assert_eq!(app.views.state.focus, 0);
    assert!(!app.cmd_enabled(Cmd::ViewBack) && !app.cmd_enabled(Cmd::ViewForward));
}

#[test]
fn view_back_leaves_a_closed_second_page_closed() {
    let (mut app, ctx) = frozen_page_with_two_jumps();
    crate::dock::close(&mut app.dock, Pane::PageView(1));
    assert!(!app.cmd_enabled(Cmd::ViewBack), "the frozen page has no view to go back to");
    app.run(&ctx, Cmd::ViewBack);
    assert!(crate::dock::find(&app.dock, Pane::PageView(1)).is_none());
    assert_eq!(page_of_second(&app), Some(app.session.prj.pages[2].id));
}

#[test]
fn a_page_turned_in_the_frozen_page_takes_view_back_again() {
    let (mut app, ctx) = frozen_page_with_two_jumps();
    app.run(&ctx, Cmd::NextPage);
    // Its frame: the page worked in records the turn.
    app.editor.track_view(&app.session.prj, app.session.page, 5.0);
    app.leave_page_view(None);
    app.run(&ctx, Cmd::ViewBack);
    assert_eq!(app.session.page, 0, "the frozen page went back");
    assert_eq!(page_of_second(&app), Some(app.session.prj.pages[2].id), "the second page stays");
}

#[test]
fn view_back_in_the_window_of_another_project_acts_on_its_own_page() {
    let (mut app, ctx) = frozen_page_with_two_jumps();
    app.open_project_window(openecraft_core::sample::demo_project(), None);
    let n = *app.projects.ids().last().unwrap();
    app.activate(n);
    app.active_doc = Pane::Project(n);
    assert!(!app.cmd_enabled(Cmd::ViewBack), "its page has no view left; the jumps of the main project are not its own");
    app.editor.fit_pending = false;
    app.editor.track_view(&app.session.prj, 0, 0.0);
    app.editor.zoom *= 2.0;
    app.editor.track_view(&app.session.prj, 0, 1.0);
    assert!(app.cmd_enabled(Cmd::ViewBack));
    app.run(&ctx, Cmd::ViewBack);
    assert!(app.editor.can_step_view(&app.session.prj, true), "its own page stepped back");
    app.activate(crate::projects::MAIN);
    assert_eq!(page_of_second(&app), Some(app.session.prj.pages[2].id), "the second page of the main project stays");
}

fn app_with(prj: Project) -> (App, egui::Context) {
    let ctx = egui::Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.session = crate::session::Session::new(prj, None);
    app.closed = false;
    (app, ctx)
}

fn snapshot(app: &App) -> Project {
    Project::clone(&app.session.prj)
}

fn errors(app: &App) -> Vec<String> {
    app.messages.iter().filter(|m| m.level == crate::style::Level::Error).map(|m| m.text.clone()).collect()
}

/// Checks that `f` changed the project as one undo step named `command` whose undo and redo are exact.
fn one_named_step(app: &mut App, command: &str, f: impl FnOnce(&mut App)) {
    let (before, rev) = (snapshot(app), app.session.history.rev);
    app.messages.clear();
    f(app);
    assert_eq!(errors(app), Vec::<String>::new(), "{command}");
    let after = snapshot(app);
    assert_ne!(after, before, "{command} changed nothing");
    assert_eq!(app.session.history.rev, rev + 1, "{command}: one undo step");
    assert_eq!(app.session.history.log().entries().last().unwrap().txn.command, command);
    app.session.undo();
    assert_eq!(snapshot(app), before, "{command}: undo");
    app.session.redo();
    assert_eq!(snapshot(app), after, "{command}: redo");
}

/// Checks that `f` told an error and changed nothing, not even by a step.
fn changes_nothing(app: &mut App, what: &str, f: impl FnOnce(&mut App)) {
    let (before, rev, writes) = (snapshot(app), app.session.history.rev, app.session.prj.writes());
    app.messages.clear();
    f(app);
    assert!(!errors(app).is_empty(), "{what}: no error told");
    assert!(snapshot(app) == before && app.session.history.rev == rev && app.session.prj.writes() == writes, "{what} changed the project");
}

/// Checks that `f` neither changed the project nor made a step.
fn no_step(app: &mut App, what: &str, f: impl FnOnce(&mut App)) {
    let (before, rev) = (snapshot(app), app.session.history.rev);
    f(app);
    assert!(snapshot(app) == before && app.session.history.rev == rev, "{what} made a step");
}

fn blank_page(prj: &mut Project) -> usize {
    let at = prj.pages.len();
    ops::add_page(prj, PageKind::Schematic, at)
}

#[test]
fn the_page_commands_are_one_named_step_each() {
    let (mut app, ctx) = app_with(openecraft_core::sample::demo_project());
    app.session.page = 0;
    one_named_step(&mut app, "add_subpage", |app| app.exec(&ctx, Cmd::NewSubPage));
    assert_eq!(app.session.page, 1, "the sub-page is shown");
    let id = app.session.prj.pages[1].id;
    one_named_step(&mut app, "move_page", |app| app.exec(&ctx, Cmd::MovePageDown));
    assert_eq!(app.session.prj.pages[app.session.page].id, id, "the page moved is still shown");
    one_named_step(&mut app, "move_page", |app| app.exec(&ctx, Cmd::MovePageUp));
    one_named_step(&mut app, "move_page", |app| app.exec(&ctx, Cmd::MovePageDown));
    one_named_step(&mut app, "sort_pages", |app| app.exec(&ctx, Cmd::SortPages));
    assert_eq!(app.session.prj.pages[app.session.page].id, id, "the page sorted is still shown");
    no_step(&mut app, "sorting sorted pages", |app| app.exec(&ctx, Cmd::SortPages));
    let pages = app.session.prj.pages.len();
    one_named_step(&mut app, "delete_page", |app| app.delete_page(&ctx, 1));
    assert_eq!(app.session.prj.pages.len(), pages - 1);
}

#[test]
fn a_refused_page_command_changes_nothing() {
    let (mut app, ctx) = app_with(openecraft_core::sample::demo_project());
    // A released page.
    app.session.prj.test_edit().pages[1].locked = true;
    app.session = crate::session::Session::new(snapshot(&app), None);
    changes_nothing(&mut app, "deleting a released page", |app| app.delete_page(&ctx, 1));
    // The last page.
    let mut prj = openecraft_core::sample::demo_project();
    prj.pages.truncate(1);
    let (mut app, ctx) = app_with(prj);
    changes_nothing(&mut app, "deleting the last page", |app| app.delete_page(&ctx, 0));
}

/// The demo whose pages are changed by `f`, in the reverse order, with the wires of a page of symbols taken away;
/// that page.
fn demo_with(f: impl FnOnce(&mut Project)) -> (Project, usize) {
    let mut prj = openecraft_core::sample::demo_project();
    f(&mut prj);
    prj.pages.reverse();
    let page = prj.pages.iter().position(|pg| !pg.symbols.is_empty() && !pg.wires.is_empty()).unwrap();
    prj.pages[page].wires.clear();
    (prj, page)
}

#[test]
fn sorting_deleting_and_connecting_address_the_page_by_its_place_as_before() {
    let projects = [
        ("repeated ids", demo_with(|prj| prj.pages.iter_mut().for_each(|pg| pg.id = 0))),
        ("a name used twice", demo_with(|prj| prj.pages[1].name = prj.pages[0].name.clone())),
        ("a name with a blank", demo_with(|prj| prj.pages[0].name = "3 ".into())),
    ];
    for (what, (prj, page)) in projects {
        let (mut app, ctx) = app_with(prj);
        app.session.page = page;
        app.editor.selection = app.session.prj.pages[page].symbols.iter().map(|s| s.id).collect();
        one_named_step(&mut app, "autoconnect", |app| app.exec(&ctx, Cmd::AutoConnectSelection));
        app.session.page = 0;
        one_named_step(&mut app, "sort_pages", |app| app.exec(&ctx, Cmd::SortPages));
        let pages = app.session.prj.pages.len();
        one_named_step(&mut app, "delete_page", |app| app.delete_page(&ctx, 1));
        assert_eq!(app.session.prj.pages.len(), pages - 1, "{what}");
    }
}

/// A blank page with two pieces of a wire in a line, two symbols whose ends face each other, and a connection
/// definition on the wire.
fn drawing_project() -> (Project, usize) {
    let mut prj = openecraft_core::sample::demo_project();
    let page = blank_page(&mut prj);
    let p = openecraft_core::geom::p;
    let pg = &mut prj.pages[page];
    pg.wires.push(Wire { id: 9001, a: p(40.0, 200.0), b: p(80.0, 200.0), ..Default::default() });
    pg.wires.push(Wire { id: 9002, a: p(80.0, 200.0), b: p(120.0, 200.0), ..Default::default() });
    pg.conn_defs.push(ConnDef { id: 9003, pos: p(60.0, 200.0), color: "RD".into(), ..Default::default() });
    prj.fix_next_id();
    (prj, page)
}

#[test]
fn the_drawing_commands_are_one_named_step_each() {
    let (prj, page) = drawing_project();
    let (mut app, ctx) = app_with(prj);
    app.session.page = page;
    app.active_doc = Pane::Page;
    one_named_step(&mut app, "set_wire_colors", |app| app.exec(&ctx, Cmd::WireColours));
    one_named_step(&mut app, "apply_connection_definitions", |app| app.exec(&ctx, Cmd::ApplyConnDefs));
    one_named_step(&mut app, "join_collinear", |app| app.exec(&ctx, Cmd::JoinCollinear));
    no_step(&mut app, "joining joined wires", |app| app.exec(&ctx, Cmd::JoinCollinear));
    // A symbol of the demo turned and mirrored.
    let page = app.session.prj.pages.iter().position(|pg| !pg.symbols.is_empty()).unwrap();
    app.session.page = page;
    app.editor.selection = std::collections::BTreeSet::from([app.session.prj.pages[page].symbols[0].id]);
    one_named_step(&mut app, "rotate", |app| app.exec(&ctx, Cmd::Rotate));
    one_named_step(&mut app, "mirror", |app| app.exec(&ctx, Cmd::Mirror));
    // The symbols of a page of the demo with its wires taken away: connected again.
    let (mut app, ctx) = app_with(openecraft_core::sample::demo_project());
    let page = app.session.prj.pages.iter().position(|pg| !pg.symbols.is_empty() && !pg.wires.is_empty()).unwrap();
    app.session.prj.test_edit().pages[page].wires.clear();
    app.session = crate::session::Session::new(snapshot(&app), None);
    app.session.page = page;
    app.editor.selection = app.session.prj.pages[page].symbols.iter().map(|s| s.id).collect();
    one_named_step(&mut app, "autoconnect", |app| app.exec(&ctx, Cmd::AutoConnectSelection));
}

#[test]
fn a_refused_drawing_command_changes_nothing() {
    let (prj, page) = drawing_project();
    let (mut app, ctx) = app_with(prj);
    app.session.page = page;
    app.editor.selection = std::collections::BTreeSet::from([9001]);
    // The plugin switched off.
    app.plugins.set_enabled("potentials", false);
    assert!(app.plugins.command("set_wire_colors").is_none());
    changes_nothing(&mut app, "switching the wire colours", |app| app.exec(&ctx, Cmd::WireColours));
    // A protected symbol refuses the steps written on a copy.
    let mut prj = openecraft_core::sample::demo_project();
    let page = prj.pages.iter().position(|pg| !pg.symbols.is_empty()).unwrap();
    let id = prj.pages[page].symbols[0].id;
    prj.protection.objects.insert(id, openecraft_core::model::protection::Source::Manual);
    let (mut app, ctx) = app_with(prj);
    app.session.page = page;
    app.editor.selection = std::collections::BTreeSet::from([id]);
    // The session takes the edit of the protected object back and the reason is told.
    for cmd in [Cmd::Rotate, Cmd::Mirror] {
        let before = snapshot(&app);
        app.messages.clear();
        app.exec(&ctx, cmd);
        assert_eq!(snapshot(&app), before, "{cmd:?} changed a protected symbol");
        assert!(!errors(&app).is_empty(), "{cmd:?}: no reason told");
    }
}

#[test]
fn the_model_view_commands_are_one_named_step_each() {
    let mut prj = openecraft_core::sample::demo_project();
    let id = prj.layout.enclosures[0].id;
    let at = prj.pages.len();
    let page = ops::add_page(&mut prj, PageKind::Model(id), at);
    let (mut app, ctx) = app_with(prj);
    app.session.page = page;
    one_named_step(&mut app, "set_model_view", |app| app.exec(&ctx, Cmd::ModelViewSection));
    assert!(app.session.prj.pages[page].model.section.is_some());
    one_named_step(&mut app, "set_model_view", |app| app.exec(&ctx, Cmd::ModelViewExplode));
    assert!(app.session.prj.pages[page].model.explode > 0.0);
}

#[test]
fn the_layout_commands_are_one_named_step_each() {
    let (mut app, ctx) = app_with(openecraft_core::sample::demo_project());
    // Cut in the panel layout: the item is on the clipboard.
    app.active_doc = Pane::LayoutView;
    app.panel_ui.enclosure = 0;
    let item = app.session.prj.layout.enclosures[0].items.iter().find(|i| i.kind != openecraft_core::panel::ItemKind::Device).unwrap().id;
    app.panel_ui.selection = std::collections::BTreeSet::from([item]);
    one_named_step(&mut app, "cut", |app| app.exec(&ctx, Cmd::Cut));
    assert!(app.panel_ui.clip.is_some() && app.panel_ui.selection.is_empty());
    no_step(&mut app, "cutting nothing", |app| app.exec(&ctx, Cmd::Cut));
    // A new room is shown.
    let rooms = app.session.prj.layout.enclosures.len();
    one_named_step(&mut app, "add_room", |app| app.exec(&ctx, Cmd::NewRoom));
    assert_eq!(app.panel_ui.enclosure, rooms);
    // The covers of a project that has panels with one.
    // A Striebel & John cabinet with a distribution panel in its field grid.
    let mut prj = openecraft_core::sample::demo_project();
    prj.parts.push(openecraft_core::parts::bundled::load("striebel_john").unwrap().parts.into_iter().find(|p| p.number == "SJ.2CPX052032R9999").unwrap());
    let (mut app, ctx) = app_with(prj);
    let run = |app: &mut App, name: &str, args: serde_json::Value| super::super::plugins_ui::run_named(&mut app.session, &app.plugins, name, args).unwrap();
    run(&mut app, "add_enclosure", serde_json::json!({ "name": "+Z1", "part": "SJ.2CPX052032R9999" }));
    run(&mut app, "place_accessory", serde_json::json!({ "enclosure": "+Z1", "part": "SJ.2CPX054002R9999", "face": "plate", "x": 250, "y": 0 }));
    assert_ne!(openecraft_core::panel::fit::covers(&app.session.prj, None), (0, 0));
    one_named_step(&mut app, "set_covers", |app| app.exec(&ctx, Cmd::LayoutCoversOff));
    one_named_step(&mut app, "set_covers", |app| app.exec(&ctx, Cmd::LayoutCoversOff));
    app.plugins.set_enabled("panel", false);
    assert!(app.plugins.command("set_covers").is_none());
    changes_nothing(&mut app, "taking the covers off", |app| app.exec(&ctx, Cmd::LayoutCoversOff));
}

#[test]
fn every_menu_of_the_layout_space_writes_one_named_step() {
    use crate::panel_ui::MenuWrite;
    use openecraft_core::panel::{self, ElectrodeKind, Face, PlaneKind};
    let mut prj = openecraft_core::sample::demo_project();
    panel::save_macro(&mut prj, panel::PanelMacro { name: "Mine".into(), ..Default::default() }).unwrap();
    let b = panel::buildings::add_building(&mut prj, "B1").unwrap();
    let (mut app, ctx) = app_with(prj);
    let run = |app: &mut App, write: MenuWrite| app.layout_menu_write(&ctx, Some(write));
    one_named_step(&mut app, "remove_panel_macro", |app| run(app, MenuWrite::RemoveMacro("Mine".into())));
    let socket = openecraft_core::parts::Part { number: "TEST.SOCKET".into(), ..Default::default() };
    one_named_step(&mut app, "place_installation", |app| run(app, MenuWrite::Installation(Box::new(socket.clone()))));
    assert_eq!(app.panel_ui.tool, crate::panel_ui::Tool::Accessory("TEST.SOCKET".into()), "the tool places it");
    one_named_step(&mut app, "add_earth_electrode", |app| run(app, MenuWrite::AddElectrode { building: b, kind: ElectrodeKind::Ring }));
    one_named_step(&mut app, "set_earth_electrode", |app| run(app, MenuWrite::RemoveElectrode { building: b, index: 0 }));
    one_named_step(&mut app, "set_lightning_protection", |app| run(app, MenuWrite::Lightning { building: b, lightning: Some(panel::Lightning::default()) }));
    let cabinet = 0;
    one_named_step(&mut app, "add_mounting_plane", |app| run(app, MenuWrite::AddPlane { enclosure: cabinet, kind: PlaneKind::Partition, base: Face::Left }));
    let plane = app.session.prj.layout.enclosures[cabinet].planes[0].clone();
    assert_eq!(app.panel_ui.face, Face::Plane(plane.id, 0), "the new plane is shown");
    one_named_step(&mut app, "remove_mounting_plane", |app| run(app, MenuWrite::RemovePlane { enclosure: cabinet, id: plane.id, name: plane.name.clone() }));
    // A rack with a 19-inch part of the catalog.
    super::super::plugins_ui::run_named(&mut app.session, &app.plugins, "add_rack", serde_json::json!({ "name": "+R1" })).unwrap();
    let rack = app.session.prj.layout.enclosures.iter().position(panel::is_rack).unwrap();
    let part = openecraft_core::parts::catalog().iter().find(|p| p.tech_value("Rack units").is_some()).unwrap().number.clone();
    one_named_step(&mut app, "mount_in_rack", |app| run(app, MenuWrite::MountInRack { rack, number: part.clone(), face: Face::Plate }));
    // What no longer fits is refused, and the panel stays as it was.
    let panel_state = |app: &App| (app.panel_ui.enclosure, app.panel_ui.face, app.panel_ui.view, app.panel_ui.tool.clone(), app.panel_ui.selection.clone(), app.panel_ui.status.clone());
    let shown = panel_state(&app);
    changes_nothing(&mut app, "an electrode of a building that is gone", |app| run(app, MenuWrite::AddElectrode { building: 9, kind: ElectrodeKind::Ring }));
    changes_nothing(&mut app, "lightning protection of a building that is gone", |app| run(app, MenuWrite::Lightning { building: 9, lightning: None }));
    changes_nothing(&mut app, "a part mounted in a cabinet", |app| run(app, MenuWrite::MountInRack { rack: cabinet, number: part.clone(), face: Face::Plate }));
    changes_nothing(&mut app, "a plane of a cabinet that is gone", |app| run(app, MenuWrite::AddPlane { enclosure: 99, kind: PlaneKind::Plate, base: Face::Plate }));
    assert_eq!(panel_state(&app), shown, "a refused menu changed the panel");
    no_step(&mut app, "a menu not clicked", |app| app.layout_menu_write(&ctx, None));
}

/// Issue #851: the pages marked in the page list are duplicated, or copied with Ctrl+C there and
/// pasted after the current page with Ctrl+V, as one named step each; also where page ids and
/// names repeat (old projects).
#[test]
fn pages_are_duplicated_copied_and_pasted_by_their_place() {
    let projects = [
        ("the demo", demo_with(|_| {})),
        ("repeated ids", demo_with(|prj| prj.pages.iter_mut().for_each(|pg| pg.id = 0))),
        ("a name used twice", demo_with(|prj| prj.pages[1].name = prj.pages[0].name.clone())),
    ];
    for (what, (prj, page)) in projects {
        let (mut app, ctx) = app_with(prj);
        let pages = app.session.prj.pages.len();
        app.session.page = page;
        assert_eq!(app.chosen_pages(), vec![page], "{what}");
        one_named_step(&mut app, "duplicate_pages", |app| app.exec(&ctx, Cmd::DuplicatePage));
        assert_eq!(app.session.prj.pages.len(), pages + 1, "{what}");
        assert_eq!(app.session.page, page + 1, "{what}: the copy is shown");
        assert_eq!(app.session.prj.pages[page + 1].symbols.len(), app.session.prj.pages[page].symbols.len(), "{what}");
        assert_ne!(app.session.prj.pages[page + 1].name, app.session.prj.pages[page].name, "{what}");

        // Ctrl+C and Ctrl+V while the page list is worked in: two marked pages after the current one.
        let copied: Vec<usize> = (0..app.session.prj.pages.len()).filter(|&i| openecraft_core::transfer::copies(app.session.prj.pages[i].kind)).take(2).collect();
        let (a, b) = (copied[0], copied[1]);
        app.session.page = a;
        let rows: Vec<usize> = (0..app.session.prj.pages.len()).collect();
        app.page_marks.click(b, a, app.page_stamp(), &rows, true, false);
        assert_eq!(app.chosen_pages(), vec![a, b], "{what}");
        app.show_pane(Pane::Navigator(LeftTab::Pages));
        app.active_pane = Some(Pane::Navigator(LeftTab::Pages));
        let key = |app: &mut App, event: egui::Event| {
            ctx.run_ui(egui::RawInput { events: vec![event], ..Default::default() }, |ui| app.command_keys(ui.ctx())).textures_delta.clear();
        };
        no_step(&mut app, "copying pages", |app| key(app, egui::Event::Copy));
        assert!(app.page_clip.is_some(), "{what}");
        let count = app.session.prj.pages.len();
        app.session.page = count - 1;
        let text = app.page_clip.as_ref().unwrap().text.clone();
        one_named_step(&mut app, "paste_pages", |app| key(app, egui::Event::Paste(text)));
        assert_eq!(app.session.prj.pages.len(), count + 2, "{what}");
        assert_eq!(app.session.prj.pages[count].description, app.session.prj.pages[a].description, "{what}");
        assert_eq!(app.session.prj.pages[count + 1].description, app.session.prj.pages[b].description, "{what}");
    }
}

/// Runs the keys of the commands with `events` in one frame; the events left for the page.
fn keys_left(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<egui::Event> {
    let mut left = Vec::new();
    ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
        app.command_keys(ui.ctx());
        left = ui.input(|i| i.events.clone());
    })
    .textures_delta
    .clear();
    left
}

/// Ctrl+C and Ctrl+V of objects stay with the page after a click into the page list: a
/// paste takes pages only while the clipboard holds what Copy pages put there, and a page
/// list that is not shown takes no key.
#[test]
fn objects_copied_after_pages_are_pasted_as_objects_from_the_page_list() {
    let (prj, page) = demo_with(|_| {});
    let (mut app, ctx) = app_with(prj);
    let list = Pane::Navigator(LeftTab::Pages);
    app.show_pane(list);
    app.session.page = page;
    app.active_pane = Some(list);
    assert!(keys_left(&mut app, &ctx, vec![egui::Event::Copy]).is_empty(), "Ctrl+C in the page list copies pages");
    assert!(app.page_clip.is_some());
    // Objects copied since: their text is on the clipboard, and Ctrl+V in the page list pastes them.
    app.editor.selection = app.session.prj.pages[page].symbols.iter().map(|s| s.id).collect();
    app.exec(&ctx, Cmd::Copy);
    let text = app.editor.clip_text.clone();
    assert!(!app.pastes_pages(&text));
    let mut left = Vec::new();
    no_step(&mut app, "a paste of objects in the page list", |app| left = keys_left(app, &ctx, vec![egui::Event::Paste(text.clone())]));
    assert_eq!(left, vec![egui::Event::Paste(text)], "left for the page editor");
    // The page list hidden: Ctrl+C stays with the page too.
    crate::dock::close(&mut app.dock, list);
    assert_eq!(keys_left(&mut app, &ctx, vec![egui::Event::Copy]), vec![egui::Event::Copy]);
}

/// Pages pasted after another project was opened in the window: the paths of their reference
/// drawings follow the folder of the new project (decided by folder, not by window).
#[test]
fn pages_pasted_into_a_project_of_another_folder_rebase_their_reference_drawings() {
    let mut prj = openecraft_core::sample::demo_project();
    let id = prj.new_id();
    let page = prj.pages.iter().position(|pg| openecraft_core::transfer::copies(pg.kind)).unwrap();
    prj.pages[page].graphics_mut().ref_drawings_mut().push(openecraft_core::model::RefDrawing { id, path: "plans/floor.dxf".into(), ..Default::default() });
    let (mut app, ctx) = app_with(prj.clone());
    let base = std::env::temp_dir().join("openecraft-page-paste");
    app.session.file_name = Some(base.join("a").join("one.oec").display().to_string());
    app.session.page = page;
    app.copy_pages(&ctx);
    // The same folder: the path stays.
    app.paste_pages(&ctx);
    assert_eq!(app.session.prj.pages[page + 1].graphics().ref_drawings()[0].path, "plans/floor.dxf");
    // File › Open of a project in another folder, in the same window.
    app.replace_project(prj, Some(base.join("b").join("two.oec").display().to_string()));
    app.session.page = page;
    app.paste_pages(&ctx);
    let path = &app.session.prj.pages[page + 1].graphics().ref_drawings()[0].path;
    assert_ne!(path, "plans/floor.dxf");
    assert!(path.replace('\\', "/").ends_with("a/plans/floor.dxf"), "{path}");
}

/// A folder of the browser another tab edits is shown read only: the commands a viewer of a
/// shared project may not run are off for it too.
#[test]
fn a_folder_another_tab_edits_runs_no_edits_of_the_project() {
    let (mut app, _ctx) = app_with_a_view_left();
    let id = app.session.prj.pages.iter().flat_map(|p| &p.symbols).map(|s| s.id).next().expect("a symbol");
    app.session.page = app.session.prj.pages.iter().position(|p| p.symbols.iter().any(|s| s.id == id)).unwrap();
    app.editor.selection = std::collections::BTreeSet::from([id]);
    let edits = [Cmd::NewTerminalStrip, Cmd::DeleteCompletely];
    assert!(edits.iter().all(|&cmd| app.cmd_enabled(cmd)));
    app.browser_read_only = true;
    for cmd in edits {
        assert!(!app.cmd_enabled(cmd), "{cmd:?}");
    }
    assert!(app.copy_refused(crate::projects::MAIN, None).is_some(), "nothing is copied into it");
}

#[test]
fn ctrl_tab_switches_the_tabs_of_the_dialog_in_front_before_the_page_tabs() {
    let ctx = egui::Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.closed = false;
    app.settings.open();
    let ctrl_tab = |shift: bool| egui::Event::Key {
        key: Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: if shift { egui::Modifiers::CTRL | egui::Modifiers::COMMAND | egui::Modifiers::SHIFT } else { egui::Modifiers::CTRL | egui::Modifiers::COMMAND },
    };
    let frame = |app: &mut App, events: Vec<egui::Event>| -> bool {
        let raw = egui::RawInput { events, ..Default::default() };
        let mut left = false;
        ctx.run_ui(raw, |ui| {
            app.command_keys(ui.ctx());
            left = ui.input(|i| i.events.iter().any(|e| openecraft_ui::tabs::ctrl_tab(e).is_some()));
            app.settings_window(ui.ctx());
        })
        .textures_delta
        .clear();
        left
    };
    frame(&mut app, vec![]);
    let first = app.settings.node;
    assert!(!frame(&mut app, vec![ctrl_tab(false)]), "taken from Next page tab");
    assert_ne!(app.settings.node, first);
    frame(&mut app, vec![ctrl_tab(true)]);
    assert_eq!(app.settings.node, first, "Ctrl+Shift+Tab goes back");
    // The docked Properties pane worked in, with no dialog open, takes it too.
    app.settings.open = false;
    frame(&mut app, vec![]);
    frame(&mut app, vec![]);
    app.active_pane = Some(Pane::Properties);
    assert_eq!(app.tabbed_front(), Some(Tabbed::Properties));
    app.dialogs.top = Some(dialog::dialog_id("format"));
    assert_eq!(app.tabbed_front(), Some(Tabbed::Format), "the dialog on top before the pane");
    app.active_pane = Some(Pane::Navigator(LeftTab::Pages));
    app.dialogs.top = None;
    assert_eq!(app.tabbed_front(), None, "Ctrl+Tab stays with the page tabs");
}

#[test]
fn edit_symbol_opens_the_symbol_editor_on_the_selected_symbol() {
    use openecraft_core::model::SymbolInst;
    use symlib::{Hit, UserSymbol};
    let mut prj = Project::default();
    for key in ["user:a", "user:b"] {
        prj.symbols.push(UserSymbol { key: key.into(), name: key.into(), ..Default::default() });
    }
    prj.pages[0].symbols.push(SymbolInst { id: 7, sym: "user:b@0.5".into(), ..Default::default() });
    prj.pages[0].symbols.push(SymbolInst { id: 8, sym: "coil".into(), ..Default::default() });
    let (mut app, ctx) = app_with(prj);
    // A built-in symbol has no definition in the project.
    app.editor.selection = [8].into();
    assert!(!app.cmd_enabled(Cmd::EditSymbol));
    app.editor.selection = [7].into();
    assert!(app.cmd_enabled(Cmd::EditSymbol));
    app.symed.hit = Some(Hit::Prim(0));
    no_step(&mut app, "edit_symbol", |app| app.exec(&ctx, Cmd::EditSymbol));
    assert_eq!(app.symed.sel.as_deref(), Some("user:b"));
    assert!(app.symed.hit.is_none(), "an element of the symbol shown before is not selected");
    assert!(app.symed.fit_pending, "the symbol is shown whole");
    assert!(app.pane_shown(Pane::Tool(ToolPane::SymbolEditor)));
}

#[test]
fn replace_symbol_opens_the_picker_and_replaces_the_selected_symbols() {
    use openecraft_core::model::{Page, PageKind, SymbolInst};
    let mut prj = Project::new_default();
    let mut page = Page::new(prj.new_id(), "1", "", PageKind::Schematic);
    for x in [60.0, 120.0] {
        page.symbols.push(SymbolInst { id: prj.new_id(), sym: "coil".into(), pos: openecraft_core::geom::p(x, 100.0), tag: "-K1".into(), ..Default::default() });
    }
    let ids: Vec<u64> = page.symbols.iter().map(|s| s.id).collect();
    prj.pages = vec![page];
    let (mut app, ctx) = app_with(prj);
    app.session.page = 0;
    assert!(!app.cmd_enabled(Cmd::ReplaceSymbol), "nothing selected");
    app.editor.selection = ids.iter().copied().collect();
    assert!(app.cmd_enabled(Cmd::ReplaceSymbol));
    no_step(&mut app, "replace_symbol", |app| app.exec(&ctx, Cmd::ReplaceSymbol));
    let picker = app.replace_symbol.take().expect("the picker is open");
    assert_eq!(picker.ids, ids);
    let (before, steps) = (snapshot(&app), app.session.history.undo_steps());
    assert_eq!(replace_symbol::replace_step(&mut app.session, &app.plugins, &picker, "coil_on"), Ok(2));
    assert!(app.session.prj.pages[0].symbols.iter().all(|s| s.sym == "coil_on" && s.tag == "-K1"));
    assert_eq!(app.session.history.undo_steps(), steps + 1, "both in one undo step");
    app.session.undo();
    assert_eq!(snapshot(&app), before);
}

#[test]
fn copy_symbol_to_project_copies_a_built_in_symbol_and_opens_the_copy() {
    use openecraft_core::model::SymbolInst;
    let mut prj = Project::default();
    prj.pages[0].symbols.push(SymbolInst { id: 7, sym: "coil".into(), tag: "-K1".into(), ..Default::default() });
    prj.pages[0].symbols.push(SymbolInst { id: 8, sym: "no".into(), tag: "-K1".into(), ..Default::default() });
    let (mut app, ctx) = app_with(prj);
    app.editor.selection = [7, 8].into();
    assert!(!app.cmd_enabled(Cmd::CopySymbolToProject), "two symbols");
    app.editor.selection = [7].into();
    assert!(app.cmd_enabled(Cmd::CopySymbolToProject));
    one_named_step(&mut app, "copy_symbol_to_project", |app| app.exec(&ctx, Cmd::CopySymbolToProject));
    let key = app.session.prj.pages[0].symbols[0].sym.clone();
    assert!(key.starts_with("user:"));
    assert_eq!(app.symed.sel.as_deref(), Some(key.as_str()));
    assert!(app.pane_shown(Pane::Tool(ToolPane::SymbolEditor)));
    // A project symbol is edited, not copied.
    assert!(!app.cmd_enabled(Cmd::CopySymbolToProject));
    assert!(app.cmd_enabled(Cmd::EditSymbol));
}
