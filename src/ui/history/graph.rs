//! Topological history, newest first. Each live rail names exactly one
//! waiting parent. The extra column can show a commit when all rails are
//! occupied, but never stands in for several unrelated branches.
use crate::ui::colors;
use crate::workspace::history::Commit;
use eframe::egui::{Color32, Painter, Rect, Stroke, epaint::CubicBezierShape, pos2};
use std::collections::HashMap;

const LANES: usize = 5;
const STEP: f32 = 8.4;
const RAIL: f32 = 1.55;
#[derive(Default, Debug)]
pub(super) struct Row {
    node: usize,
    // Vertical half-lines above and below the node, one bit per lane.
    above: u8,
    below: u8,
    bends: Vec<(usize, usize)>,
    merge: bool,
    truncated: bool,
}

pub(super) fn layout(commits: &[Commit]) -> Vec<Row> {
    let positions: HashMap<_, _> = commits
        .iter()
        .enumerate()
        .map(|(i, commit)| (commit.id.as_str(), i))
        .collect();
    let mut waiting = [None; LANES];
    let mut rows = Vec::with_capacity(commits.len());
    for (i, commit) in commits.iter().enumerate() {
        let node = waiting
            .iter()
            .position(|&id| id == Some(commit.id.as_str()))
            .or_else(|| waiting.iter().position(Option::is_none))
            .unwrap_or(LANES);
        let mut row = Row {
            node,
            merge: commit.parents.len() > 1,
            ..Row::default()
        };
        for (lane, parent) in waiting.iter().enumerate() {
            if parent.is_some() {
                row.above |= 1 << lane;
            }
        }
        row.below = row.above & !(1 << node);
        if node < LANES {
            waiting[node] = None;
        }

        for (n, parent) in commit.parents.iter().map(String::as_str).enumerate() {
            if positions.get(parent).is_none_or(|&j| j <= i) {
                row.truncated = true;
                continue;
            }
            if let Some(other) = waiting.iter().position(|&id| id == Some(parent)) {
                if !row.merge && other > node {
                    // A side branch reached our parent first. Bring that rail
                    // back to the main line below this commit, never through it.
                    waiting[other] = None;
                    waiting[node] = Some(parent);
                    row.below &= !(1 << other);
                    row.below |= 1 << node;
                    row.bends.push((other, node));
                } else if other != node && !row.bends.contains(&(node, other)) {
                    row.bends.push((node, other));
                }
                continue;
            }

            // Preserve first-parent continuity. A new merge parent forks
            // into a free lane without moving the other pending branches.
            let lane = if n == 0 && node < LANES {
                node
            } else if let Some(free) = waiting.iter().position(Option::is_none) {
                free
            } else {
                row.truncated = true;
                continue;
            };
            waiting[lane] = Some(parent);
            if lane == node {
                row.below |= 1 << node;
            } else {
                row.bends.push((node, lane));
            }
        }
        rows.push(row);
    }
    rows
}

pub(super) fn width(rows: &[Row]) -> f32 {
    // A rail can join another before it ever has a dot of its own.
    let used = rows
        .iter()
        .fold(1_u8, |bits, row| bits | row.above | (1 << row.node));
    18. + STEP * used.ilog2() as f32
}

impl Row {
    pub(super) fn draw(
        &self,
        painter: &Painter,
        rect: Rect,
        head: bool,
        selected: bool,
        bg: Color32,
    ) {
        let x = |lane: usize| rect.left() + 9. + lane as f32 * STEP;
        let y = rect.center().y;
        let dot = pos2(x(self.node), y);
        let c = colors();
        // Avoid repeating a mint, amber or rose main rail on the adjacent fork.
        let mut rails = [
            c.detail,
            c.good,
            c.warn,
            c.icon_purple,
            c.icon_pink,
            c.muted,
        ];
        for ink in &mut rails[1..LANES] {
            if ink
                .r()
                .abs_diff(c.detail.r())
                .max(ink.g().abs_diff(c.detail.g()))
                .max(ink.b().abs_diff(c.detail.b()))
                < 64
            {
                *ink = c.fg;
            }
        }
        for (lane, &ink) in rails.iter().enumerate().take(LANES) {
            let up = self.above & (1 << lane) != 0;
            let down = self.below & (1 << lane) != 0;
            if up || down {
                let top = if up { rect.top() } else { y };
                let bottom = if down { rect.bottom() } else { y };
                painter.vline(x(lane), top..=bottom, Stroke::new(RAIL, ink));
            }
        }
        for &(from, to) in &self.bends {
            let ink = if self.below & (1 << to) != 0 {
                rails[from]
            } else {
                rails[to]
            };
            let mid = (y + rect.bottom()) * 0.5;
            let points = [
                pos2(x(from), y),
                pos2(x(from), mid),
                pos2(x(to), mid),
                pos2(x(to), rect.bottom()),
            ];
            // Separate crossings visually. Only a dot denotes a commit.
            for stroke in [Stroke::new(3.8_f32, bg), Stroke::new(RAIL, ink)] {
                painter.add(CubicBezierShape::from_points_stroke(
                    points,
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
        }
        let color = rails[self.node];
        if self.truncated {
            // A filtered or off-page parent gets a broken stub, never a
            // solid line that might look connected to the next visible row.
            let dx = if self.below & (1 << self.node) == 0 {
                0.
            } else {
                STEP * 0.5
            };
            for dy in [8., 13.] {
                painter.vline(
                    dot.x + dx,
                    y + dy..=y + dy + 2.,
                    Stroke::new(1.4_f32, color),
                );
            }
        }
        painter.circle_filled(dot, 4.7, bg);
        painter.circle_filled(dot, 3.35, color);
        if self.merge {
            painter.circle_filled(dot, 1.65, bg);
        }
        if head || selected {
            let rim = if selected { c.fg } else { color };
            painter.circle_stroke(dot, 5.35, Stroke::new(1.25_f32, rim));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, parents: &[&str]) -> Commit {
        Commit {
            id: id.into(),
            parents: parents.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_shortcut_to_an_ancestor_still_needs_room_for_the_bend() {
        let rows = layout(&[
            commit("merge", &["first", "base"]),
            commit("first", &["base"]),
            commit("base", &[]),
        ]);
        assert!(rows.iter().all(|row| row.node == 0));
        assert_eq!(width(&rows), 18. + STEP);
        assert_eq!(rows[1].bends, [(1, 0)]);
    }

    #[test]
    fn a_fork_rejoins_below_the_commit_without_moving_the_main_line() {
        let rows = layout(&[
            commit("merge", &["main", "topic"]),
            commit("topic", &["base"]),
            commit("main", &["base"]),
            commit("base", &[]),
        ]);
        assert_eq!(rows[0].bends, [(0, 1)]);
        assert_eq!((rows[1].above, rows[1].below), (3, 3));
        assert_eq!(rows[2].bends, [(1, 0)]);
        assert_eq!((rows[3].node, rows[3].above, rows[3].below), (0, 1, 0));
        assert!(rows[0].merge && rows.iter().all(|r| !r.truncated));
    }

    #[test]
    fn unrelated_tips_and_missing_parents_do_not_invent_edges() {
        let rows = layout(&[
            commit("first", &["missing"]),
            commit("second", &["root"]),
            commit("root", &[]),
        ]);
        assert!(rows[0].truncated);
        assert_eq!((rows[0].below, rows[1].above), (0, 0));
        assert_eq!((rows[1].below, rows[2].above), (1, 1));
        assert_eq!(width(&rows), 18.);
    }

    #[test]
    fn wide_merges_keep_the_visible_lanes_independent() {
        let mut commits = vec![commit("octopus", &["a", "b", "c", "d", "e", "f", "g"])];
        commits.extend(["g", "f", "e", "d", "c", "b", "a"].map(|id| commit(id, &[])));
        let rows = layout(&commits);
        assert!(width(&rows) <= 60.);
        assert!(rows[0].truncated);
        assert_eq!(rows[0].bends.len(), LANES - 1);
        for row in &rows[1..3] {
            assert_eq!(row.node, LANES);
            assert_eq!((row.above, row.below), (31, 31));
            assert!(row.bends.is_empty());
        }
        assert_eq!(rows.last().unwrap().below, 0);
    }

    #[test]
    fn main_rail_uses_theme_color_inside_a_neutral_selection() {
        let ctx = eframe::egui::Context::default();
        let row = Row {
            below: 1,
            ..Default::default()
        };
        for scheme in [crate::store::Scheme::Light, crate::store::Scheme::Dark] {
            let prefs = crate::store::Appearance {
                scheme,
                theme: 1,
                ..Default::default()
            };
            crate::ui::theme::apply(&ctx, &prefs, &[]);
            let c = colors();
            let out = ctx.run(Default::default(), |ctx| {
                row.draw(
                    &ctx.layer_painter(eframe::egui::LayerId::background()),
                    Rect::from_min_max(pos2(0., 0.), pos2(32., 40.)),
                    true,
                    true,
                    c.canvas,
                );
            });
            use eframe::egui::Shape;
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape,Shape::Circle(node) if node.fill==c.detail))
            );
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape,Shape::Circle(node) if node.stroke.color==c.fg))
            );
        }
    }
}
