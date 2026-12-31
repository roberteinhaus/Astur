// Added by Robert Einhaus in 2026 (fork of Page011/Astur).
//! Elements that glide to where their name turns up next (`scene/glide.rs`).

mod common;

use std::time::Instant;

use common::*;
use rsb_core::color::Color;
use rsb_core::draw::{DrawCmd, DrawList, Fill};
use rsb_core::element::Element;
use rsb_core::geom::RectF;
use rsb_core::scene::Scene;

/// Entries 40 px wide, `.on` ones 60, 10 px apart from x 0 (no bar padding).
const CSS: &str = "bar { padding: 0 } .list { gap: 10px } \
    .e { width: 40px; height: 20px; transition: background-color 100ms linear, transform 200ms linear } \
    .e.on { width: 60px; background: #ff0000 } \
    .i { width: 10px; height: 10px; background: #00ff00; transition: transform 200ms linear }";

const MARK: Option<u64> = Some(7);

/// Four entries, the highlight on `on`, one green item in entry `item`.
fn list(on: usize, item: usize) -> Element {
    let entries = (0..4).map(|i| {
        let mut kids = vec![text(&i.to_string())];
        if i == item {
            let mut it = classed(boxed(vec![]), &["i"]);
            it.interaction.glide = Some(9);
            kids.push(it);
        }
        let mut e = classed(boxed(kids), if i == on { &["e", "on"] } else { &["e"] });
        e.interaction.glide_box = MARK.filter(|_| i == on);
        e
    });
    classed(boxed(entries.collect()), &["list"])
}

fn show(s: &mut Scene, version: u64, on: usize, item: usize) {
    s.set_tree(tree(1, version, Some(list(on, item))));
}

fn fills(d: &DrawList, colour: &str) -> Vec<RectF> {
    let want = Color::parse(colour).unwrap();
    let solid = |c: &Color| (c.r, c.g, c.b) == (want.r, want.g, want.b);
    d.items
        .iter()
        .filter_map(|i| match &i.cmd {
            DrawCmd::Fill { rect, fill: Fill::Solid(c), .. } if solid(c) => Some(*rect),
            _ => None,
        })
        .collect()
}

fn near(r: RectF, x: f32, w: f32) {
    assert!((r.x - x).abs() < 0.6 && (r.w - w).abs() < 0.6, "{r:?}, not at {x} and {w} wide");
}

#[test]
fn a_highlight_slides_under_the_labels_to_the_next_entry() {
    let t = Instant::now();
    let mut s = scene_with(CSS, 600, 1.0, Some(list(0, 9)), None, None);
    near(fills(&frame(&mut s, t).draw, "#ff0000")[0], 0.0, 60.0);
    assert!(s.is_settled(), "the first one is simply there");

    show(&mut s, 2, 3, 9);
    for (at, x) in [(0, 0.0), (50, 37.5), (100, 75.0), (200, 150.0)] {
        let out = frame(&mut s, t + ms(at));
        let red = fills(&out.draw, "#ff0000");
        assert_eq!(red.len(), 1, "one highlight, no fading copy of it at {at} ms");
        near(red[0], x, 60.0);
        assert_eq!(out.next_frame.is_some(), at < 200);
        // Under every label, also of the entries before its own.
        let place = |f: &dyn Fn(&DrawCmd) -> bool| out.draw.items.iter().position(|i| f(&i.cmd));
        let mark =
            place(&|c| matches!(c, DrawCmd::Fill { rect, .. } if (rect.x - red[0].x).abs() < 0.1 && rect.w < 100.0));
        let label = place(&|c| matches!(c, DrawCmd::Text { .. }));
        assert!(at == 200 || mark < label, "{mark:?} {label:?}");
    }
    assert!(s.is_settled());
}

#[test]
fn an_item_slides_to_another_parent_and_turns_round_half_way() {
    let t = Instant::now();
    let mut s = scene_with(CSS, 600, 1.0, Some(list(9, 0)), None, None);
    let at = |s: &mut Scene, n: u64| fills(&frame(s, t + ms(n)).draw, "#00ff00")[0].x;
    let first = at(&mut s, 0);
    show(&mut s, 2, 9, 2);
    assert!((at(&mut s, 0) - first).abs() < 0.6);
    assert!((at(&mut s, 100) - first - 50.0).abs() < 0.6, "half of the way over two entries");
    // Back before it arrived: from where it is, not from where it was going.
    show(&mut s, 3, 9, 0);
    assert!((at(&mut s, 100) - first - 50.0).abs() < 0.6);
    assert!((at(&mut s, 200) - first - 25.0).abs() < 0.6);
    assert!((at(&mut s, 300) - first).abs() < 0.6);
    assert!(s.is_settled());
}

#[test]
fn without_a_transition_or_a_known_place_it_is_there_at_once() {
    let t = Instant::now();
    let css = CSS.replace(", transform 200ms linear", "").replace("transform 200ms linear", "color 1ms");
    let mut s = scene_with(&css, 600, 1.0, Some(list(0, 0)), None, None);
    frame(&mut s, t);
    show(&mut s, 2, 3, 3);
    let out = frame(&mut s, t);
    near(fills(&out.draw, "#ff0000")[0], 150.0, 60.0);
    // Gone and back: it does not come from where it was long ago.
    let mut s = scene_with(CSS, 600, 1.0, Some(list(0, 0)), None, None);
    frame(&mut s, t);
    show(&mut s, 2, 9, 9);
    frame(&mut s, t + ms(300));
    show(&mut s, 3, 3, 3);
    frame(&mut s, t + ms(600));
    // It has faded in where it is; a slide would be half way.
    let out = frame(&mut s, t + ms(700));
    near(fills(&out.draw, "#ff0000")[0], 150.0, 60.0);
}
