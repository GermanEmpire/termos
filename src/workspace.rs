//! A workspace: a tiling layout plus a layer of floating windows drawn on
//! top, and whether the focused window is zoomed to fill the screen. Like
//! the layout, this is pure data and geometry, tested without a terminal.
//!
//! The focus is on either layer. Directional focus and moving stay inside
//! the focused layer; cycling (`Tab`) goes through every window, tiled
//! first, then floating. A floating window that gets the focus is raised
//! above the others.

use ratatui::layout::Rect;

use crate::layout::{self, Arrange, Dir, Layout, LayoutConfig, MIN_HEIGHT, MIN_WIDTH, WindowId};

/// How far one move of a floating window goes, in columns and rows.
pub const MOVE_STEP: (u16, u16) = (4, 2);
/// How much one resize step changes a window, in columns and rows.
pub const RESIZE_STEP: (u16, u16) = (2, 1);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Workspace {
    tiled: Layout,
    /// Floating windows, bottom to top, each with its own rectangle.
    floating: Vec<(WindowId, Rect)>,
    /// The focus is on the top floating window rather than the tiled one.
    floating_focus: bool,
    /// The focused window fills the whole area.
    zoomed: bool,
}

impl Workspace {
    pub fn is_empty(&self) -> bool {
        self.tiled.is_empty() && self.floating.is_empty()
    }

    /// Whether any window is tiled (so the wallpaper is covered).
    pub fn has_tiled(&self) -> bool {
        !self.tiled.is_empty()
    }

    pub fn contains(&self, id: WindowId) -> bool {
        self.windows().contains(&id)
    }

    /// Every window: tiled in reading order, then floating bottom to top.
    pub fn windows(&self) -> Vec<WindowId> {
        let mut out = self.tiled.windows();
        out.extend(self.floating.iter().map(|(id, _)| *id));
        out
    }

    pub fn focused(&self) -> Option<WindowId> {
        if self.floating_focus {
            self.floating.last().map(|(id, _)| *id)
        } else {
            self.tiled.focused()
        }
    }

    pub fn is_floating(&self, id: WindowId) -> bool {
        self.floating.iter().any(|(w, _)| *w == id)
    }

    pub fn is_zoomed(&self) -> bool {
        self.zoomed && self.focused().is_some()
    }

    /// Focus a window on this workspace (raising it if it floats).
    pub fn set_focus(&mut self, id: WindowId) {
        if let Some(i) = self.floating.iter().position(|(w, _)| *w == id) {
            let entry = self.floating.remove(i);
            self.floating.push(entry);
            self.floating_focus = true;
        } else if self.tiled.windows().contains(&id) {
            self.tiled.set_focus(id);
            self.floating_focus = false;
        }
    }

    /// Tile a new window next to the focused tiled one and focus it.
    /// Returns `false`, changing nothing, when it would leave a window
    /// below the minimum size (an empty workspace always takes it).
    pub fn insert_tiled(&mut self, id: WindowId, area: Rect) -> bool {
        let mut tiled = self.tiled.clone();
        tiled.insert(id, tiled.auto_split(area));
        if !self.tiled.is_empty() && !tiled.fits(area) {
            return false;
        }
        self.tiled = tiled;
        self.floating_focus = false;
        self.zoomed = false;
        true
    }

    /// Add a floating window at `rect` on top, and focus it.
    pub fn insert_floating(&mut self, id: WindowId, rect: Rect) {
        self.floating.push((id, rect));
        self.floating_focus = true;
        self.zoomed = false;
    }

    /// Take a window off this workspace. Returns its floating rectangle
    /// if it was floating, so it can float on another workspace too.
    pub fn remove(&mut self, id: WindowId) -> Option<Rect> {
        if self.focused() == Some(id) {
            self.zoomed = false;
        }
        let rect = if let Some(i) = self.floating.iter().position(|(w, _)| *w == id) {
            Some(self.floating.remove(i).1)
        } else {
            self.tiled.remove(id);
            None
        };
        // Keep the focus on a layer that has windows.
        if self.floating.is_empty() {
            self.floating_focus = false;
        } else if self.tiled.is_empty() {
            self.floating_focus = true;
        }
        rect
    }

    /// Where each visible window goes, frame included, in drawing order
    /// (tiled, then floating bottom to top). A zoomed window is the only
    /// one shown.
    pub fn rects(&self, area: Rect) -> Vec<(WindowId, Rect)> {
        if self.zoomed
            && let Some(id) = self.focused()
        {
            return vec![(id, area)];
        }
        let mut out = self.tiled.rects(area);
        out.extend(
            self.floating
                .iter()
                .map(|&(id, rect)| (id, clamp_into(rect, area))),
        );
        out
    }

    /// The rectangle a newly opened window would get, without opening it.
    pub fn preview_tiled(&self, id: WindowId, area: Rect) -> Option<Rect> {
        let mut ws = self.clone();
        ws.insert_tiled(id, area).then(|| {
            ws.rects(area)
                .into_iter()
                .find_map(|(w, r)| (w == id).then_some(r))
        })?
    }

    pub fn focus_dir(&mut self, dir: Dir, area: Rect) -> bool {
        self.zoomed = false;
        if !self.floating_focus {
            return self.tiled.focus_dir(dir, area);
        }
        let Some(from) = self.focused() else {
            return false;
        };
        let rects = self.rects(area);
        let floating: Vec<_> = rects
            .into_iter()
            .filter(|(id, _)| self.is_floating(*id))
            .collect();
        match layout::nearest(&floating, from, dir) {
            Some(id) => {
                self.set_focus(id);
                true
            }
            None => false,
        }
    }

    /// Focus the next or previous window across both layers. While zoomed
    /// the zoom moves along, so this flips through windows one at a time.
    pub fn focus_cycle(&mut self, forward: bool) {
        // Floating windows go by when they were opened, not by how they
        // are stacked, which the raise below would keep changing.
        let mut order = self.tiled.windows();
        let mut floating: Vec<WindowId> = self.floating.iter().map(|(id, _)| *id).collect();
        floating.sort_unstable();
        order.extend(floating);
        let Some(pos) = self
            .focused()
            .and_then(|f| order.iter().position(|&w| w == f))
        else {
            return;
        };
        let n = order.len();
        let next = if forward {
            (pos + 1) % n
        } else {
            (pos + n - 1) % n
        };
        self.set_focus(order[next]);
    }

    pub fn toggle_split(&mut self) {
        if !self.floating_focus {
            self.zoomed = false;
            self.tiled.toggle_split();
        }
    }

    /// Move the focused window: a tiled one swaps places with its
    /// neighbour, a floating one moves a step.
    pub fn move_dir(&mut self, dir: Dir, area: Rect) -> bool {
        self.zoomed = false;
        if !self.floating_focus {
            return self.tiled.swap_dir(dir, area);
        }
        let Some((_, rect)) = self.floating.last_mut() else {
            return false;
        };
        let old = clamp_into(*rect, area);
        let (dx, dy) = MOVE_STEP;
        let mut new = old;
        match dir {
            Dir::Left => new.x = old.x.saturating_sub(dx).max(area.x),
            Dir::Right => new.x = (old.x + dx).min(area.right().saturating_sub(old.width)),
            Dir::Up => new.y = old.y.saturating_sub(dy).max(area.y),
            Dir::Down => new.y = (old.y + dy).min(area.bottom().saturating_sub(old.height)),
        }
        *rect = new;
        new != old
    }

    /// Grow (`Right`, `Down`) or shrink (`Left`, `Up`) the focused window
    /// by one step.
    pub fn resize(&mut self, dir: Dir, area: Rect) -> bool {
        self.zoomed = false;
        let (dx, dy) = RESIZE_STEP;
        if !self.floating_focus {
            let cells = match dir {
                Dir::Left | Dir::Right => dx,
                Dir::Up | Dir::Down => dy,
            };
            return self.tiled.resize(dir, cells, area);
        }
        let Some((_, rect)) = self.floating.last_mut() else {
            return false;
        };
        let old = clamp_into(*rect, area);
        let mut new = old;
        match dir {
            Dir::Right => new.width = (old.width + dx).min(area.width),
            Dir::Left => new.width = old.width.saturating_sub(dx).max(MIN_WIDTH),
            Dir::Down => new.height = (old.height + dy).min(area.height),
            Dir::Up => new.height = old.height.saturating_sub(dy).max(MIN_HEIGHT),
        }
        // Growing at the screen's edge pushes the window back in.
        new = clamp_into(new, area);
        *rect = new;
        new != old
    }

    /// Float the focused tiled window, or tile the focused floating one.
    /// Returns `false` when a window cannot be tiled for lack of room.
    pub fn toggle_floating(&mut self, area: Rect) -> bool {
        self.zoomed = false;
        let Some(id) = self.focused() else {
            return false;
        };
        if self.floating_focus {
            let rect = self.remove(id);
            if self.insert_tiled(id, area) {
                return true;
            }
            // No room: put it back as it was.
            self.insert_floating(id, rect.unwrap_or(area));
            false
        } else {
            self.tiled.remove(id);
            let rect = default_float(area, self.floating.len());
            self.insert_floating(id, rect);
            true
        }
    }

    /// The window drawn at cell `x, y`, top one first, and its rectangle.
    pub fn window_at(&self, x: u16, y: u16, area: Rect) -> Option<(WindowId, Rect)> {
        let point = ratatui::layout::Position::new(x, y);
        self.rects(area)
            .into_iter()
            .rev()
            .find(|(_, r)| r.contains(point))
    }

    /// Put floating window `id` at `rect` (kept inside `area`).
    pub fn set_float_rect(&mut self, id: WindowId, rect: Rect, area: Rect) -> bool {
        match self.floating.iter_mut().find(|(w, _)| *w == id) {
            Some((_, r)) => {
                let new = clamp_into(rect, area);
                let changed = *r != new;
                *r = new;
                changed
            }
            None => false,
        }
    }

    /// Swap two tiled windows' places.
    pub fn swap_tiled(&mut self, a: WindowId, b: WindowId) -> bool {
        self.zoomed = false;
        self.tiled.swap(a, b)
    }

    /// Whether tiled window `id` shares its `side` edge with another one.
    pub fn has_edge(&self, id: WindowId, side: Dir) -> bool {
        !self.zoomed && self.tiled.has_edge(id, side)
    }

    /// Drag the `side` edge of tiled window `id` to `target`.
    pub fn drag_edge(&mut self, id: WindowId, side: Dir, target: u16, area: Rect) -> bool {
        self.tiled.drag_edge(id, side, target, area)
    }

    /// How the tiled windows are laid out.
    pub fn arrange(&self) -> Arrange {
        self.tiled.arrange()
    }

    /// Set up the layout from the `[layout]` table, as workspace `index`.
    pub fn configure(&mut self, config: &LayoutConfig, index: usize) {
        config.apply(index, &mut self.tiled);
    }

    /// Lay the tiled windows out another way. Refused (`false`, nothing
    /// changes) when a window would be below the minimum size.
    pub fn set_arrange(&mut self, arrange: Arrange, area: Rect) -> bool {
        let old = self.tiled.arrange();
        if old == arrange {
            return false;
        }
        self.tiled.set_arrange(arrange);
        if !self.tiled.fits(area) {
            self.tiled.set_arrange(old);
            return false;
        }
        self.zoomed = false;
        true
    }

    /// Go to the next (or previous) arrangement in the config's cycle,
    /// skipping any the windows don't fit in.
    pub fn cycle_arrange(&mut self, config: &LayoutConfig, forward: bool, area: Rect) -> bool {
        let mut next = self.arrange();
        for _ in 0..config.cycle.len() {
            next = config.next(next, forward);
            if self.set_arrange(next, area) {
                return true;
            }
        }
        false
    }

    /// The tiled windows, in order.
    pub fn tiled_windows(&self) -> Vec<WindowId> {
        self.tiled.windows()
    }

    /// The tiled window that has (or last had) the focus.
    pub fn tiled_focus(&self) -> Option<WindowId> {
        self.tiled.focused()
    }

    /// How many windows the master area takes.
    pub fn masters(&self) -> usize {
        self.tiled.masters()
    }

    /// One window more or fewer in the master area.
    pub fn change_masters(&mut self, more: bool, area: Rect) -> bool {
        self.zoomed = false;
        self.tiled.change_masters(more, area)
    }

    /// Zoom the focused window to fill the area, or stop zooming.
    pub fn toggle_zoom(&mut self) -> bool {
        if self.focused().is_none() {
            return false;
        }
        self.zoomed = !self.zoomed;
        true
    }
}

/// Where a newly floated window goes: two thirds of the area, centred,
/// each one after the first a little further down and right.
fn default_float(area: Rect, n: usize) -> Rect {
    let width = (area.width * 2 / 3).max(MIN_WIDTH).min(area.width);
    let height = (area.height * 2 / 3).max(MIN_HEIGHT).min(area.height);
    let step = (n % 5) as u16;
    let x = area.x + (area.width - width) / 2 + step * 2;
    let y = area.y + (area.height - height) / 2 + step;
    clamp_into(Rect::new(x, y, width, height), area)
}

/// Shrink and shift `rect` so it lies inside `area`, as far as it can.
fn clamp_into(rect: Rect, area: Rect) -> Rect {
    let width = rect.width.min(area.width);
    let height = rect.height.min(area.height);
    let x = rect.x.clamp(area.x, area.right() - width);
    let y = rect.y.clamp(area.y, area.bottom() - height);
    Rect::new(x, y, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 90,
        height: 30,
    };

    fn ws(n: WindowId) -> Workspace {
        let mut ws = Workspace::default();
        for id in 1..=n {
            assert!(ws.insert_tiled(id, AREA));
        }
        ws
    }

    fn rect_of(ws: &Workspace, id: WindowId) -> Option<Rect> {
        ws.rects(AREA)
            .into_iter()
            .find_map(|(w, r)| (w == id).then_some(r))
    }

    #[test]
    fn float_and_tile_again() {
        let mut w = ws(2);
        assert!(w.toggle_floating(AREA));
        assert!(w.is_floating(2));
        assert_eq!(w.focused(), Some(2));
        // Window 1 has the whole tiled area; 2 floats on top, centred.
        assert_eq!(rect_of(&w, 1), Some(AREA));
        assert_eq!(rect_of(&w, 2), Some(Rect::new(15, 5, 60, 20)));
        assert_eq!(w.rects(AREA).last().unwrap().0, 2);
        assert!(w.toggle_floating(AREA));
        assert!(!w.is_floating(2));
        assert_eq!(rect_of(&w, 2), Some(Rect::new(45, 0, 45, 30)));
    }

    #[test]
    fn last_tiled_window_can_float() {
        let mut w = ws(1);
        assert!(w.toggle_floating(AREA));
        assert_eq!(w.focused(), Some(1));
        assert!(w.toggle_floating(AREA));
        assert_eq!(w.rects(AREA), vec![(1, AREA)]);
    }

    #[test]
    fn move_and_resize_a_floating_window() {
        let mut w = ws(1);
        w.toggle_floating(AREA);
        assert!(w.move_dir(Dir::Right, AREA));
        assert_eq!(rect_of(&w, 1), Some(Rect::new(19, 5, 60, 20)));
        // It stops at the edge.
        for _ in 0..10 {
            w.move_dir(Dir::Up, AREA);
        }
        assert_eq!(rect_of(&w, 1).unwrap().y, 0);
        assert!(!w.move_dir(Dir::Up, AREA));
        assert!(w.resize(Dir::Right, AREA));
        assert_eq!(rect_of(&w, 1), Some(Rect::new(19, 0, 62, 20)));
        for _ in 0..100 {
            w.resize(Dir::Left, AREA);
        }
        assert_eq!(rect_of(&w, 1).unwrap().width, MIN_WIDTH);
        // Growing past the right edge pushes it left.
        for _ in 0..100 {
            w.resize(Dir::Right, AREA);
        }
        assert_eq!(rect_of(&w, 1).unwrap().width, AREA.width);
        assert_eq!(rect_of(&w, 1).unwrap().x, 0);
    }

    #[test]
    fn tiled_move_swaps() {
        let mut w = ws(2);
        assert!(w.move_dir(Dir::Left, AREA));
        assert_eq!(rect_of(&w, 2), Some(Rect::new(0, 0, 45, 30)));
        assert_eq!(w.focused(), Some(2));
    }

    #[test]
    fn zoom_fills_the_area_and_follows_the_cycle() {
        let mut w = ws(3);
        assert!(w.toggle_zoom());
        assert_eq!(w.rects(AREA), vec![(3, AREA)]);
        w.focus_cycle(true);
        assert_eq!(w.rects(AREA), vec![(1, AREA)]);
        // Directional focus ends the zoom.
        assert!(w.focus_dir(Dir::Right, AREA));
        assert!(!w.is_zoomed());
        assert_eq!(w.rects(AREA).len(), 3);
        // So does opening a window.
        w.toggle_zoom();
        w.insert_tiled(4, AREA);
        assert!(!w.is_zoomed());
    }

    #[test]
    fn cycle_goes_through_both_layers() {
        let mut w = ws(2);
        w.toggle_floating(AREA); // 2 floats
        w.focus_cycle(true);
        assert_eq!(w.focused(), Some(1));
        w.focus_cycle(true);
        assert_eq!(w.focused(), Some(2));
        w.focus_cycle(false);
        assert_eq!(w.focused(), Some(1));
    }

    #[test]
    fn cycle_reaches_every_floating_window() {
        let mut w = ws(1);
        w.insert_floating(2, AREA);
        w.insert_floating(3, AREA);
        let mut seen = Vec::new();
        for _ in 0..3 {
            w.focus_cycle(true);
            seen.push(w.focused().unwrap());
        }
        assert_eq!(seen, vec![1, 2, 3]);
        // The focused floating window is drawn on top.
        assert_eq!(w.rects(AREA).last().unwrap().0, 3);
    }

    #[test]
    fn removing_keeps_a_focus() {
        let mut w = ws(2);
        w.toggle_floating(AREA);
        w.focus_cycle(true); // tiled 1 focused
        w.remove(1);
        assert_eq!(w.focused(), Some(2));
        assert_eq!(w.remove(2), Some(Rect::new(15, 5, 60, 20)));
        assert!(w.is_empty());
        assert_eq!(w.focused(), None);
        assert!(!w.toggle_zoom());
    }

    #[test]
    fn floating_windows_stay_on_a_smaller_screen() {
        let mut w = ws(1);
        w.toggle_floating(AREA);
        let small = Rect::new(0, 0, 40, 10);
        let r = rect_of(&w, 1).unwrap();
        assert_eq!(r, Rect::new(15, 5, 60, 20));
        let r = w.rects(small)[0].1;
        assert_eq!(r, Rect::new(0, 0, 40, 10));
    }

    #[test]
    fn layouts_cycle_and_skip_what_does_not_fit() {
        let config = LayoutConfig::default();
        let mut w = ws(3);
        w.toggle_zoom();
        assert!(w.cycle_arrange(&config, true, AREA));
        assert_eq!(w.arrange(), Arrange::Master);
        assert!(!w.is_zoomed());
        assert!(w.cycle_arrange(&config, true, AREA));
        assert_eq!(w.arrange(), Arrange::Grid);
        assert!(w.cycle_arrange(&config, false, AREA));
        assert!(w.cycle_arrange(&config, false, AREA));
        assert_eq!(w.arrange(), Arrange::Split);
        assert!(w.cycle_arrange(&config, false, AREA));
        assert_eq!(w.arrange(), Arrange::Monocle);
        assert_eq!(w.rects(AREA).len(), 1);
        // Eight windows stacked beside a master don't fit in 20 rows (at
        // least 3 each), so the next layout is grid.
        let mut w = ws(1);
        for id in 2..=9 {
            w.insert_tiled(id, Rect::new(0, 0, 200, 60));
        }
        assert_eq!(w.windows().len(), 9);
        let tall = Rect::new(0, 0, 200, 20);
        assert!(w.cycle_arrange(&config, true, tall));
        assert_eq!(w.arrange(), Arrange::Grid);
        // A workspace set up from the config.
        let mut w = ws(2);
        let config = LayoutConfig {
            workspaces: [("4".to_string(), Arrange::Monocle)].into(),
            ..LayoutConfig::default()
        };
        w.configure(&config, 3);
        assert_eq!(w.arrange(), Arrange::Monocle);
        assert_eq!(w.rects(AREA), vec![(2, AREA)]);
    }

    #[test]
    fn preview_does_not_change_anything() {
        let w = ws(1);
        assert_eq!(w.preview_tiled(2, AREA), Some(Rect::new(45, 0, 45, 30)));
        assert_eq!(w, ws(1));
    }
}
