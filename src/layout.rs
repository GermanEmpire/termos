//! The tiling layout: an i3-style split tree of window ids, and which
//! window has the focus. Pure data and geometry, no I/O, so all of it is
//! tested without a terminal.
//!
//! Every node is either a window or a split. A split lays its children out
//! side by side (horizontal) or stacked (vertical) in equal shares. Opening
//! a window splits the focused one; closing a window gives its space back
//! to its siblings, and a split left with one child is replaced by it.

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

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Window(WindowId),
    Split { split: Split, children: Vec<Node> },
}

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

    /// Focus a window, if it is in the layout. Mouse focus and the window
    /// list menu will use this; for now only the tests do.
    #[cfg_attr(not(test), allow(dead_code))]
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
        let rects = self.rects(area);
        let Some(focus) = self.focus else {
            return false;
        };
        let Some(&(_, from)) = rects.iter().find(|(id, _)| *id == focus) else {
            return false;
        };
        let best = rects
            .iter()
            .filter(|(id, _)| *id != focus)
            .filter_map(|&(id, to)| neighbour_score(from, to, dir).map(|score| (score, id)))
            .min();
        match best {
            Some((_, id)) => {
                self.focus = Some(id);
                true
            }
            None => false,
        }
    }

    /// Move the focus to the next (or previous) window in reading order,
    /// wrapping around.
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
            };
            true
        }
        Node::Window(_) => false,
        Node::Split {
            split: own,
            children,
        } => {
            // The focused window is a direct child and this split already
            // runs the right way: add a sibling after it.
            if *own == split
                && let Some(i) = children.iter().position(|c| *c == Node::Window(focus))
            {
                children.insert(i + 1, new);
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
        Node::Split { split, children } => {
            let mut children: Vec<Node> = children
                .into_iter()
                .filter_map(|c| remove_from(c, id))
                .collect();
            match children.len() {
                0 => None,
                1 => children.pop(),
                _ => Some(Node::Split { split, children }),
            }
        }
    }
}

fn place(node: &Node, area: Rect, out: &mut Vec<(WindowId, Rect)>) {
    match node {
        Node::Window(id) => out.push((*id, area)),
        Node::Split { split, children } => {
            for (child, rect) in children.iter().zip(divide(area, *split, children.len())) {
                place(child, rect, out);
            }
        }
    }
}

/// Cut `area` into `n` equal parts; the last parts get the leftover cells.
fn divide(area: Rect, split: Split, n: usize) -> Vec<Rect> {
    let n = n.max(1) as u16;
    let total = match split {
        Split::Horizontal => area.width,
        Split::Vertical => area.height,
    };
    let (base, extra) = (total / n, total % n);
    let mut offset = 0;
    (0..n)
        .map(|i| {
            let len = base + u16::from(i >= n - extra);
            let rect = match split {
                Split::Horizontal => Rect::new(area.x + offset, area.y, len, area.height),
                Split::Vertical => Rect::new(area.x, area.y + offset, area.width, len),
            };
            offset += len;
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
    fn inner_leaves_room_for_the_frame() {
        assert_eq!(inner(Rect::new(2, 3, 10, 5)), Rect::new(3, 4, 8, 3));
        assert_eq!(inner(Rect::new(0, 0, 1, 1)).area(), 0);
    }
}
