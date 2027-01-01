// Added by Robert Einhaus in 2026 (fork of Page011/Astur).
//! `widget.<widget>.<option>`: the widget options `rsb settings` may change.

mod cfgedit_common;

use cfgedit_common::*;
use rsb_core::contract::ErrorCode;
use serde_json::json;

const ICONS: &str = "widget.workspaces.icons";

fn after(text: &str, value: serde_json::Value) -> String {
    let p = plan(text, &[set(ICONS, value)]).unwrap();
    bar_file(&p).after.clone()
}

#[test]
fn an_option_goes_into_its_table_or_a_new_one_at_the_end() {
    let end = after("preset = \"soft\"\n", json!(2));
    assert_eq!(end, "preset = \"soft\"\n\n[widget.workspaces]\nicons = 2\n");
    // No line break at the end, and Windows' own line ends.
    assert_eq!(after("preset = \"soft\"", json!(2)), end);
    let crlf = after("preset = \"soft\"\r\n", json!(2));
    assert_eq!(crlf, "preset = \"soft\"\r\n\r\n[widget.workspaces]\r\nicons = 2\r\n");
    // The table is there: under its last line, comments kept.
    let text = "[widget.workspaces]  # mine\nstyle = \"text\"\n\n[widget.clock]\nformat = \"HH:mm\"\n";
    assert_eq!(after(text, json!(3)), text.replace("\"text\"\n", "\"text\"\nicons = 3\n"));
    // The line is there: only its value.
    let text = "[widget.workspaces]\nicons = 4 # four\n";
    assert_eq!(after(text, json!(0)), "[widget.workspaces]\nicons = 0 # four\n");
    // A bar after it stays a bar.
    let text = "[widget.workspaces]\n[[bar]]\nheight = 40\n";
    assert_eq!(after(text, json!(1)), "[widget.workspaces]\nicons = 1\n[[bar]]\nheight = 40\n");
}

#[test]
fn the_template_takes_it_too_and_unset_goes_back_to_the_preset() {
    let set_text = after(TEMPLATE_BAR, json!(7));
    assert!(set_text.starts_with(TEMPLATE_BAR.trim_end()), "nothing above it changes");
    assert_eq!(load(&set_text).widgets["workspaces"].values["icons"].value, rsb_core::value::Value::Int(7));
    let back = plan(&set_text, &[unset(ICONS)]).unwrap();
    let text = &bar_file(&back).after;
    // soft has four of its own.
    assert_eq!(load(text).widgets["workspaces"].values["icons"].value, rsb_core::value::Value::Int(4));
    assert_eq!(bar_file(&back).what, "workspaces: icons 7 -> 4");
    // Nothing of the user's to remove: nothing to write.
    assert!(plan(text, &[unset(ICONS)]).unwrap().files.is_empty());
}

#[test]
fn several_changes_go_together_and_nothing_else_moves() {
    let ops =
        [set("bar.main.height", json!(40)), set(ICONS, json!(2)), set("widget.workspaces.hide_empty", json!(true))];
    let p = plan(TEMPLATE_BAR, &ops).unwrap();
    let cfg = load(&bar_file(&p).after);
    assert_eq!(cfg.bars[0].height, 40);
    let of = |k: &str| cfg.widgets["workspaces"].values[k].value.clone();
    assert_eq!((of("icons"), of("hide_empty")), (rsb_core::value::Value::Int(2), rsb_core::value::Value::Bool(true)));
}

#[test]
fn what_it_cannot_do_is_refused_and_says_why() {
    let code = |text: &str, key: &str, v: serde_json::Value| plan(text, &[set(key, v)]).unwrap_err().code;
    assert_eq!(code("", ICONS, json!(11)), ErrorCode::BadValue);
    assert_eq!(code("", ICONS, json!("4")), ErrorCode::BadValue);
    assert_eq!(code("", "widget.workspaces.hide_empty", json!(1)), ErrorCode::BadValue);
    assert_eq!(code("", "widget.clock.format", json!("HH")), ErrorCode::FileOnly);
    // Written in one line there is no place for another key.
    assert_eq!(code("widget.workspaces.style = \"text\"\n", ICONS, json!(1)), ErrorCode::UnsupportedLayout);
    assert_eq!(after("widget.workspaces.icons = 3\n", json!(1)), "widget.workspaces.icons = 1\n");
    assert_eq!(code("[widget.workspaces]\nicons = \"many\"\n", ICONS, json!(1)), ErrorCode::UnsupportedLayout);
}
