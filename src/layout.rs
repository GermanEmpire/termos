//! The tiling layout: an i3-style split tree of window ids, and which
//! window has the focus. Pure data and geometry, no I/O, so all of it is
//! tested without a terminal.
//!
//! Every node is either a window or a split. A split lays its children out
//! side by side (horizontal) or stacked (vertical), each child getting a
//! share in proportion to its weight (equal until the user resizes).
//! Opening a window splits the focused one; closing a window gives its
//! space back to its siblings, and a split left with one child is replaced
//! by it.
//!
//! The tree is one of several arrangements ([`Arrange`]). The others
//! (master and stack, grid, monocle) only use the tree for the order of
//! the windows and lay them out by that order, so switching back to the
//! split tree finds it as it was.

use ratatui::layout::Rect;
use serde::Deserialize;

/// Identifies a window for the lifetime of the termos process.
pub type WindowId = u64;

/// How a split lays out its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    /// Side by side, left to right.
    Horizontal,
    /// Stacked, top to bottom.
    Vertical,
}

impl Split {
    fn flip(self) -> Self {
        match self {
            Split::Horizontal => Split::Vertical,
            Split::Vertical => Split::Horizontal,
        }
    }
}

/// A direction to move the focus in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    /// The split that runs along this direction's axis.
    fn axis(self) -> Split {
        match self {
            Dir::Left | Dir::Right => Split::Horizontal,
            Dir::Up | Dir::Down => Split::Vertical,
        }
    }
}

/// How a workspace lays out its tiled windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arrange {
    /// The i3-style split tree: every window splits the focused one.
    #[default]
    #[serde(alias = "tree", alias = "tiling", alias = "i3")]
    Split,
    /// One big master window (or a few) on one side, the rest stacked
    /// beside it, as in dwm.
    #[serde(alias = "master-stack", alias = "master_stack", alias = "tall")]
    Master,
    /// Rows and columns of the same size.
    Grid,
    /// The focused window fills the area; the others wait behind it.
    #[serde(alias = "max", alias = "full", alias = "fullscreen")]
    Monocle,
}

impl Arrange {
    pub const ALL: [Arrange; 4] = [
        Arrange::Split,
        Arrange::Master,
        Arrange::Grid,
        Arrange::Monocle,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Arrange::Split => "split",
            Arrange::Master => "master",
            Arrange::Grid => "grid",
            Arrange::Monocle => "monocle",
        }
    }
}

impl std::fmt::Display for Arrange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Which side the master area is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MasterSide {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

impl MasterSide {
    /// The split between the master area and the stack.
    fn split(self) -> Split {
        match self {
            MasterSide::Left | MasterSide::Right => Split::Horizontal,
            MasterSide::Top | MasterSide::Bottom => Split::Vertical,
        }
    }

    /// The master area comes after the stack.
    fn last(self) -> bool {
        matches!(self, MasterSide::Right | MasterSide::Bottom)
    }

    /// The side turned a quarter: left -> top -> right -> bottom.
    fn turn(self) -> Self {
        match self {
            MasterSide::Left => MasterSide::Top,
            MasterSide::Top => MasterSide::Right,
            MasterSide::Right => MasterSide::Bottom,
            MasterSide::Bottom => MasterSide::Left,
        }
    }
}

/// The `[layout]` table: the arrangement each workspace starts with, the
/// ones the layout keys cycle through, and the master area.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LayoutConfig {
    /// The arrangement of every workspace not named in `workspaces`.
    pub default: Arrange,
    /// What `next_layout` and `prev_layout` go through, in order.
    pub cycle: Vec<Arrange>,
    /// The master area's share of the screen, in percent.
    pub master_ratio: u16,
    /// How many windows share the master area.
    pub masters: usize,
    pub master_side: MasterSide,
    /// Workspace number ("1" to "9") to its own arrangement.
    pub workspaces: std::collections::BTreeMap<String, Arrange>,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            default: Arrange::Split,
            cycle: Arrange::ALL.to_vec(),
            master_ratio: 55,
            masters: 1,
            master_side: MasterSide::Left,
            workspaces: Default::default(),
        }
    }
}

impl LayoutConfig {
    pub fn check(&self) -> anyhow::Result<()> {
        if self.cycle.is_empty() {
            anyhow::bail!("[layout] cycle needs at least one layout");
        }
        if !(10..=90).contains(&self.master_ratio) {
            anyhow::bail!("[layout] master_ratio must be 10 to 90 (percent)");
        }
        if self.masters > 9 {
            anyhow::bail!("[layout] masters must be 0 to 9");
        }
        for key in self.workspaces.keys() {
            if !matches!(key.parse::<usize>(), Ok(1..=9)) {
                anyhow::bail!("[layout.workspaces] \"{key}\" is not a workspace: use 1 to 9");
            }
        }
        Ok(())
    }

    /// The arrangement workspace `index` (from 0) starts with.
    pub fn arrange_for(&self, index: usize) -> Arrange {
        self.workspaces
            .iter()
            .find(|(k, _)| k.parse::<usize>().ok() == Some(index + 1))
            .map_or(self.default, |(_, a)| *a)
    }

    /// Set up workspace `index`'s layout from this table.
    pub fn apply(&self, index: usize, layout: &mut Layout) {
        layout.set_arrange(self.arrange_for(index));
        layout.set_master(self.master_ratio * 10, self.masters, self.master_side);
    }

    /// The arrangement after (or before) `from` in the cycle. One not in
    /// the cycle goes to its first (or last) entry.
    pub fn next(&self, from: Arrange, forward: bool) -> Arrange {
        let n = self.cycle.len();
        match self.cycle.iter().position(|&a| a == from) {
            Some(i) if forward => self.cycle[(i + 1) % n],
            Some(i) => self.cycle[(i + n - 1) % n],
            None if forward => self.cycle[0],
            None => self.cycle[n - 1],
        }
    }
}

/// The master area's share, in per mille, at the most and least.
pub const RATIO_MIN: u16 = 100;
pub const RATIO_MAX: u16 = 900;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Window(WindowId),
    Split {
        split: Split,
        children: Vec<Node>,
        /// One weight per child: its share of the split's length.
        weights: Vec<u32>,
    },
}

/// The weight of a child in a split nobody has resized.
const WEIGHT: u32 = 1000;

/// The smallest window, borders included: room for a few columns and one
/// line of text inside the frame.
pub const MIN_WIDTH: u16 = 8;
pub const MIN_HEIGHT: u16 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    root: Option<Node>,
    focus: Option<WindowId>,
    arrange: Arrange,
    /// The master area's share of the length, in per mille.
    ratio: u16,
    /// How many windows share the master area (0: all are stacked).
    masters: usize,
    side: MasterSide,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            root: None,
            focus: None,
            arrange: Arrange::Split,
            ratio: 550,
            masters: 1,
            side: MasterSide::Left,
        }
    }
}

impl Layout {
    pub fn arrange(&self) -> Arrange {
        self.arrange
    }

    pub fn set_arrange(&mut self, arrange: Arrange) {
        self.arrange = arrange;
    }

    /// Set the master area's share (per mille), side and window count.
    pub fn set_master(&mut self, ratio: u16, masters: usize, side: MasterSide) {
        self.ratio = ratio.clamp(RATIO_MIN, RATIO_MAX);
        self.masters = masters;
        self.side = side;
    }

    pub fn masters(&self) -> usize {
        self.masters
    }

    /// One window more (`more`) or fewer in the master area. Returns
    /// whether the count changed and every window still fits.
    pub fn change_masters(&mut self, more: bool, area: Rect) -> bool {
        let n = self.windows().len();
        let old = self.masters;
        let new = if more {
            // More masters than windows changes nothing on screen.
            (old.min(n) + 1).min(n)
        } else {
            old.min(n).saturating_sub(1)
        };
        if new == old {
            return false;
        }
        self.masters = new;
        if self.arrange == Arrange::Master && !self.fits(area) {
            self.masters = old;
            return false;
        }
        true
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn focused(&self) -> Option<WindowId> {
        self.focus
    }

    /// Focus a window, if it is in the layout.
    pub fn set_focus(&mut self, id: WindowId) {
        if self.windows().contains(&id) {
            self.focus = Some(id);
        }
    }

    /// All windows, in reading order (depth first, left to right and top
    /// to bottom).
    pub fn windows(&self) -> Vec<WindowId> {
        fn walk(node: &Node, out: &mut Vec<WindowId>) {
            match node {
                Node::Window(id) => out.push(*id),
                Node::Split { children, .. } => children.iter().for_each(|c| walk(c, out)),
            }
        }
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            walk(root, &mut out);
        }
        out
    }

    /// Add a window next to the focused one and focus it. If the focused
    /// window's split already runs in direction `split`, the new window
    /// joins it as the next sibling; otherwise the focused window is split
    /// in two.
    pub fn insert(&mut self, id: WindowId, split: Split) {
        let new = Node::Window(id);
        match (&mut self.root, self.focus) {
            (None, _) | (_, None) => self.root = Some(new),
            (Some(root), Some(focus)) => {
                insert_at(root, focus, new, split);
            }
        }
        self.focus = Some(id);
    }

    /// Remove a window. If it had the focus, the focus moves to the window
    /// before it in reading order, or the one after it when it was first.
    pub fn remove(&mut self, id: WindowId) {
        let order = self.windows();
        let Some(pos) = order.iter().position(|&w| w == id) else {
            return;
        };
        if self.focus == Some(id) {
            self.focus = if pos > 0 {
                Some(order[pos - 1])
            } else {
                order.get(1).copied()
            };
        }
        let root = self.root.take().expect("a layout with windows has a root");
        self.root = remove_from(root, id);
    }

    /// Flip the split that holds the focused window between side by side
    /// and stacked. Does nothing when there is only one window.
    pub fn toggle_split(&mut self) {
        match self.arrange {
            Arrange::Split => {}
            // The master area turns to the next side.
            Arrange::Master => {
                self.side = self.side.turn();
                return;
            }
            Arrange::Grid | Arrange::Monocle => return,
        }
        if let (Some(root), Some(focus)) = (&mut self.root, self.focus)
            && let Some(Node::Split { split, .. }) = parent_of(root, focus)
        {
            *split = split.flip();
        }
    }

    /// Swap the focused window with its neighbour in `dir`. The focus
    /// stays with the window that moved. Returns whether anything moved.
    pub fn swap_dir(&mut self, dir: Dir, area: Rect) -> bool {
        let Some(focus) = self.focus else {
            return false;
        };
        let other = if self.arrange == Arrange::Monocle {
            self.cycled(forward(dir)).filter(|&w| w != focus)
        } else {
            self.neighbour(dir, area)
        };
        let Some(other) = other else {
            return false;
        };
        if let Some(root) = &mut self.root {
            swap_ids(root, focus, other);
        }
        true
    }

    /// Grow (`Right`, `Down`) or shrink (`Left`, `Up`) the focused window by
    /// `cells` along that axis. The space comes from, or goes to, its
    /// neighbour in the nearest split that runs along that axis. Returns
    /// whether anything changed; a resize that would leave any window
    /// below the minimum size is refused.
    pub fn resize(&mut self, dir: Dir, cells: u16, area: Rect) -> bool {
        let (Some(focus), Some(root)) = (self.focus, &self.root) else {
            return false;
        };
        let grow = matches!(dir, Dir::Right | Dir::Down);
        match self.arrange {
            Arrange::Split => {}
            Arrange::Master => return self.resize_master(focus, dir.axis(), grow, cells, area),
            Arrange::Grid | Arrange::Monocle => return false,
        }
        let mut root = root.clone();
        if resize_in(&mut root, area, focus, dir.axis(), grow, cells) != Some(true) {
            return false;
        }
        let old = self.root.replace(root);
        if self.fits(area) {
            true
        } else {
            self.root = old;
            false
        }
    }

    /// Swap two windows' places. Returns whether both are here.
    pub fn swap(&mut self, a: WindowId, b: WindowId) -> bool {
        let windows = self.windows();
        if a == b || !windows.contains(&a) || !windows.contains(&b) {
            return false;
        }
        if let Some(root) = &mut self.root {
            swap_ids(root, a, b);
        }
        true
    }

    /// Whether window `id` shares its `side` edge with another window, so
    /// dragging that edge resizes them.
    pub fn has_edge(&self, id: WindowId, side: Dir) -> bool {
        match self.arrange {
            Arrange::Split => {}
            Arrange::Master => return self.master_edge(id, side),
            Arrange::Grid | Arrange::Monocle => return false,
        }
        self.root
            .as_ref()
            .is_some_and(|root| edge_in(root, id, side))
    }

    /// Move the `side` edge of window `id` to the cell `target` (the first
    /// cell past the edge, such as the next window's first column), as
    /// when it is dragged with the mouse. The window that shares the edge
    /// gives or takes the room. Refused (`false`, nothing changes) when it
    /// would leave a window below the minimum size or nothing moved.
    pub fn drag_edge(&mut self, id: WindowId, side: Dir, target: u16, area: Rect) -> bool {
        match self.arrange {
            Arrange::Split => {}
            Arrange::Master => {
                if !self.master_edge(id, side) {
                    return false;
                }
                // The boundary between the master area and the stack.
                let (start, len) = match self.side.split() {
                    Split::Horizontal => (area.x, area.width),
                    Split::Vertical => (area.y, area.height),
                };
                let len = u32::from(len.max(1));
                let offset = u32::from(target.saturating_sub(start)).min(len);
                // `divide` rounds the boundary down, so round up to land
                // on the target cell.
                let before = (offset * 1000).div_ceil(len).min(1000);
                let ratio = if self.side.last() {
                    1000 - before
                } else {
                    before
                };
                return self.set_ratio(ratio.min(1000) as u16, area);
            }
            Arrange::Grid | Arrange::Monocle => return false,
        }
        let Some(root) = &self.root else {
            return false;
        };
        let mut root = root.clone();
        if !set_edge(&mut root, area, id, side, target) {
            return false;
        }
        let old = self.root.replace(root);
        if self.fits(area) && old != self.root {
            true
        } else {
            self.root = old;
            false
        }
    }

    /// Where each window goes inside `area`, frame included.
    pub fn rects(&self, area: Rect) -> Vec<(WindowId, Rect)> {
        let mut out = Vec::new();
        let Some(root) = &self.root else {
            return out;
        };
        match self.arrange {
            Arrange::Split => place(root, area, &mut out),
            Arrange::Master => {
                let order = self.windows();
                let parts = master_stack(area, order.len(), self.masters, self.ratio, self.side);
                out.extend(order.into_iter().zip(parts));
            }
            Arrange::Grid => {
                let order = self.windows();
                let parts = grid(area, order.len());
                out.extend(order.into_iter().zip(parts));
            }
            Arrange::Monocle => out.extend(self.focus.map(|id| (id, area))),
        }
        out
    }

    /// Whether window `id` is in the master area.
    fn is_master(&self, id: WindowId) -> bool {
        self.windows()
            .iter()
            .position(|&w| w == id)
            .is_some_and(|i| i < self.masters)
    }

    /// Whether the master area and the stack both have windows.
    fn has_both(&self) -> bool {
        let n = self.windows().len();
        self.masters > 0 && self.masters < n
    }

    /// Whether window `id`'s `side` edge is the boundary between the
    /// master area and the stack.
    fn master_edge(&self, id: WindowId, side: Dir) -> bool {
        if !self.has_both() || side.axis() != self.side.split() {
            return false;
        }
        // Towards the stack from a master, towards the masters from the
        // stack.
        let towards_end = matches!(side, Dir::Right | Dir::Down);
        self.is_master(id) == (towards_end != self.side.last())
    }

    /// Resize the master area in master and stack: growing a master
    /// grows the area, growing a stacked window shrinks it.
    fn resize_master(
        &mut self,
        focus: WindowId,
        axis: Split,
        grow: bool,
        cells: u16,
        area: Rect,
    ) -> bool {
        if !self.has_both() || axis != self.side.split() {
            return false;
        }
        let len = match axis {
            Split::Horizontal => area.width,
            Split::Vertical => area.height,
        }
        .max(1);
        let delta = (u32::from(cells) * 1000).div_ceil(u32::from(len)).max(1) as i32;
        let bigger = grow == self.is_master(focus);
        let ratio = i32::from(self.ratio) + if bigger { delta } else { -delta };
        self.set_ratio(ratio.clamp(0, 1000) as u16, area)
    }

    /// Set the master area's share, if every window still fits and it
    /// stays within the limits. Returns whether it changed.
    fn set_ratio(&mut self, ratio: u16, area: Rect) -> bool {
        let ratio = ratio.clamp(RATIO_MIN, RATIO_MAX);
        if ratio == self.ratio {
            return false;
        }
        let old = self.ratio;
        let before = self.rects(area);
        self.ratio = ratio;
        // Refused below the minimum size, or when no cell moved.
        if !self.fits(area) || self.rects(area) == before {
            self.ratio = old;
            return false;
        }
        true
    }

    /// The window `forward` (or back) from the focused one in reading
    /// order, wrapping around.
    fn cycled(&self, forward: bool) -> Option<WindowId> {
        let order = self.windows();
        let pos = order.iter().position(|&w| Some(w) == self.focus)?;
        let n = order.len();
        Some(
            order[if forward {
                (pos + 1) % n
            } else {
                (pos + n - 1) % n
            }],
        )
    }

    /// The split a new window should use: along the focused window's
    /// longer side, so repeated opens make a grid. Cells are about twice as
    /// tall as they are wide, hence the factor of two.
    pub fn auto_split(&self, area: Rect) -> Split {
        // By the split tree, whatever the arrangement, so the tree stays
        // a grid for when it is the arrangement again.
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            place(root, area, &mut out);
        }
        let focused = out
            .into_iter()
            .find_map(|(id, r)| (Some(id) == self.focus).then_some(r));
        match focused {
            Some(r) if r.width < r.height.saturating_mul(2) => Split::Vertical,
            _ => Split::Horizontal,
        }
    }

    /// Whether every window still has at least the minimum size in `area`.
    pub fn fits(&self, area: Rect) -> bool {
        self.rects(area)
            .iter()
            .all(|(_, r)| r.width >= MIN_WIDTH && r.height >= MIN_HEIGHT)
    }

    /// Move the focus to the nearest window in `dir`, if there is one.
    /// Returns whether the focus changed.
    pub fn focus_dir(&mut self, dir: Dir, area: Rect) -> bool {
        // Monocle shows one window: the directions page through them.
        let next = if self.arrange == Arrange::Monocle {
            self.cycled(forward(dir)).filter(|&w| Some(w) != self.focus)
        } else {
            self.neighbour(dir, area)
        };
        match next {
            Some(id) => {
                self.focus = Some(id);
                true
            }
            None => false,
        }
    }

    /// The nearest window in `dir` from the focused one.
    fn neighbour(&self, dir: Dir, area: Rect) -> Option<WindowId> {
        let focus = self.focus?;
        nearest(&self.rects(area), focus, dir)
    }

    /// Move the focus to the next (or previous) window in reading order,
    /// wrapping around. Workspaces cycle through floating windows too.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn focus_cycle(&mut self, forward: bool) {
        let order = self.windows();
        let Some(pos) = self.focus.and_then(|f| order.iter().position(|&w| w == f)) else {
            return;
        };
        let n = order.len();
        let next = if forward {
            (pos + 1) % n
        } else {
            (pos + n - 1) % n
        };
        self.focus = Some(order[next]);
    }
}

/// Right and down page forward, left and up back.
fn forward(dir: Dir) -> bool {
    matches!(dir, Dir::Right | Dir::Down)
}

/// The rectangles of `n` windows in master and stack: the first
/// `masters` share the master area, `ratio` per mille of the area on
/// `side`; the rest share the stack. With no window on one side the
/// other side takes the whole area.
fn master_stack(area: Rect, n: usize, masters: usize, ratio: u16, side: MasterSide) -> Vec<Rect> {
    if n == 0 {
        return Vec::new();
    }
    let m = masters.min(n);
    let split = side.split();
    let across = split.flip();
    if m == 0 || m == n {
        return divide(area, across, &vec![WEIGHT; n]);
    }
    let ratio = u32::from(ratio.clamp(RATIO_MIN, RATIO_MAX));
    let weights = if side.last() {
        [1000 - ratio, ratio]
    } else {
        [ratio, 1000 - ratio]
    };
    let halves = divide(area, split, &weights);
    let (master, stack) = if side.last() {
        (halves[1], halves[0])
    } else {
        (halves[0], halves[1])
    };
    let mut out = divide(master, across, &vec![WEIGHT; m]);
    out.extend(divide(stack, across, &vec![WEIGHT; n - m]));
    out
}

/// The rectangles of `n` windows in a grid: as many columns as make the
/// cells closest to square on screen (a cell is about twice as tall as
/// wide), filled row by row; a last row that is not full is shared by
/// the windows on it.
fn grid(area: Rect, n: usize) -> Vec<Rect> {
    if n == 0 {
        return Vec::new();
    }
    let badness = |cols: usize| {
        let rows = n.div_ceil(cols);
        let w = f64::from(area.width.max(1)) / cols as f64;
        let h = f64::from(area.height.max(1)) * 2.0 / rows as f64;
        let aspect = if w > h { w / h } else { h / w };
        // Empty cells in the last row count against it too.
        aspect + (rows * cols - n) as f64 * 0.1
    };
    let cols = (1..=n)
        .min_by(|&a, &b| badness(a).total_cmp(&badness(b)))
        .unwrap_or(1);
    let rows = n.div_ceil(cols);
    let mut out = Vec::with_capacity(n);
    for (r, row) in divide(area, Split::Vertical, &vec![WEIGHT; rows])
        .into_iter()
        .enumerate()
    {
        let count = (n - r * cols).min(cols);
        out.extend(divide(row, Split::Horizontal, &vec![WEIGHT; count]));
    }
    out
}

/// The window nearest to window `from` in direction `dir`, among `rects`.
pub fn nearest(rects: &[(WindowId, Rect)], from: WindowId, dir: Dir) -> Option<WindowId> {
    let &(_, origin) = rects.iter().find(|(id, _)| *id == from)?;
    rects
        .iter()
        .filter(|(id, _)| *id != from)
        .filter_map(|&(id, to)| neighbour_score(origin, to, dir).map(|score| (score, id)))
        .min()
        .map(|(_, id)| id)
}

/// The area inside a window's frame, where its app is drawn.
pub fn inner(rect: Rect) -> Rect {
    Rect {
        x: rect.x.saturating_add(1),
        y: rect.y.saturating_add(1),
        width: rect.width.saturating_sub(2),
        height: rect.height.saturating_sub(2),
    }
}

fn insert_at(node: &mut Node, focus: WindowId, new: Node, split: Split) -> bool {
    match node {
        Node::Window(id) if *id == focus => {
            let old = std::mem::replace(node, Node::Window(focus));
            *node = Node::Split {
                split,
                children: vec![old, new],
                weights: vec![WEIGHT, WEIGHT],
            };
            true
        }
        Node::Window(_) => false,
        Node::Split {
            split: own,
            children,
            weights,
        } => {
            // The focused window is a direct child and this split already
            // runs the right way: add a sibling after it, with the average
            // share (so equal shares stay equal).
            if *own == split
                && let Some(i) = children.iter().position(|c| *c == Node::Window(focus))
            {
                let avg = weights.iter().map(|&w| w as u64).sum::<u64>() / weights.len() as u64;
                children.insert(i + 1, new);
                weights.insert(i + 1, (avg as u32).max(1));
                return true;
            }
            let mut new = Some(new);
            for child in children.iter_mut() {
                if contains(child, focus) {
                    return insert_at(child, focus, new.take().unwrap(), split);
                }
            }
            false
        }
    }
}

fn contains(node: &Node, id: WindowId) -> bool {
    match node {
        Node::Window(w) => *w == id,
        Node::Split { children, .. } => children.iter().any(|c| contains(c, id)),
    }
}

/// The split that directly holds window `id`.
fn parent_of(node: &mut Node, id: WindowId) -> Option<&mut Node> {
    let Node::Split { children, .. } = node else {
        return None;
    };
    if children.contains(&Node::Window(id)) {
        return Some(node);
    }
    let Node::Split { children, .. } = node else {
        unreachable!()
    };
    children.iter_mut().find_map(|c| parent_of(c, id))
}

/// Remove window `id`, collapsing splits left with one child or none.
fn remove_from(node: Node, id: WindowId) -> Option<Node> {
    match node {
        Node::Window(w) if w == id => None,
        Node::Window(_) => Some(node),
        Node::Split {
            split,
            children,
            weights,
        } => {
            let (mut children, weights): (Vec<Node>, Vec<u32>) = children
                .into_iter()
                .zip(weights)
                .filter_map(|(c, w)| remove_from(c, id).map(|c| (c, w)))
                .unzip();
            match children.len() {
                0 => None,
                1 => children.pop(),
                _ => Some(Node::Split {
                    split,
                    children,
                    weights,
                }),
            }
        }
    }
}

/// Swap two windows' places in the tree.
fn swap_ids(node: &mut Node, a: WindowId, b: WindowId) {
    match node {
        Node::Window(id) if *id == a => *id = b,
        Node::Window(id) if *id == b => *id = a,
        Node::Window(_) => {}
        Node::Split { children, .. } => children.iter_mut().for_each(|c| swap_ids(c, a, b)),
    }
}

/// Resize window `focus` inside `node` (which fills `area`) by `cells`
/// along `axis`, in the deepest split along that axis that holds it.
/// `None` when no such split holds it; `Some(false)` when the neighbour
/// has no room to give.
fn resize_in(
    node: &mut Node,
    area: Rect,
    focus: WindowId,
    axis: Split,
    grow: bool,
    cells: u16,
) -> Option<bool> {
    let Node::Split {
        split,
        children,
        weights,
    } = node
    else {
        return None;
    };
    let i = children.iter().position(|c| contains(c, focus))?;
    let rect = divide(area, *split, weights)[i];
    if let Some(done) = resize_in(&mut children[i], rect, focus, axis, grow, cells) {
        return Some(done);
    }
    if *split != axis {
        return None;
    }
    let len = match axis {
        Split::Horizontal => area.width,
        Split::Vertical => area.height,
    }
    .max(1) as u64;
    let total: u64 = weights.iter().map(|&w| w as u64).sum();
    // At least one weight unit, so a press always does something.
    let delta = (cells as u64 * total).div_ceil(len).max(1);
    let j = if i + 1 < weights.len() { i + 1 } else { i - 1 };
    let (from, to) = if grow { (j, i) } else { (i, j) };
    if weights[from] as u64 <= delta {
        return Some(false);
    }
    weights[from] -= delta as u32;
    weights[to] += delta as u32;
    Some(true)
}

/// The child next to child `i` on `side`, in a split along that side's
/// axis with `n` children.
fn beside(i: usize, n: usize, side: Dir) -> Option<usize> {
    match side {
        Dir::Right | Dir::Down => (i + 1 < n).then_some(i + 1),
        Dir::Left | Dir::Up => i.checked_sub(1),
    }
}

fn edge_in(node: &Node, id: WindowId, side: Dir) -> bool {
    let Node::Split {
        split, children, ..
    } = node
    else {
        return false;
    };
    let Some(i) = children.iter().position(|c| contains(c, id)) else {
        return false;
    };
    (*split == side.axis() && beside(i, children.len(), side).is_some())
        || edge_in(&children[i], id, side)
}

/// Move the boundary on window `id`'s `side` in the deepest split along
/// that axis where it has a neighbour on that side.
fn set_edge(node: &mut Node, area: Rect, id: WindowId, side: Dir, target: u16) -> bool {
    let Node::Split {
        split,
        children,
        weights,
    } = node
    else {
        return false;
    };
    let Some(i) = children.iter().position(|c| contains(c, id)) else {
        return false;
    };
    let rect = divide(area, *split, weights)[i];
    if set_edge(&mut children[i], rect, id, side, target) {
        return true;
    }
    if *split != side.axis() {
        return false;
    }
    let Some(j) = beside(i, children.len(), side) else {
        return false;
    };
    // The boundary is where child `b` starts.
    let b = i.max(j);
    let (start, total) = match split {
        Split::Horizontal => (area.x, area.width),
        Split::Vertical => (area.y, area.height),
    };
    let total = u64::from(total.max(1));
    let offset = u64::from(target.saturating_sub(start)).min(total);
    let sum: u64 = weights.iter().map(|&w| u64::from(w)).sum();
    let before: u64 = weights[..b - 1].iter().map(|&w| u64::from(w)).sum();
    let pair = u64::from(weights[b - 1]) + u64::from(weights[b]);
    // `divide` rounds each edge down, so round the weight up to land on
    // the target cell.
    let want = (offset * sum).div_ceil(total);
    let first = want.saturating_sub(before).clamp(1, pair - 1);
    weights[b - 1] = first as u32;
    weights[b] = (pair - first) as u32;
    true
}

fn place(node: &Node, area: Rect, out: &mut Vec<(WindowId, Rect)>) {
    match node {
        Node::Window(id) => out.push((*id, area)),
        Node::Split {
            split,
            children,
            weights,
        } => {
            for (child, rect) in children.iter().zip(divide(area, *split, weights)) {
                place(child, rect, out);
            }
        }
    }
}

/// Cut `area` into parts in proportion to `weights`. Each edge is rounded
/// down, so equal weights give the leftover cells to the last parts.
fn divide(area: Rect, split: Split, weights: &[u32]) -> Vec<Rect> {
    let total = match split {
        Split::Horizontal => area.width,
        Split::Vertical => area.height,
    } as u64;
    let sum: u64 = weights.iter().map(|&w| w as u64).sum::<u64>().max(1);
    let mut acc = 0u64;
    let mut start = 0u16;
    weights
        .iter()
        .map(|&w| {
            acc += w as u64;
            let end = (total * acc / sum) as u16;
            let len = end - start;
            let rect = match split {
                Split::Horizontal => Rect::new(area.x + start, area.y, len, area.height),
                Split::Vertical => Rect::new(area.x, area.y + start, area.width, len),
            };
            start = end;
            rect
        })
        .collect()
}

/// How good `to` is as the window in direction `dir` from `from`: lower is
/// better, `None` when it is not in that direction at all. Windows must
/// overlap `from` on the other axis; then the nearest wins, then the one
/// with the most overlap, then the one closest to `from`'s top or left.
fn neighbour_score(from: Rect, to: Rect, dir: Dir) -> Option<(u16, i32, u16)> {
    let overlap = |a0: u16, a1: u16, b0: u16, b1: u16| a1.min(b1) as i32 - a0.max(b0) as i32;
    let (gap, overlap, skew) = match dir {
        Dir::Left if to.right() <= from.left() => (
            from.left() - to.right(),
            overlap(from.top(), from.bottom(), to.top(), to.bottom()),
            to.top().abs_diff(from.top()),
        ),
        Dir::Right if to.left() >= from.right() => (
            to.left() - from.right(),
            overlap(from.top(), from.bottom(), to.top(), to.bottom()),
            to.top().abs_diff(from.top()),
        ),
        Dir::Up if to.bottom() <= from.top() => (
            from.top() - to.bottom(),
            overlap(from.left(), from.right(), to.left(), to.right()),
            to.left().abs_diff(from.left()),
        ),
        Dir::Down if to.top() >= from.bottom() => (
            to.top() - from.bottom(),
            overlap(from.left(), from.right(), to.left(), to.right()),
            to.left().abs_diff(from.left()),
        ),
        _ => return None,
    };
    (overlap > 0).then_some((gap, -overlap, skew))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 40,
    };

    fn rect_of(layout: &Layout, id: WindowId) -> Rect {
        layout
            .rects(AREA)
            .into_iter()
            .find(|(w, _)| *w == id)
            .unwrap()
            .1
    }

    #[test]
    fn dragging_an_edge_moves_the_boundary() {
        let mut l = grid(3); // 1 | (2 over 3)
        assert!(l.has_edge(1, Dir::Right));
        assert!(!l.has_edge(1, Dir::Left));
        assert!(l.has_edge(2, Dir::Down));
        assert!(l.has_edge(3, Dir::Left));
        assert!(!l.has_edge(3, Dir::Down));
        // Window 2 starts at column 50; drag the boundary to 60.
        assert!(l.drag_edge(1, Dir::Right, 60, AREA));
        assert_eq!(rect_of(&l, 1), Rect::new(0, 0, 60, 40));
        assert_eq!(rect_of(&l, 3).x, 60);
        // From the other side, too.
        assert!(l.drag_edge(3, Dir::Left, 30, AREA));
        assert_eq!(rect_of(&l, 1).width, 30);
        // The stacked pair.
        assert!(l.drag_edge(2, Dir::Down, 10, AREA));
        assert_eq!(rect_of(&l, 2).height, 10);
        assert_eq!(rect_of(&l, 3), Rect::new(30, 10, 70, 30));
        // Never below the minimum size.
        assert!(!l.drag_edge(1, Dir::Right, 2, AREA));
        assert_eq!(rect_of(&l, 1).width, 30);
        // No neighbour that way.
        assert!(!l.drag_edge(1, Dir::Left, 5, AREA));
    }

    #[test]
    fn swap_two_windows() {
        let mut l = grid(2);
        assert!(l.swap(1, 2));
        assert_eq!(rect_of(&l, 2).x, 0);
        assert!(!l.swap(1, 1));
        assert!(!l.swap(1, 9));
    }

    /// Open windows 1 to n with automatic split directions.
    fn grid(n: WindowId) -> Layout {
        let mut l = Layout::default();
        for id in 1..=n {
            let split = l.auto_split(AREA);
            l.insert(id, split);
        }
        l
    }

    #[test]
    fn first_window_fills_the_area() {
        let l = grid(1);
        assert_eq!(l.rects(AREA), vec![(1, AREA)]);
        assert_eq!(l.focused(), Some(1));
    }

    #[test]
    fn four_windows_make_a_grid() {
        let mut l = grid(2);
        // Two side by side, then split each one top and bottom.
        l.set_focus(1);
        let s = l.auto_split(AREA);
        l.insert(3, s);
        l.set_focus(2);
        let s = l.auto_split(AREA);
        l.insert(4, s);
        assert_eq!(rect_of(&l, 1), Rect::new(0, 0, 50, 20));
        assert_eq!(rect_of(&l, 3), Rect::new(0, 20, 50, 20));
        assert_eq!(rect_of(&l, 2), Rect::new(50, 0, 50, 20));
        assert_eq!(rect_of(&l, 4), Rect::new(50, 20, 50, 20));
        assert_eq!(l.windows(), vec![1, 3, 2, 4]);
    }

    #[test]
    fn repeated_opens_split_the_longer_side() {
        let l = grid(4);
        // 100x40: side by side, then the right half (50x40) is taller than
        // wide in cells-as-pixels, so it stacks, and so on.
        assert_eq!(rect_of(&l, 1), Rect::new(0, 0, 50, 40));
        assert_eq!(rect_of(&l, 2), Rect::new(50, 0, 50, 20));
        assert_eq!(rect_of(&l, 3), Rect::new(50, 20, 25, 20));
        assert_eq!(rect_of(&l, 4), Rect::new(75, 20, 25, 20));
    }

    #[test]
    fn same_direction_adds_a_sibling() {
        let mut l = Layout::default();
        l.insert(1, Split::Horizontal);
        l.insert(2, Split::Horizontal);
        l.insert(3, Split::Horizontal);
        let widths: Vec<u16> = l.rects(AREA).iter().map(|(_, r)| r.width).collect();
        assert_eq!(widths, vec![33, 33, 34]);
        assert_eq!(l.windows(), vec![1, 2, 3]);
    }

    #[test]
    fn remove_collapses_and_moves_focus() {
        let mut l = grid(3);
        l.remove(3);
        assert_eq!(l.focused(), Some(2));
        assert_eq!(rect_of(&l, 2), Rect::new(50, 0, 50, 40));
        l.set_focus(1);
        l.remove(1);
        assert_eq!(l.focused(), Some(2));
        assert_eq!(l.rects(AREA), vec![(2, AREA)]);
        l.remove(2);
        assert!(l.is_empty());
        assert_eq!(l.focused(), None);
        // Removing an unknown window is harmless.
        l.remove(9);
    }

    #[test]
    fn removing_an_unfocused_window_keeps_focus() {
        let mut l = grid(3);
        l.set_focus(1);
        l.remove(2);
        assert_eq!(l.focused(), Some(1));
        assert_eq!(l.windows(), vec![1, 3]);
    }

    #[test]
    fn toggle_split_flips_the_focused_windows_split() {
        let mut l = grid(2);
        l.toggle_split();
        assert_eq!(rect_of(&l, 1), Rect::new(0, 0, 100, 20));
        assert_eq!(rect_of(&l, 2), Rect::new(0, 20, 100, 20));
        // A lone window has no split to flip.
        let mut single = grid(1);
        single.toggle_split();
        assert_eq!(single, grid(1));
    }

    #[test]
    fn directional_focus() {
        let mut l = grid(4);
        // 1 | 2 over (3 | 4)
        l.set_focus(1);
        assert!(l.focus_dir(Dir::Right, AREA));
        assert_eq!(l.focused(), Some(2));
        assert!(l.focus_dir(Dir::Down, AREA));
        assert_eq!(l.focused(), Some(3));
        assert!(l.focus_dir(Dir::Right, AREA));
        assert_eq!(l.focused(), Some(4));
        assert!(!l.focus_dir(Dir::Right, AREA));
        assert!(l.focus_dir(Dir::Up, AREA));
        assert_eq!(l.focused(), Some(2));
        assert!(l.focus_dir(Dir::Left, AREA));
        assert_eq!(l.focused(), Some(1));
        assert!(!l.focus_dir(Dir::Up, AREA));
    }

    #[test]
    fn focus_cycles_in_reading_order() {
        let mut l = grid(3);
        l.focus_cycle(true);
        assert_eq!(l.focused(), Some(1));
        l.focus_cycle(false);
        assert_eq!(l.focused(), Some(3));
    }

    #[test]
    fn fits_rejects_tiny_windows() {
        let mut l = Layout::default();
        let small = Rect::new(0, 0, 20, 5);
        l.insert(1, Split::Horizontal);
        l.insert(2, Split::Horizontal);
        assert!(l.fits(small));
        l.insert(3, Split::Horizontal);
        assert!(!l.fits(small));
    }

    #[test]
    fn swap_moves_the_focused_window() {
        let mut l = grid(3);
        // 1 | (2 over 3), focus on 3.
        assert!(l.swap_dir(Dir::Left, AREA));
        assert_eq!(l.focused(), Some(3));
        assert_eq!(rect_of(&l, 3), Rect::new(0, 0, 50, 40));
        assert_eq!(rect_of(&l, 1), Rect::new(50, 20, 50, 20));
        assert!(!l.swap_dir(Dir::Left, AREA));
        assert!(!grid(1).swap_dir(Dir::Right, AREA));
    }

    #[test]
    fn resize_grows_and_shrinks() {
        let mut l = grid(2);
        assert!(l.resize(Dir::Right, 10, AREA));
        assert_eq!(rect_of(&l, 2), Rect::new(40, 0, 60, 40));
        assert!(l.resize(Dir::Left, 20, AREA));
        assert_eq!(rect_of(&l, 2), Rect::new(60, 0, 40, 40));
        // No vertical split holds window 2.
        assert!(!l.resize(Dir::Down, 1, AREA));
        // Window 1 cannot be squeezed below the minimum.
        assert!(!l.resize(Dir::Right, 90, AREA));
        assert_eq!(rect_of(&l, 2), Rect::new(60, 0, 40, 40));
    }

    #[test]
    fn resize_uses_the_nearest_split_on_that_axis() {
        let mut l = grid(3);
        // 1 | (2 over 3): growing 3 wider takes from 1.
        assert!(l.resize(Dir::Right, 10, AREA));
        assert_eq!(rect_of(&l, 1), Rect::new(0, 0, 40, 40));
        assert_eq!(rect_of(&l, 3), Rect::new(40, 20, 60, 20));
        assert!(l.resize(Dir::Down, 4, AREA));
        assert_eq!(rect_of(&l, 3), Rect::new(40, 16, 60, 24));
    }

    #[test]
    fn new_siblings_keep_custom_shares() {
        let mut l = grid(2);
        l.resize(Dir::Right, 10, AREA);
        l.set_focus(1);
        l.insert(3, Split::Horizontal);
        // Weights 800 | 1000 (the new one gets the average) | 1200.
        let widths: Vec<u16> = l.rects(AREA).iter().map(|(_, r)| r.width).collect();
        assert_eq!(widths.iter().sum::<u16>(), 100);
        assert_eq!(widths, vec![26, 34, 40]);
    }

    fn arranged(n: WindowId, arrange: Arrange) -> Layout {
        let mut l = grid(n);
        l.set_arrange(arrange);
        l
    }

    #[test]
    fn master_and_stack() {
        let l = arranged(4, Arrange::Master);
        // 55% of 100 columns for window 1, the other three stacked.
        assert_eq!(rect_of(&l, 1), Rect::new(0, 0, 55, 40));
        let order = l.windows();
        let stack: Vec<Rect> = order[1..].iter().map(|&w| rect_of(&l, w)).collect();
        assert_eq!(
            stack,
            vec![
                Rect::new(55, 0, 45, 13),
                Rect::new(55, 13, 45, 13),
                Rect::new(55, 26, 45, 14),
            ]
        );
        // One window fills the area; all masters share it.
        assert_eq!(arranged(1, Arrange::Master).rects(AREA), vec![(1, AREA)]);
    }

    #[test]
    fn master_count_and_side() {
        let mut l = arranged(3, Arrange::Master);
        assert!(l.change_masters(true, AREA));
        assert_eq!(rect_of(&l, l.windows()[0]), Rect::new(0, 0, 55, 20));
        assert_eq!(rect_of(&l, l.windows()[1]), Rect::new(0, 20, 55, 20));
        assert!(l.change_masters(true, AREA)); // all three: one column
        assert!(!l.change_masters(true, AREA));
        assert!(l.change_masters(false, AREA));
        assert!(l.change_masters(false, AREA));
        assert!(l.change_masters(false, AREA)); // none: all stacked
        assert!(!l.change_masters(false, AREA));
        assert_eq!(
            l.rects(AREA).iter().filter(|(_, r)| r.width == 100).count(),
            3
        );
        // The side turns with toggle_split: top, then right.
        let mut l = arranged(2, Arrange::Master);
        let first = l.windows()[0];
        l.toggle_split();
        assert_eq!(rect_of(&l, first), Rect::new(0, 0, 100, 22));
        l.toggle_split();
        assert_eq!(rect_of(&l, first), Rect::new(45, 0, 55, 40));
    }

    #[test]
    fn master_ratio_resizes() {
        let mut l = arranged(2, Arrange::Master);
        let (m, s) = (l.windows()[0], l.windows()[1]);
        l.set_focus(m);
        assert!(l.resize(Dir::Right, 10, AREA));
        assert_eq!(rect_of(&l, m).width, 65);
        // Growing the stacked window shrinks the master area.
        l.set_focus(s);
        assert!(l.resize(Dir::Right, 20, AREA));
        assert_eq!(rect_of(&l, m).width, 45);
        // The other axis has nothing to resize.
        assert!(!l.resize(Dir::Down, 1, AREA));
        // Never past the limits.
        for _ in 0..100 {
            l.resize(Dir::Right, 5, AREA);
        }
        assert_eq!(rect_of(&l, m).width, 10);
        // Dragging the boundary with the mouse.
        assert!(l.has_edge(m, Dir::Right));
        assert!(l.has_edge(s, Dir::Left));
        assert!(!l.has_edge(m, Dir::Left));
        assert!(!l.has_edge(s, Dir::Down));
        assert!(l.drag_edge(s, Dir::Left, 70, AREA));
        assert_eq!(rect_of(&l, m).width, 70);
        assert_eq!(rect_of(&l, s).x, 70);
    }

    #[test]
    fn master_on_the_right_drags_too() {
        let mut l = arranged(2, Arrange::Master);
        l.set_master(550, 1, MasterSide::Right);
        let (m, s) = (l.windows()[0], l.windows()[1]);
        assert_eq!(rect_of(&l, m), Rect::new(45, 0, 55, 40));
        assert!(l.has_edge(m, Dir::Left));
        assert!(!l.has_edge(m, Dir::Right));
        assert!(l.drag_edge(s, Dir::Right, 30, AREA));
        assert_eq!(rect_of(&l, s).width, 30);
        assert_eq!(rect_of(&l, m), Rect::new(30, 0, 70, 40));
    }

    #[test]
    fn grid_rows_and_columns() {
        let widths = |n| {
            let l = arranged(n, Arrange::Grid);
            let mut rects: Vec<Rect> = l.rects(AREA).into_iter().map(|(_, r)| r).collect();
            rects.sort_by_key(|r| (r.y, r.x));
            rects
        };
        // 100x40 cells is about 100x80 on screen: two side by side.
        assert_eq!(
            widths(2),
            vec![Rect::new(0, 0, 50, 40), Rect::new(50, 0, 50, 40)]
        );
        // Four make two rows of two.
        assert_eq!(
            widths(4),
            vec![
                Rect::new(0, 0, 50, 20),
                Rect::new(50, 0, 50, 20),
                Rect::new(0, 20, 50, 20),
                Rect::new(50, 20, 50, 20),
            ]
        );
        // Three: two on top, the last one shares the bottom row alone.
        let three = widths(3);
        assert_eq!(three[2], Rect::new(0, 20, 100, 20));
        // Grid has no resize.
        let mut l = arranged(4, Arrange::Grid);
        assert!(!l.resize(Dir::Right, 1, AREA));
        assert!(!l.has_edge(1, Dir::Right));
        // Directional focus follows the cells.
        l.set_focus(l.windows()[0]);
        assert!(l.focus_dir(Dir::Down, AREA));
        assert_eq!(l.focused(), Some(l.windows()[2]));
    }

    #[test]
    fn monocle_shows_the_focused_window() {
        let mut l = arranged(3, Arrange::Monocle);
        assert_eq!(l.rects(AREA), vec![(3, AREA)]);
        // The directions page through the windows.
        let order = l.windows();
        assert!(l.focus_dir(Dir::Right, AREA));
        assert_eq!(l.focused(), Some(order[0]));
        assert!(l.focus_dir(Dir::Left, AREA));
        assert_eq!(l.focused(), Some(3));
        // Moving swaps it with the next one in order.
        assert!(l.swap_dir(Dir::Left, AREA));
        assert_eq!(l.focused(), Some(3));
        assert_ne!(l.windows(), order);
        assert!(!arranged(1, Arrange::Monocle).focus_dir(Dir::Right, AREA));
        // Back to the split tree: it is as it was.
        let mut back = arranged(3, Arrange::Monocle);
        back.set_arrange(Arrange::Split);
        assert_eq!(back.rects(AREA), grid(3).rects(AREA));
    }

    #[test]
    fn config_cycle_and_workspaces() {
        let config = LayoutConfig {
            workspaces: [("3".to_string(), Arrange::Monocle)].into(),
            cycle: vec![Arrange::Split, Arrange::Master],
            ..LayoutConfig::default()
        };
        config.check().unwrap();
        assert_eq!(config.arrange_for(0), Arrange::Split);
        assert_eq!(config.arrange_for(2), Arrange::Monocle);
        assert_eq!(config.next(Arrange::Split, true), Arrange::Master);
        assert_eq!(config.next(Arrange::Master, true), Arrange::Split);
        assert_eq!(config.next(Arrange::Monocle, true), Arrange::Split);
        assert_eq!(config.next(Arrange::Monocle, false), Arrange::Master);
        let bad = LayoutConfig {
            workspaces: [("10".to_string(), Arrange::Grid)].into(),
            ..LayoutConfig::default()
        };
        assert!(bad.check().is_err());
        let bad = LayoutConfig {
            cycle: vec![],
            ..LayoutConfig::default()
        };
        assert!(bad.check().is_err());
    }

    #[test]
    fn inner_leaves_room_for_the_frame() {
        assert_eq!(inner(Rect::new(2, 3, 10, 5)), Rect::new(3, 4, 8, 3));
        assert_eq!(inner(Rect::new(0, 0, 1, 1)).area(), 0);
    }
}
