// Added by Robert Einhaus in 2026 (fork of Page011/Astur).
//! Elements that glide. One with `glide = name` that turns up somewhere else in
//! its widget (another parent, another order) is the same thing moved: it starts
//! where the name was last drawn and slides to its new place. With `glide_box`
//! only its own box does (background, border, shadow), stretching on the way,
//! while its content is there at once: a highlight that goes from one entry of a
//! list to the next. How long is the element's `transition` on `transform`;
//! without one it jumps.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use super::motion::SizeRun;
use super::{Scene, trans};
use crate::css::PropertyId;
use crate::element::{InstanceId, NodeKey};
use crate::geom::RectF;

/// Widget, whether it is the box alone, name (hashed).
pub(super) type GlideId = (Option<InstanceId>, bool, u64);

pub(super) struct Glide {
    /// The element that has the name now.
    node: NodeKey,
    from: RectF,
    /// Where it was last drawn, in layout space.
    at: RectF,
    /// The way from `from` as 0 to 1; None = there.
    run: Option<SizeRun>,
}

/// `t` of the way from `a` to `b`.
fn mix(a: RectF, b: RectF, t: f32) -> RectF {
    let m = |a: f32, b: f32| a + (b - a) * t;
    RectF::new(m(a.x, b.x), m(a.y, b.y), m(a.w, b.w), m(a.h, b.h))
}

impl Scene {
    pub(super) fn gliding(&self) -> usize {
        self.glides.values().filter(|g| g.run.is_some()).count()
    }

    /// Moves every glide on to `now`, after the layout and before the
    /// transforms, which take the shift in.
    pub(super) fn update_glides(&mut self, now: Instant) {
        let mut old = std::mem::take(&mut self.glides);
        let mut new = HashMap::new();
        let mut left = Vec::new();
        for n in &mut self.arena {
            (n.shift, n.box_at) = ((0.0, 0.0), None);
            let to = n.laid.rect;
            if to.is_empty() {
                continue;
            }
            for (alone, name) in [(false, n.interaction.glide), (true, n.interaction.glide_box)] {
                let Some(name) = name else { continue };
                let id = (n.instance, alone, name);
                let mut g = Glide { node: n.key, from: to, at: to, run: None };
                match old.remove(&id) {
                    Some(o) if o.node == n.key => (g.from, g.run) = (o.from, o.run),
                    Some(o) => {
                        if let Some(t) = trans::transition_for(&n.target, PropertyId::Transform) {
                            let (delay, duration, easing) = (t.delay, t.duration, t.easing);
                            g.from = o.at;
                            g.run = Some(SizeRun { from: 0.0, to: 1.0, start: now, delay, duration, easing });
                        }
                        if alone {
                            left.extend([o.node, n.key]);
                        }
                    }
                    None => {}
                }
                match g.run.and_then(|r| r.at(now)) {
                    Some(t) => g.at = mix(g.from, to, t),
                    None => g.run = None,
                }
                if alone {
                    n.box_at = g.run.map(|_| g.at);
                } else {
                    n.shift = (g.at.x - to.x, g.at.y - to.y);
                }
                new.insert(id, g);
            }
        }
        self.glides = new;
        // The box is in one place: neither end fades its own in or out.
        for key in left {
            self.settle_box(key);
        }
    }

    fn settle_box(&mut self, key: NodeKey) {
        if let Some(runs) = self.running.get_mut(&key) {
            runs.retain(|r| !r.is_box());
            if runs.is_empty() {
                self.running.remove(&key);
            }
        }
        let Some(n) = self.arena.iter_mut().find(|n| n.key == key) else { return };
        let mut style = (*n.style).clone();
        style.background = n.target.background.clone();
        style.border_color = n.target.border_color;
        style.box_shadow = n.target.box_shadow.clone();
        n.style = Arc::new(style);
        if let Some(p) = self.prev.get_mut(&key) {
            p.display = n.style.clone();
        }
    }
}
