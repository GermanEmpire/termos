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

use ratatui::layout::Rect;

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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layout {
    root: Option<Node>,
    focus: Option<WindowId>,
}

impl Layout {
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
        let Some(other) = self.neighbour(dir, area) else {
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
        let mut root = root.clone();
        let grow = matches!(dir, Dir::Right | Dir::Down);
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
        if let Some(root) = &self.root {
            place(root, area, &mut out);
        }
        out
    }

    /// The focused window's rectangle inside `area`.
    pub fn focused_rect(&self, area: Rect) -> Option<Rect> {
        let focus = self.focus?;
        self.rects(area)
            .into_iter()
            .find_map(|(id, r)| (id == focus).then_some(r))
    }

    /// The split a new window should use: along the focused window's
    /// longer side, so repeated opens make a grid. Cells are about twice as
    /// tall as they are wide, hence the factor of two.
    pub fn auto_split(&self, area: Rect) -> Split {
        match self.focused_rect(area) {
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
        match self.neighbour(dir, area) {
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

    #[test]
    fn inner_leaves_room_for_the_frame() {
        assert_eq!(inner(Rect::new(2, 3, 10, 5)), Rect::new(3, 4, 8, 3));
        assert_eq!(inner(Rect::new(0, 0, 1, 1)).area(), 0);
    }
}
