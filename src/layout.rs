use apus::{CELL_HEIGHT as H, CELL_WIDTH as W, Rect};
pub type Id = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}
#[derive(Debug, Clone)]
pub enum Tree {
    Leaf(Id),
    Split {
        across: bool,
        // Fraction of usable space assigned to the first child, before cell snapping.
        ratio: (u32, u32),
        children: Box<[Tree; 2]>,
    },
}
#[derive(Debug, Clone)]
pub struct Tab {
    pub focus: Id,
    pub root: Tree,
    pub maximized: bool,
}
#[derive(Default, Debug, Clone)]
pub struct Tabs {
    pub list: Vec<Tab>,
    pub active: usize,
    pub hide_bar: bool,
    pub bar_start: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Tab(Id),
    Pane(Id),
}
impl Item {
    pub fn id(self) -> Id {
        match self {
            Self::Pane(id) | Self::Tab(id) => id,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Bar(usize),
    Split(Id, Side),
}

#[derive(Clone, Copy, Debug)]
pub struct Pane {
    pub id: Id,
    pub body: Rect,
    /// Terminal grid inside the body. Hit testing still includes the padding.
    pub content: Rect,
}
impl Pane {
    pub fn side(self, x: u32, y: u32) -> Side {
        let r = self.body;
        let dx = (x - r.x) as f32 / r.width as f32 - 0.5;
        let dy = (y - r.y) as f32 / r.height as f32 - 0.5;
        if dy.abs() > dx.abs() {
            if dy < 0. { Side::Top } else { Side::Bottom }
        } else if dx < 0. {
            Side::Left
        } else {
            Side::Right
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Divider {
    pub across: bool,
    anchors: [Id; 2],
    bounds: Rect,
    position: u32,
    first_min: u32,
    second_min: u32,
}

impl Divider {
    pub fn line(&self) -> Rect {
        let r = self.bounds;
        if self.across {
            Rect {
                x: r.x + self.position + W / 2 - 1,
                width: 2,
                ..r
            }
        } else {
            Rect {
                y: (r.y + self.position).saturating_sub(1),
                height: 2,
                ..r
            }
        }
    }

    pub fn hit(&self, x: f64, y: f64) -> bool {
        let r = self.bounds;
        if self.across {
            let start = (r.x + self.position) as f64;
            (start..start + W as f64).contains(&x)
                && (r.y as f64..(r.y + r.height) as f64).contains(&y)
        } else {
            (y - (r.y + self.position) as f64).abs() <= 4.
                && (r.x as f64..(r.x + r.width) as f64).contains(&x)
        }
    }

    pub fn resize(&mut self, tree: &mut Tree, x: f64, y: f64) -> bool {
        let r = self.bounds;
        let (pixel, total, unit) = if self.across {
            (x - r.x as f64 - W as f64 / 2., r.width.saturating_sub(W), W)
        } else {
            (y - r.y as f64, r.height, H)
        };
        if total < self.first_min + self.second_min {
            return false;
        }
        let next = ((pixel / unit as f64).round() as u32).min(total / unit) * unit;
        let next = next.clamp(self.first_min, (total - self.second_min) / unit * unit);
        if next == self.position {
            return false;
        }
        let mut node = tree;
        while let Tree::Split {
            children,
            ratio,
            across,
        } = node
        {
            let i = usize::from(!children[0].contains(self.anchors[0]));
            if children[i].contains(self.anchors[1]) {
                node = &mut children[i];
            } else if *across == self.across && children.each_ref().map(Tree::first) == self.anchors
            {
                *ratio = (next, total);
                self.position = next;
                return true;
            } else {
                break;
            }
        }
        false
    }
}

impl Tree {
    pub fn contains(&self, id: Id) -> bool {
        match self {
            Self::Leaf(i) => *i == id,
            Self::Split { children, .. } => children.iter().any(|c| c.contains(id)),
        }
    }
    fn first(&self) -> Id {
        match self {
            Self::Leaf(i) => *i,
            Self::Split { children, .. } => children[0].first(),
        }
    }
    fn remove(&mut self, id: Id) -> bool {
        match self {
            Self::Leaf(i) => *i == id,
            Self::Split { children, .. } => {
                for i in 0..2 {
                    if children[i].remove(id) {
                        *self = std::mem::replace(&mut children[1 - i], Self::Leaf(id));
                        break;
                    }
                }
                false
            }
        }
    }
    fn insert(&mut self, target: Id, side: Side, new: Tree) {
        match self {
            Self::Leaf(i) => {
                assert_eq!(*i, target);
                let mut pair = [Self::Leaf(target), new];
                if matches!(side, Side::Left | Side::Top) {
                    pair.swap(0, 1)
                }
                *self = Self::Split {
                    ratio: (1, 2),
                    across: matches!(side, Side::Left | Side::Right),
                    children: Box::new(pair),
                }
            }
            Self::Split { children, .. } => {
                let index = usize::from(!children[0].contains(target));
                children[index].insert(target, side, new)
            }
        }
    }
    fn minimum(&self) -> (u32, u32) {
        match self {
            Self::Leaf(_) => (8 * W, 3 * H),
            Self::Split {
                across, children, ..
            } => {
                let [(a, b), (c, d)] = children.each_ref().map(Self::minimum);
                if *across {
                    (a + c + W, b.max(d))
                } else {
                    (a.max(c), b + d)
                }
            }
        }
    }
    fn layout(&self, r: Rect, headers: bool, out: &mut Vec<Pane>, dividers: &mut Vec<Divider>) {
        match self {
            Self::Leaf(id) => {
                let header = if headers { H } else { 0 };
                if r.width >= 2 * W && r.height >= header + H {
                    let body = Rect {
                        y: r.y + header,
                        height: r.height - header,
                        ..r
                    };
                    let (dx, dy) = if headers {
                        (
                            W.min((body.width - 2 * W) / 2),
                            6.min((body.height - H) / 2),
                        )
                    } else {
                        (0, 0)
                    };
                    let content = Rect {
                        x: body.x + dx,
                        y: body.y + dy,
                        width: body.width - 2 * dx,
                        height: body.height - 2 * dy,
                    };
                    out.push(Pane {
                        id: *id,
                        body,
                        content,
                    });
                }
            }
            Self::Split {
                across,
                children,
                ratio,
            } => {
                let [(a, b), (c, d)] = children.each_ref().map(Self::minimum);
                let divide = |n: u32, lo: u32, hi: u32, unit: u32| {
                    let pixels = (u64::from(n) * u64::from(ratio.0) / u64::from(ratio.1)) as u32;
                    let mid = pixels / unit * unit;
                    if n >= lo + hi {
                        mid.clamp(lo, (n - hi) / unit * unit)
                    } else {
                        mid
                    }
                };
                let (left, right) = if *across {
                    let total = r.width.saturating_sub(W);
                    let width = divide(total, a, c, W);
                    (
                        Rect { width, ..r },
                        Rect {
                            x: r.x + width + W,
                            width: total - width,
                            ..r
                        },
                    )
                } else {
                    let height = divide(r.height, b, d, H);
                    (
                        Rect { height, ..r },
                        Rect {
                            y: r.y + height,
                            height: r.height - height,
                            ..r
                        },
                    )
                };
                let (position, first_min, second_min) = if *across {
                    (left.width, a, c)
                } else {
                    (left.height, b, d)
                };
                dividers.push(Divider {
                    across: *across,
                    anchors: children.each_ref().map(Tree::first),
                    bounds: r,
                    position,
                    first_min,
                    second_min,
                });
                children[0].layout(left, true, out, dividers);
                children[1].layout(right, true, out, dividers);
            }
        }
    }
}
impl Tab {
    pub fn single(id: Id) -> Self {
        Self {
            maximized: false,
            focus: id,
            root: Tree::Leaf(id),
        }
    }
    pub fn headers(&self) -> bool {
        self.split() && !self.maximized
    }
    pub fn split(&self) -> bool {
        matches!(self.root, Tree::Split { .. })
    }
}
impl Tabs {
    fn bar_height(&self) -> u32 {
        if self.hide_bar { 0 } else { H }
    }
    pub fn on_bar(&self, y: f64) -> bool {
        (0.0..self.bar_height() as f64).contains(&y)
    }
    /// Keep a full cell of breathing room around the unsplit terminal.
    pub fn single_body(&self, width: u32, height: u32) -> Rect {
        let x = if width >= 4 * W { W } else { 0 };
        let bar = self.bar_height();
        let y = if height >= bar + H + 2 * W { W } else { 0 };
        Rect {
            x,
            y: bar + y,
            width: width - 2 * x,
            height: height.saturating_sub(bar + 2 * y),
        }
    }

    pub fn index(&self, id: Id) -> Option<usize> {
        self.list.iter().position(|t| t.root.contains(id))
    }
    pub fn current(&self) -> &Tab {
        &self.list[self.active]
    }
    pub fn focus(&mut self, id: Id) {
        self.active = self.index(id).unwrap();
        self.list[self.active].focus = id;
    }
    pub fn minimum(&self) -> (u32, u32) {
        let bar = self.bar_height();
        self.list.iter().fold((160, 3 * H + bar), |(w, h), t| {
            let (x, y) = t.root.minimum();
            let inset = if t.split() { W } else { 0 };
            (w.max(x + 2 * inset), h.max(y + bar + inset))
        })
    }
    pub fn panes(&self, width: u32, height: u32) -> Vec<Pane> {
        self.layout(width, height, &mut Vec::new())
    }
    pub fn layout(&self, width: u32, height: u32, dividers: &mut Vec<Divider>) -> Vec<Pane> {
        dividers.clear();
        if self.list.is_empty() {
            return Vec::new();
        }
        let bar = self.bar_height();
        let mut panes = vec![];
        let single = Tree::Leaf(self.current().focus);
        let root = if self.current().maximized {
            &single
        } else {
            &self.current().root
        };
        root.layout(
            if self.current().headers() {
                let (min_w, min_h) = self.current().root.minimum();
                let inset = if width >= min_w + 2 * W && height >= min_h + bar + W {
                    W
                } else {
                    0
                };
                Rect {
                    x: inset,
                    y: bar,
                    width: width - 2 * inset,
                    height: height.saturating_sub(bar + inset),
                }
            } else {
                self.single_body(width, height)
            },
            false,
            &mut panes,
            dividers,
        );
        panes
    }
    pub fn without_tab(&self, id: Id) -> Self {
        let mut preview = self.clone();
        preview.take(Item::Tab(id));
        preview
    }
    pub fn take(&mut self, item: Item) -> Tab {
        let id = item.id();
        let i = self.index(id).unwrap();
        let tab = &mut self.list[i];
        if matches!(item, Item::Pane(_)) && !tab.root.remove(id) {
            tab.maximized = false;
            if tab.focus == id {
                tab.focus = tab.root.first()
            }
            return Tab::single(id);
        }
        let result = self.list.remove(i);
        if i < self.active || self.active == self.list.len() {
            self.active = self.active.saturating_sub(1)
        }
        result
    }
    pub fn put(&mut self, tab: Tab, place: Place) {
        match place {
            Place::Bar(i) => {
                self.active = i.min(self.list.len());
                self.list.insert(self.active, tab)
            }
            Place::Split(id, side) => {
                self.active = self.index(id).unwrap();
                let dest = &mut self.list[self.active];
                dest.maximized = false;
                dest.root.insert(id, side, tab.root);
                dest.focus = tab.focus;
            }
        }
    }
    // Use the same collapse, insertion and grid rounding as the actual drop.
    pub fn preview_split(
        &self,
        source: &Tabs,
        item: Item,
        place: Place,
        width: u32,
        height: u32,
    ) -> Option<Rect> {
        let mut layout = self.clone();
        let tab = if self.index(item.id()).is_some() {
            layout.take(item)
        } else {
            source.clone().take(item)
        };
        let moved = tab.root.clone();
        layout.put(tab, place);
        layout
            .panes(width, height)
            .into_iter()
            .filter(|p| moved.contains(p.id))
            .map(|p| Rect {
                y: p.body.y - H,
                height: p.body.height + H,
                ..p.body
            })
            .reduce(|a, b| {
                let x = a.x.min(b.x);
                let y = a.y.min(b.y);
                Rect {
                    x,
                    y,
                    width: (a.x + a.width).max(b.x + b.width) - x,
                    height: (a.y + a.height).max(b.y + b.height) - y,
                }
            })
    }
    pub fn relocate(&mut self, item: Item, mut place: Place) {
        let index = self.index(item.id()).unwrap();
        if let Place::Split(target, _) = place
            && (target == item.id()
                || (matches!(item, Item::Tab(_)) && self.list[index].root.contains(target)))
        {
            return;
        }
        let len = self.list.len();
        let tab = self.take(item);
        if let Place::Bar(i) = &mut place
            && self.list.len() < len
            && *i > index
        {
            *i -= 1
        }
        self.put(tab, place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Side::*;

    fn tabs(n: usize) -> Tabs {
        Tabs {
            list: (1..=n).map(Tab::single).collect(),
            active: n - 1,
            hide_bar: false,
            bar_start: None,
        }
    }
    fn visible(t: &Tabs) -> Vec<Id> {
        t.panes(1000, 682).iter().map(|p| p.id).collect()
    }

    #[test]
    fn nested_dividers_snap_and_survive_maximize() {
        let mut t = tabs(1);
        t.put(Tab::single(2), Place::Split(1, Right));
        t.put(Tab::single(3), Place::Split(2, Bottom));
        let mut dividers = vec![];
        t.layout(1000, 682, &mut dividers);
        let mut horizontal = dividers[1];
        let line = horizontal.line();
        assert!(horizontal.hit(line.x as f64, line.y as f64));
        assert!(!horizontal.hit(10., line.y as f64));
        assert!(horizontal.resize(&mut t.list[0].root, 800., -100.));
        let panes = t.layout(1000, 682, &mut dividers);
        assert_eq!(panes[1].body.height, 2 * H);
        assert_eq!(panes[0].body.height, 682 - H * 2 - W);
        let mut vertical = dividers[0];
        assert!(vertical.hit(vertical.line().x as f64, 100.));
        assert!(vertical.resize(&mut t.list[0].root, 10000., 100.));
        assert!(t.panes(1000, 682)[1].body.width >= 8 * W);
        assert!(vertical.resize(&mut t.list[0].root, 315., 100.));
        let original = t.panes(1000, 682);
        assert_eq!(original[0].body.width, 300);
        assert_eq!(t.panes(1970, 682)[0].body.width, 600);
        t.list[0].maximized = true;
        let full = t.layout(1000, 682, &mut dividers);
        assert!(dividers.is_empty());
        assert_eq!(full.len(), 1);
        assert_eq!(full[0].id, 3);
        assert_eq!(full[0].body, t.single_body(1000, 682));
        t.list[0].maximized = false;
        for (a, b) in original.iter().zip(t.panes(1000, 682)) {
            assert_eq!(a.body, b.body);
        }
        t.list[0].maximized = true;
        t.take(Item::Pane(3));
        assert!(t.current().headers());
        assert_eq!(visible(&t), vec![1, 2]);
    }

    #[test]
    fn preview_matches_drop_after_collapsing_nested_panes() {
        let mut original = tabs(3);
        original.relocate(Item::Tab(1), Place::Split(3, Left));
        original.relocate(Item::Tab(2), Place::Split(1, Top));
        for side in [Left, Right, Top, Bottom] {
            let place = Place::Split(3, side);
            let item = Item::Pane(1);
            let preview = original
                .preview_split(&original, item, place, 1013, 697)
                .unwrap();
            let mut committed = original.clone();
            committed.relocate(item, place);
            let r = committed
                .panes(1013, 697)
                .into_iter()
                .find(|p| p.id == 1)
                .unwrap()
                .body;
            assert_eq!(
                preview,
                Rect {
                    y: r.y - H,
                    height: r.height + H,
                    ..r
                }
            );
        }
        assert_eq!(visible(&original), [2, 1, 3]);
    }

    #[test]
    fn cross_window_preview_encloses_entire_moved_group() {
        let mut source = tabs(2);
        source.relocate(Item::Tab(1), Place::Split(2, Top));
        let mut target = Tabs::default();
        target.put(Tab::single(3), Place::Bar(0));
        let place = Place::Split(3, Right);
        let preview = target
            .preview_split(&source, Item::Tab(1), place, 1000, 682)
            .unwrap();
        assert_eq!(visible(&target), [3]);
        assert_eq!(visible(&source), [1, 2]);
        target.put(source.take(Item::Tab(1)), place);
        let panes = target.panes(1000, 682);
        let top = panes[1].body;
        let bottom = panes[2].body;
        assert_eq!(
            preview,
            Rect {
                x: top.x,
                y: top.y - H,
                width: top.width,
                height: bottom.y + bottom.height - top.y + H
            }
        );
    }

    #[test]
    fn background_tab_splits_without_switching_first() {
        let mut t = tabs(3);
        t.relocate(Item::Tab(1), Place::Split(3, Left));
        assert_eq!(visible(&t), [1, 3]);
        assert_eq!(t.current().focus, 1);
        t.relocate(Item::Pane(1), Place::Bar(0));
        assert_eq!(visible(&t), [1]);
        assert_eq!(
            t.list.iter().map(|t| t.focus).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert!(!t.list[2].split());
    }

    #[test]
    fn nested_group_survives_detach_and_return() {
        let mut a = tabs(3);
        a.relocate(Item::Tab(2), Place::Split(1, Right));
        a.relocate(Item::Tab(3), Place::Split(2, Top));
        let mut b = Tabs::default();
        b.put(a.take(Item::Tab(3)), Place::Bar(0));
        assert!(a.list.is_empty());
        assert_eq!(visible(&b), [1, 3, 2]);
        a.put(b.take(Item::Pane(3)), Place::Bar(0));
        assert_eq!(visible(&b), [1, 2]);
        assert_eq!(b.current().focus, 1);
        b.put(a.take(Item::Tab(3)), Place::Split(2, Bottom));
        assert_eq!(visible(&b), [1, 2, 3]);
        b.take(Item::Pane(1));
        b.take(Item::Pane(3));
        assert_eq!(visible(&b), [2]);
        assert_eq!(b.current().focus, 2);
    }

    #[test]
    fn reorder_and_self_drop_do_not_lose_sessions() {
        let mut t = tabs(3);
        t.relocate(Item::Tab(1), Place::Bar(3));
        assert_eq!(t.active, 2);
        t.relocate(Item::Tab(2), Place::Split(1, Right));
        t.relocate(Item::Tab(2), Place::Split(1, Left));
        t.relocate(Item::Pane(2), Place::Split(2, Bottom));
        assert_eq!(visible(&t), [1, 2]);
        t.relocate(Item::Pane(2), Place::Split(1, Left));
        assert_eq!(visible(&t), [2, 1]);
        assert_eq!(t.list[0].focus, 3);
    }

    #[test]
    fn closing_split_tab_preserves_background_focus_and_handles_last_tab() {
        let mut t = tabs(5);
        t.relocate(Item::Tab(2), Place::Split(1, Right));
        t.relocate(Item::Tab(3), Place::Split(2, Bottom));
        t.focus(4);
        let removed = t.take(Item::Tab(3));
        assert!((1..=3).all(|id| removed.root.contains(id) && t.index(id).is_none()));
        assert_eq!(t.current().focus, 4);
        t.take(Item::Tab(4));
        assert_eq!(t.current().focus, 5);
        t.take(Item::Tab(5));
        assert!(t.list.is_empty());
    }

    #[test]
    fn geometry_reserves_headers_and_uses_local_edges() {
        let mut t = tabs(3);
        t.relocate(Item::Tab(2), Place::Split(1, Right));
        t.relocate(Item::Tab(3), Place::Split(2, Bottom));
        let p = t.panes(993, 671);
        for pane in &p {
            assert_eq!(pane.content.x, pane.body.x + 10);
            assert_eq!(pane.content.y, pane.body.y + 6);
            assert_eq!(pane.content.width + 20, pane.body.width);
            assert_eq!(pane.content.height + 12, pane.body.height);
        }
        let r = p[2].body;
        assert_eq!(r.x + r.width, 993 - W);
        assert_eq!(r.y + r.height, 671 - W);
        assert_eq!(r.y, p[1].body.y + p[1].body.height + H);
        assert_eq!(r.x, p[0].body.x + p[0].body.width + W);
        assert_eq!(p[2].side(r.x, r.y + r.height / 2), Left);
        assert_eq!(p[2].side(r.x + r.width - 1, r.y + r.height / 2), Right);
        assert_eq!(p[2].side(r.x + r.width / 2, r.y), Top);
        assert_eq!(p[2].side(r.x + r.width / 2, r.y + r.height - 1), Bottom);
    }
}
