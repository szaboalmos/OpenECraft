use super::*;
// uses of the module
use openecraft_panes::app::settings_ui::Section;
use crate::gestures::MouseAction;
use egui::{Context, Pos2, RawInput, Rect};
use openecraft_i18n::Lang;

/// Width of the settings dialog showing `section` of the keys and gestures, after a few
/// frames in `lang`, with `recording` going on.
fn dialog_width(section: Section, lang: Lang, recording: Option<(MouseAction, bool)>) -> f32 {
    openecraft_i18n::with_lang(lang, || {
        let ctx = Context::default();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        app.settings.open_at(Node::Shortcuts);
        app.settings.section = section;
        app.settings.recording = recording;
        for n in 0..4 {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 900.0))), time: Some(f64::from(n) * 0.1), ..Default::default() };
            ctx.run_ui(input, |ui| app.settings_window(ui.ctx())).drop_without_applying_deltas();
        }
        ctx.memory(|m| m.layer_ids().filter(|l| l.order == egui::Order::Middle).filter_map(|l| m.area_rect(l.id)).map(|r| r.width()).fold(0.0, f32::max))
    })
}

#[test]
fn every_section_of_the_keys_and_gestures_fits_the_dialog() {
    for lang in [Lang::En, Lang::De, Lang::Fr] {
        let keys = dialog_width(Section::Keys, lang, None);
        assert!(keys > 500.0, "{lang:?}: {keys}");
        for (section, recording) in [
            (Section::Modifiers, None),
            (Section::Mouse, None),
            (Section::Mouse, Some((MouseAction::Pan3d, true))),
            (Section::WheelTouch, None),
        ] {
            let w = dialog_width(section, lang, recording);
            assert!(w <= keys + 1.0, "{lang:?} {section:?}: the dialog grows from {keys} to {w}");
        }
    }
}

#[test]
fn the_project_settings_wait_for_a_project() {
    for n in Node::PROJECT {
        assert_eq!(n.shown(true), n);
        assert_eq!(n.shown(false), Node::Appearance, "{n:?} is greyed out without a project");
    }
    for n in Node::USER {
        assert_eq!(n.shown(false), n, "{n:?} needs no project");
    }
    // Opened at a project page while no project is open: the appearance is shown.
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.closed = true;
    app.settings.open_at(Node::WireNumbering);
    ctx.run_ui(RawInput::default(), |ui| app.settings_window(ui.ctx())).drop_without_applying_deltas();
    assert_eq!(app.settings.node, Node::Appearance);
}

thread_local! {
    /// What the settings dialog wrote to the user's file in a test.
    static WRITTEN: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn record_setting(key: &str, value: &str) -> Result<(), String> {
    WRITTEN.with(|w| w.borrow_mut().push((key.to_string(), value.to_string())));
    Ok(())
}

fn user_levels(pairs: &[(&str, &str)]) -> openecraft_core::settings::Levels {
    openecraft_core::settings::Levels { user: pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), ..Default::default() }
}

#[test]
fn the_general_settings_of_the_user_change_the_editor() {
    use openecraft_core::settings::{account_name, with_levels, IDENTITY, RECENT_PROJECTS, UNDO_STEPS};
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    // The user name this computer starts with is no name the server knows.
    app.remote.user = account_name();
    app.session.prj.test_edit().info.creator = "Creator".into();
    let fallback = if account_name().trim().is_empty() { "Creator".to_string() } else { account_name().trim().to_string() };
    assert_eq!(app.user_name(), fallback);
    assert_eq!(app.new_project().info.creator, account_name().trim());
    with_levels(user_levels(&[(IDENTITY, "J. Doe"), (UNDO_STEPS, "2"), (RECENT_PROJECTS, "3")]), || {
        assert_eq!(app.user_name(), "J. Doe");
        assert_eq!(app.new_project().info.creator, "J. Doe");
        for n in 0..5 {
            app.remember_recent(&format!("p{n}.oec"));
        }
        let paths: Vec<&str> = app.recent.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, ["p4.oec", "p3.oec", "p2.oec"]);
        app.user_settings_changed();
        assert_eq!(app.session.history.limit(), 2);
        assert_eq!(app.session.writer.author, "J. Doe", "the revision lines name the same identity");
        app.settings.open_at(Node::General);
        ctx.run_ui(RawInput::default(), |ui| app.settings_window(ui.ctx())).drop_without_applying_deltas();
        assert_eq!(app.settings.node, Node::General);
    });
}

#[test]
fn a_name_the_project_server_knows_signs_before_the_identity() {
    use openecraft_core::settings::{account_name, with_levels, IDENTITY};
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.session.prj.test_edit().info.creator = "M. Smith".into();
    let alice = || user_levels(&[(IDENTITY, "Alice")]);
    // The signed-in project server user.
    app.remote.user = "bob".into();
    app.remote.sign_in.signed_in = true;
    with_levels(alice(), || assert_eq!(app.user_name(), "bob"));
    // The caller a server behind Cloudflare Access names, no user name typed.
    app.remote.sign_in.signed_in = false;
    app.remote.user = String::new();
    app.remote.identity = Some("anna@example.com".into());
    with_levels(alice(), || assert_eq!(app.user_name(), "anna@example.com"));
    app.remote.user = account_name();
    with_levels(alice(), || assert_eq!(app.user_name(), "anna@example.com"));
    // A user name typed for the server.
    app.remote.identity = None;
    app.remote.user = "carol-typed".into();
    with_levels(alice(), || assert_eq!(app.user_name(), "carol-typed"));
    // None: the identity, then the account name or the creator.
    app.remote.user = account_name();
    with_levels(alice(), || {
        assert_eq!(app.user_name(), "Alice");
        assert_eq!(app.new_project().info.creator, "Alice");
    });
    app.remote.user = "bob".into();
    app.remote.sign_in.signed_in = true;
    with_levels(alice(), || assert_eq!(app.new_project().info.creator, "bob", "a new project by the same order"));
}

#[test]
fn the_user_of_an_open_shared_project_signs_also_after_the_sign_in_expired() {
    use openecraft_core::collab::{Opened, Session, Shared};
    use openecraft_core::settings::{account_name, with_levels, IDENTITY};
    let mut app = App::new(&eframe::CreationContext::_new_kittest(Context::default()));
    // Named on the server as the account of this computer, the sign-in not valid any more.
    app.remote.user = account_name();
    app.remote.sign_in.signed_in = false;
    let opened = Opened { session: Session { user: "bob".into(), session: "s1".into() }, ..Default::default() };
    app.remote.shared = Some(Shared::open("plant", opened).0);
    with_levels(user_levels(&[(IDENTITY, "Alice")]), || {
        assert_eq!(app.user_name(), "bob");
        app.remote.shared = None;
        assert_eq!(app.user_name(), "Alice", "a local project again");
    });
}

#[test]
fn projects_of_a_new_window_get_the_identity_as_creator() {
    use openecraft_core::settings::{account_name, with_levels, IDENTITY};
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.remote.user = account_name();
    with_levels(user_levels(&[(IDENTITY, "J. Doe")]), || {
        assert_eq!(app.signed(openecraft_core::model::Project::new_default()).info.creator, "J. Doe");
        app.project_in_new_window(&ctx, false);
        let creators: Vec<_> = app.parked.iter().map(|p| p.session.prj.info.creator.clone()).collect();
        assert!(creators.iter().any(|c| c == "J. Doe"), "{creators:?}");
    });
}

fn key(k: egui::Key) -> RawInput {
    RawInput { events: vec![egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }], ..Default::default() }
}

#[test]
fn arrow_keys_on_a_count_write_it_only_when_the_field_loses_the_focus() {
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    WRITTEN.with(|w| w.borrow_mut().clear());
    app.settings.writer = record_setting;
    app.settings.open_at(Node::General);
    let frame = |app: &mut App, input: RawInput| ctx.run_ui(input, |ui| app.settings_window(ui.ctx())).drop_without_applying_deltas();
    frame(&mut app, RawInput::default());
    // Tab through the page; the arrow keys go only to a field being edited (elsewhere
    // they move the focus): the name, which ignores them, or a count.
    let mut found = false;
    for _ in 0..60 {
        frame(&mut app, key(egui::Key::Tab));
        frame(&mut app, RawInput::default());
        let editing = ctx.memory(|m| m.focused()).is_some_and(|id| egui::text_edit::TextEditState::load(&ctx, id).is_some());
        if editing {
            frame(&mut app, key(egui::Key::ArrowDown));
        }
        if app.settings.counting.is_some() {
            found = true;
            break;
        }
    }
    assert!(found, "a count field takes the focus and the arrow keys");
    for _ in 0..5 {
        frame(&mut app, key(egui::Key::ArrowDown));
    }
    assert!(WRITTEN.with(|w| w.borrow().is_empty()), "nothing written while the field has the focus");
    let (k, n) = app.settings.counting.expect("a value waits");
    frame(&mut app, key(egui::Key::Tab));
    frame(&mut app, RawInput::default());
    assert_eq!(WRITTEN.with(|w| w.borrow().clone()), [(k.to_string(), n.to_string())]);
}

#[test]
fn a_name_typed_on_the_general_page_is_written_when_the_page_is_left_or_the_dialog_closes() {
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    WRITTEN.with(|w| w.borrow_mut().clear());
    app.settings.writer = record_setting;
    app.settings.open_at(Node::General);
    app.settings.identity = Some(" J. Doe ".into());
    app.settings.node = Node::Appearance;
    ctx.run_ui(RawInput::default(), |ui| app.settings_window(ui.ctx())).drop_without_applying_deltas();
    assert_eq!(app.settings.identity, None);
    app.settings.node = Node::General;
    app.settings.identity = Some("Someone".into());
    app.settings.open = false;
    ctx.run_ui(RawInput::default(), |ui| app.settings_window(ui.ctx())).drop_without_applying_deltas();
    let written = WRITTEN.with(|w| w.borrow().clone());
    assert_eq!(written, [("project.identity".to_string(), "J. Doe".to_string()), ("project.identity".to_string(), "Someone".to_string())]);
}

#[test]
fn a_changed_undo_step_count_reaches_every_open_project() {
    use openecraft_core::settings::{with_levels, UNDO_STEPS};
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.project_in_new_window(&ctx, false);
    assert!(!app.parked.is_empty());
    with_levels(user_levels(&[(UNDO_STEPS, "4")]), || app.user_settings_changed());
    assert_eq!(app.session.history.limit(), 4);
    assert!(app.parked.iter().all(|p| p.session.history.limit() == 4));
}

#[test]
fn origin_text_names_the_level() {
    use openecraft_core::settings::SettingLevel;
    openecraft_i18n::with_lang(Lang::En, || {
        assert_eq!(origin_text(SettingLevel::User), "From: User");
        assert_eq!(origin_text(SettingLevel::Default), "From: Program default");
    });
}

fn project(session: &crate::session::Session) -> openecraft_core::model::Project {
    openecraft_core::model::Project::clone(&session.prj)
}

#[test]
fn drawing_the_project_tools_twice_writes_nothing() {
    for plugin_on in [true, false] {
        let ctx = Context::default();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        app.plugins.set_enabled("management", plugin_on);
        app.settings.open_at(Node::ProjectTools);
        let (rev, writes, before) = (app.session.history.rev, app.session.prj.writes(), project(&app.session));
        for n in 0..2 {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 900.0))), time: Some(f64::from(n) * 0.1), ..Default::default() };
            ctx.run_ui(input, |ui| app.settings_window(ui.ctx())).drop_without_applying_deltas();
        }
        assert_eq!((app.session.history.rev, app.session.prj.writes(), app.session.has_open_ops()), (rev, writes, false), "plugin on: {plugin_on}");
        assert_eq!(project(&app.session), before);
        assert_eq!(accept_properties_on(&app.plugins), plugin_on);
    }
}

#[test]
fn the_choice_for_macro_properties_is_one_step_of_the_command_with_exact_undo_and_redo() {
    use openecraft_core::properties::AcceptProperties;
    let plugins = openecraft_api::Plugins::new(Vec::<String>::new());
    let mut session = crate::session::Session::new(openecraft_core::sample::demo_project(), None);
    for accept in [AcceptProperties::Always, AcceptProperties::Never] {
        let (before, rev) = (project(&session), session.history.rev);
        assert_ne!(session.prj.accept_properties_from_macros, accept);
        set_accept_properties(&mut session, &plugins, accept).unwrap();
        assert_eq!(session.prj.accept_properties_from_macros, accept);
        assert_eq!(session.history.rev, rev + 1, "one undo step");
        assert_eq!(session.history.log().entries().last().unwrap().txn.command, "set_accept_properties_from_macros");
        let after = project(&session);
        session.undo();
        assert_eq!(project(&session), before);
        session.redo();
        assert_eq!(project(&session), after);
    }
}

#[test]
fn the_choice_with_the_management_plugin_switched_off_is_refused_and_changes_nothing() {
    let mut plugins = openecraft_api::Plugins::new(Vec::<String>::new());
    plugins.set_enabled("management", false);
    assert!(!accept_properties_on(&plugins));
    let mut session = crate::session::Session::new(openecraft_core::sample::demo_project(), None);
    let (before, rev, writes) = (project(&session), session.history.rev, session.prj.writes());
    let accept = openecraft_core::properties::AcceptProperties::Never;
    assert_ne!(session.prj.accept_properties_from_macros, accept);
    assert!(set_accept_properties(&mut session, &plugins, accept).is_err());
    assert_eq!((project(&session), session.history.rev, session.prj.writes()), (before, rev, writes));
}

/// The texts drawn by `output`.
fn drawn_texts(output: &egui::FullOutput) -> String {
    let mut texts = String::new();
    let mut shapes: Vec<&egui::Shape> = output.shapes.iter().map(|c| &c.shape).collect();
    while let Some(shape) = shapes.pop() {
        match shape {
            egui::Shape::Text(t) => texts.push_str(t.galley.text()),
            egui::Shape::Vec(v) => shapes.extend(v.iter()),
            _ => {}
        }
        texts.push('\n');
    }
    texts
}

#[test]
fn the_general_page_shows_the_eplan_symbol_library_folder_and_removes_it() {
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    let dir = std::path::PathBuf::from("eplan-symbols");
    app.set_master_data(Some(dir.clone()));
    // The card of the general page, drawn alone: the page may be taller than the dialog.
    let output = ctx.run_ui(RawInput::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| app.master_data_setting(ui));
    });
    let texts = drawn_texts(&output);
    output.drop_without_applying_deltas();
    assert!(texts.contains(tr("EPLAN symbol libraries")), "{texts}");
    assert!(texts.contains(&tr_fmt!("EPLAN master data: {}", dir.display())), "{texts}");
    app.choose_master_data(false);
    assert_eq!(app.master_data_dir(), None);
}

#[test]
fn the_eplan_symbol_library_folder_is_read_while_an_import_uses_it() {
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    let dir = std::path::PathBuf::from("eplan-symbols");
    app.set_master_data(Some(dir.clone()));
    // An import job holds the index for as long as it reads; the dialog, the settings
    // and the saving of the window ask for the folder meanwhile.
    let index = app.master_data.as_ref().unwrap().1.clone();
    let _reading = index.lock().unwrap();
    assert_eq!(app.master_data_dir(), Some(dir));
}

#[test]
fn the_environment_page_shows_the_settings_and_writes_what_waits_when_it_is_left() {
    use openecraft_core::settings::{with_levels, HANDLE_SIZE, NEW_OBJECT_COLOR, SELECTION_COLOR};
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    WRITTEN.with(|w| w.borrow_mut().clear());
    app.settings.writer = record_setting;
    app.settings.open_at(Node::Environment);
    let frame = |app: &mut App| ctx.run_ui(RawInput::default(), |ui| app.settings_window(ui.ctx())).drop_without_applying_deltas();
    with_levels(user_levels(&[(HANDLE_SIZE, "12"), (SELECTION_COLOR, "#00ff00")]), || frame(&mut app));
    assert_eq!(app.settings.node, Node::Environment);
    assert!(WRITTEN.with(|w| w.borrow().is_empty()), "showing the page writes nothing");
    // A colour being chosen stays while its picker is open, and is written when the page
    // is left.
    app.settings.coloring = Some((NEW_OBJECT_COLOR, [1, 2, 3]));
    app.settings.identity = Some("J. Doe".into());
    egui::Popup::open_id(&ctx, egui::Id::unique("a picker"));
    frame(&mut app);
    assert_eq!(WRITTEN.with(|w| w.borrow().clone()), [("project.identity".to_string(), "J. Doe".to_string())], "the name of the General page");
    app.settings.node = Node::Appearance;
    frame(&mut app);
    let written = WRITTEN.with(|w| w.borrow().clone());
    assert_eq!(written[1..], [(NEW_OBJECT_COLOR.to_string(), "#010203".to_string())]);
}

#[test]
fn the_paths_page_shows_the_settings_and_writes_a_typed_folder_when_it_is_left() {
    use openecraft_core::settings::{with_levels, AUTO_BACKUP, PART_CATEGORIES, PROJECTS_FOLDER};
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    WRITTEN.with(|w| w.borrow_mut().clear());
    app.settings.writer = record_setting;
    app.settings.open_at(Node::Paths);
    let frame = |app: &mut App| ctx.run_ui(RawInput::default(), |ui| app.settings_window(ui.ctx())).drop_without_applying_deltas();
    with_levels(user_levels(&[(PART_CATEGORIES, "Mechanics"), (AUTO_BACKUP, "true")]), || frame(&mut app));
    assert_eq!(app.settings.node, Node::Paths);
    assert!(WRITTEN.with(|w| w.borrow().is_empty()), "showing the page writes nothing");
    // A folder being typed stays while the page is shown and is written when it is left.
    app.settings.typing = Some((PROJECTS_FOLDER, " C:/Projects ".into()));
    frame(&mut app);
    assert!(WRITTEN.with(|w| w.borrow().is_empty()));
    app.settings.node = Node::Appearance;
    frame(&mut app);
    assert_eq!(WRITTEN.with(|w| w.borrow().clone()), [(PROJECTS_FOLDER.to_string(), "C:/Projects".to_string())]);
    assert_eq!(app.settings.typing, None);
}

/// A frame of the settings dialog with `events`; the widgets it showed (accesskit): role
/// and centre.
fn accessible_frame(app: &mut App, ctx: &Context, events: Vec<egui::Event>) -> Vec<(egui::Role, Pos2)> {
    let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 1000.0))), events, ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| app.settings_window(ui.ctx()));
    out.textures_delta.clear();
    out.platform_output.accesskit_update.iter().flat_map(|u| u.nodes.iter()).filter_map(|(_, n)| n.bounds().map(|b| (n.role(), Pos2::new(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)))).collect()
}

/// The `n`th widget of `role` on the settings dialog as it settled, top to bottom.
fn locate(app: &mut App, ctx: &Context, role: egui::Role, n: usize) -> Pos2 {
    for _ in 0..6 {
        accessible_frame(app, ctx, Vec::new());
    }
    let nodes = accessible_frame(app, ctx, Vec::new());
    let mut nodes: Vec<_> = nodes.into_iter().filter(|(r, _)| *r == role).map(|(_, p)| p).collect();
    nodes.sort_by(|a, b| a.y.total_cmp(&b.y));
    *nodes.get(n).unwrap_or_else(|| panic!("{role:?} {n} on the page"))
}

/// A click of the primary button at `pos`, pressed and released in two frames.
fn click(app: &mut App, ctx: &Context, pos: Pos2) {
    for pressed in [true, false] {
        accessible_frame(app, ctx, vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
    }
}

#[test]
fn a_click_on_another_control_of_the_paths_page_keeps_the_text_typed() {
    use openecraft_core::settings::{with_levels, AUTO_BACKUP, PART_CATEGORIES};
    use egui::Role;
    let ctx = Context::default();
    ctx.enable_accesskit();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    app.settings.writer = record_setting;
    app.settings.open_at(Node::Paths);
    with_levels(user_levels(&[]), || {
        // The category tree typed, then the backup clicked without leaving the field: the
        // click takes the focus in the same frame.
        WRITTEN.with(|w| w.borrow_mut().clear());
        let categories = locate(&mut app, &ctx, Role::MultilineTextInput, 0);
        click(&mut app, &ctx, categories);
        accessible_frame(&mut app, &ctx, vec![egui::Event::Text("Mechanics".into())]);
        assert_eq!(app.settings.typing, Some((PART_CATEGORIES, "Mechanics".to_string())));
        let checkbox = locate(&mut app, &ctx, Role::CheckBox, 0);
        click(&mut app, &ctx, checkbox);
        let written = WRITTEN.with(|w| w.borrow().clone());
        assert!(written.contains(&(PART_CATEGORIES.to_string(), "Mechanics".to_string())), "{written:?}");
        assert!(written.iter().any(|(k, _)| k == AUTO_BACKUP), "{written:?}");
    });
}

#[test]
fn the_import_page_shows_the_settings_of_3d_data_with_a_text_for_every_choice() {
    use openecraft_core::settings::{def, with_levels, IMPORT, IMPORT_UP_AXIS};
    for key in IMPORT {
        for choice in &def(key).unwrap().choices {
            assert!(!import_choice_text(choice).is_empty(), "{key}: {choice}");
        }
    }
    let ctx = Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    WRITTEN.with(|w| w.borrow_mut().clear());
    app.settings.writer = record_setting;
    app.settings.open_at(Node::Import);
    with_levels(user_levels(&[(IMPORT_UP_AXIS, "z")]), || ctx.run_ui(RawInput::default(), |ui| app.settings_window(ui.ctx())).drop_without_applying_deltas());
    assert_eq!(app.settings.node, Node::Import);
    assert!(WRITTEN.with(|w| w.borrow().is_empty()), "showing the page writes nothing");
}
