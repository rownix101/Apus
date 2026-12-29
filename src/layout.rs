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
        children: Box<[Tree; 2]>,
    },
}
#[derive(Debug, Clone)]
pub struct Tab {
    pub focus: Id,
    pub root: Tree,
}
#[derive(Default, Debug, Clone)]
pub struct Tabs {
    pub list: Vec<Tab>,
    pub active: usize,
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
            Self::Split { across, children } => {
                let [(a, b), (c, d)] = children.each_ref().map(Self::minimum);
                if *across {
                    (a + c + W, b.max(d))
                } else {
                    (a.max(c), b + d)
                }
            }
        }
    }
    fn layout(&self, r: Rect, headers: bool, out: &mut Vec<Pane>) {
        match self {
            Self::Leaf(id) => {
                let header = if headers { H } else { 0 };
                if r.width >= 2 * W && r.height >= header + H {
                    out.push(Pane {
                        id: *id,
                        body: Rect {
                            y: r.y + header,
                            height: r.height - header,
                            ..r
                        },
                    });
                }
            }
            Self::Split { across, children } => {
                let [(a, b), (c, d)] = children.each_ref().map(Self::minimum);
                let divide = |n: u32, lo: u32, hi: u32, unit: u32| {
                    let mid = n / 2 / unit * unit;
                    if n >= lo + hi {
                        mid.clamp(lo, n - hi)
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
                children[0].layout(left, true, out);
                children[1].layout(right, true, out);
            }
        }
    }
}
/// Keep a full cell of breathing room around the unsplit terminal.
pub fn single_body(width: u32, height: u32) -> Rect {
    let x = if width >= 4 * W { W } else { 0 };
    let y = if height >= 2 * H + 2 * W { W } else { 0 };
    Rect {
        x,
        y: H + y,
        width: width - 2 * x,
        height: height.saturating_sub(H + 2 * y),
    }
}

impl Tab {
    pub fn single(id: Id) -> Self {
        Self {
            focus: id,
            root: Tree::Leaf(id),
        }
    }
    pub fn split(&self) -> bool {
        matches!(self.root, Tree::Split { .. })
    }
}
impl Tabs {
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
        self.list.iter().fold((160, 4 * H), |(w, h), t| {
            let (x, y) = t.root.minimum();
            (w.max(x), h.max(y + H))
        })
    }
    pub fn panes(&self, width: u32, height: u32) -> Vec<Pane> {
        let mut panes = vec![];
        self.current().root.layout(
            if self.current().split() {
                Rect {
                    x: 0,
                    y: H,
                    width,
                    height: height.saturating_sub(H),
                }
            } else {
                single_body(width, height)
            },
            false,
            &mut panes,
        );
        panes
    }
    pub fn take(&mut self, item: Item) -> Tab {
        let id = item.id();
        let i = self.index(id).unwrap();
        let tab = &mut self.list[i];
        if matches!(item, Item::Pane(_)) && !tab.root.remove(id) {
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
                dest.root.insert(id, side, tab.root);
                dest.focus = tab.focus;
            }
        }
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
        }
    }
    fn visible(t: &Tabs) -> Vec<Id> {
        t.panes(1000, 682).iter().map(|p| p.id).collect()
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
        let r = p[2].body;
        assert_eq!(r.x + r.width, 993);
        assert_eq!(r.y + r.height, 671);
        assert_eq!(r.y, p[1].body.y + p[1].body.height + H);
        assert_eq!(r.x, p[0].body.width + W);
        assert_eq!(p[2].side(r.x, r.y + r.height / 2), Left);
        assert_eq!(p[2].side(992, r.y + r.height / 2), Right);
        assert_eq!(p[2].side(r.x + r.width / 2, r.y), Top);
        assert_eq!(p[2].side(r.x + r.width / 2, 670), Bottom);
    }
}
