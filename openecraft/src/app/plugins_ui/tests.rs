use super::*;
// uses of the module
use super::super::App;
use openecraft_api::params::Kind;
use openecraft_i18n::tr_fmt;
use serde_json::Value;
use openecraft_api::{optional, param};
use serde_json::json;

#[test]
fn optional_boolean_form_distinguishes_plugin_default_and_explicit_false() {
    let params=[optional("parameterize",Kind::Bool,"Insertion parameters")];
    assert!(form_args(&params,&[String::new()]).unwrap().is_empty());
    assert_eq!(form_args(&params,&["false".into()]).unwrap()["parameterize"],false);
    assert_eq!(form_args(&params,&["true".into()]).unwrap()["parameterize"],true);
}

#[test]
fn plugin_folder_loading_remembers_success_and_allows_retrying_errors() {
    let dir = std::env::temp_dir().join(format!("openecraft-ui-plugin-folder-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut plugins = openecraft_api::Plugins::default();
    let mut st = PluginsUi::default();
    assert!(!st.load_folder(&mut plugins));
    st.folder = dir.join("missing").to_string_lossy().into_owned();
    assert!(!st.load_folder(&mut plugins));
    assert!(st.folders().is_empty(), "failed folders are not stored");
    st.folder = format!("  {}  ", dir.display());
    assert!(st.load_folder(&mut plugins));
    assert_eq!(st.folders(), &[dir.to_string_lossy().into_owned()]);
    assert!(!st.load_folder(&mut plugins), "do not load the same plugins twice");
    let restored = PluginsUi::with_folders(st.folders().to_vec());
    assert_eq!(restored.folders(), st.folders());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn form_texts_become_typed_arguments() {
    let params = [param("tag", Kind::Str, "Tag"), optional("count", Kind::Int, "Count"), optional("ids", Kind::Ids, "Ids")];
    let texts = |v: [&str; 3]| v.map(String::from).to_vec();
    let args = form_args(&params, &texts(["-K1", "3", ""])).unwrap();
    assert_eq!(Value::Object(args), json!({ "tag": "-K1", "count": 3 }));
    assert_eq!(form_args(&params, &texts(["-K1", "", "1, 2"])).unwrap()["ids"], json!([1, 2]));
    assert!(form_args(&params, &texts(["-K1", "three", ""])).is_err());
}

#[test]
fn plugin_commands_wait_for_a_project() {
    let ctx = egui::Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
    let command = app.plugin_groups().into_iter().flat_map(|(_, c)| c).find(|c| c.params.is_empty() && c.needs_project).expect("a built-in command without parameters");
    app.closed = true;
    assert!(!app.plugin_command_enabled(&command));
    app.start_plugin_command(command.clone());
    assert!(app.plugins_ui.command.is_none() && app.plugins_ui.result.is_none(), "nothing runs on the empty project behind the welcome page");
    // A command that needs no project runs behind the welcome page too.
    let free = app.plugins.command("list_numbering_schemes").cloned().expect("a command without a project");
    assert!(app.plugin_command_enabled(&free));
    app.start_plugin_command(free);
    assert!(app.plugins_ui.result.as_ref().is_some_and(|r| r.as_ref().is_ok_and(|t| t.contains("schemes"))), "{:?}", app.plugins_ui.result);
    app.closed = false;
    assert!(app.plugin_command_enabled(&command));
    app.start_plugin_command(command);
    assert!(app.plugins_ui.command.is_some());
}

#[test]
fn a_command_run_by_name_is_one_step_and_a_missing_one_says_so() {
    let mut s = crate::session::Session::new(openecraft_core::sample::demo_project(), None);
    let mut plugins = openecraft_api::Plugins::new(Vec::<String>::new());
    let rev = s.history.rev;
    run_named(&mut s, &plugins, "move_terminal", json!({ "strip": "-X1", "terminal": "3", "before": "1" })).unwrap();
    assert!(s.history.rev > rev);
    assert_eq!(openecraft_core::strips::terminals(&s.prj, "-X1")[0].label, "3");
    plugins.set_enabled("terminals", false);
    let err = run_named(&mut s, &plugins, "move_terminal", json!({ "strip": "-X1", "terminal": "1" })).unwrap_err();
    assert_eq!(err, tr_fmt!("Unknown command: {}", "move_terminal"));
    assert_eq!(openecraft_core::strips::terminals(&s.prj, "-X1")[0].label, "3");
}

#[test]
fn layers_and_cable_cores_are_moved_by_name() {
    let mut prj = openecraft_core::sample::demo_project();
    prj.layers = ["A", "B"].map(openecraft_core::graphics::Layer::new).to_vec();
    let mut s = crate::session::Session::new(prj, None);
    let plugins = openecraft_api::Plugins::new(Vec::<String>::new());
    let rev = s.history.rev;
    run_named(&mut s, &plugins, "move_layer", json!({ "layer": "B", "before": "A" })).unwrap();
    let moved = s.history.rev;
    assert!(moved > rev);
    assert_eq!(s.prj.layers[0].name, "B");
    run_named(&mut s, &plugins, "move_cable_core", json!({ "cable": "-W1", "core": "GNYE", "before": "BN" })).unwrap();
    assert!(s.history.rev > moved);
    assert_eq!(s.prj.cable("-W1").unwrap().cores, "GNYE BN BK GY");
}

#[test]
fn move_marking_column_runs_as_a_step_in_the_session() {
    use openecraft_core::marking::{Column, Scheme};
    let mut prj = openecraft_core::sample::demo_project();
    prj.marking.schemes.push(Scheme { name: "Mine".into(), columns: vec![Column::Material, Column::Text], ..Scheme::default() });
    prj.marking.scheme = "Mine".into();
    let mut s = crate::session::Session::new(prj, None);
    let plugins = openecraft_api::Plugins::new(Vec::<String>::new());
    let rev = s.history.rev;
    run_named(&mut s, &plugins, "move_marking_column", move_args(json!({ "name": "Mine", "column": "Text" }), Some("Material".into()))).unwrap();
    assert!(s.history.rev > rev);
    assert_eq!(s.prj.marking.schemes[0].columns, vec![Column::Text, Column::Material]);
}

#[test]
fn a_command_started_from_the_plugin_commands_pane_takes_the_page_and_the_selection() {
    use crate::dock::{Pane, ToolPane};
    let ctx = egui::Context::default();
    let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx));
    app.replace_project(openecraft_core::sample::demo_project(), None);
    app.closed = false;
    app.session.page = app.session.prj.pages.iter().position(|p| !p.symbols.is_empty()).expect("a page with symbols");
    let s = app.session.prj.pages[app.session.page].symbols[0].id;
    app.editor.selection = [s].into_iter().collect();
    let page = openecraft_core::structure::page_full_name(&app.session.prj.pages[app.session.page]);
    let command = app.plugins.command("update_symbol").cloned().expect("update_symbol");
    let filled = |app: &App| app.plugins_ui.command.as_ref().map(|(_, t)| (t[0].clone(), t[1].clone()));
    // A click in the pane makes it the document in use (it sits in the centre beside the page).
    app.active_doc = Pane::Tool(ToolPane::PluginCommands);
    app.start_plugin_command(command.clone());
    assert_eq!(filled(&app), Some((page, s.to_string())));
    // Beside another view the page's selection is not the one worked in.
    app.active_doc = Pane::LayoutView;
    app.start_plugin_command(command);
    assert_eq!(filled(&app), Some((String::new(), String::new())));
}
