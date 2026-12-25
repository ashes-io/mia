//! How the user has arranged the content area: divided to the right and downwards into panes, as
//! often and in whatever proportions they like. Nothing here draws.

use std::mem;

use gpui_kit::{Along as _, Axis, Bounds, Pixels, Point, Size, px, size};
use serde::{Deserialize, Serialize};

/// Stays the same wherever the pane goes and whatever it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PaneId(u32);

impl PaneId {
    pub fn number(self) -> u64 {
        self.0.into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];

    fn of(axis: Axis, is_first: bool) -> Self {
        match (axis, is_first) {
            (Axis::Horizontal, true) => Self::Left,
            (Axis::Horizontal, false) => Self::Right,
            (Axis::Vertical, true) => Self::Top,
            (Axis::Vertical, false) => Self::Bottom,
        }
    }

    fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Horizontal,
            Self::Top | Self::Bottom => Axis::Vertical,
        }
    }

    fn is_first(self) -> bool {
        matches!(self, Self::Left | Self::Top)
    }
}

/// Where a pane can be put.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Next to a pane, which gives half of its place.
    Beside(PaneId, Edge),
    /// In a pane. What was there changes places with what comes.
    Into(PaneId),
    /// Along a whole side of the content area.
    Along(Edge),
}

/// The place there is for all panes, and what they need of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub area: Bounds<Pixels>,
    /// Between two panes.
    pub gap: Pixels,
    /// No pane is smaller than this.
    pub least: Size<Pixels>,
}

/// The gap between two neighbours, by which their sizes can be changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Border {
    pub bounds: Bounds<Pixels>,
    /// Horizontal if it lies between two that stand side by side.
    pub axis: Axis,
    /// Leads to the split it belongs to.
    path: Vec<usize>,
    /// The part before it.
    nth: usize,
    /// What each part of the split has, and what it needs at least.
    lengths: Vec<f32>,
    leasts: Vec<f32>,
}

/// Where everything is that can be seen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub panes: Vec<(PaneId, Bounds<Pixels>)>,
    pub borders: Vec<Border>,
}

impl Layout {
    pub fn bounds(&self, pane: PaneId) -> Option<Bounds<Pixels>> {
        let mut panes = self.panes.iter();
        panes.find(|(id, _)| *id == pane).map(|(_, bounds)| *bounds)
    }
}

/// The panes, each of which shows one thing or asks what to show. There is always one at least,
/// one of them is active, and nothing is shown twice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    from = "Kept<T>",
    bound(deserialize = "T: Clone + Deserialize<'de> + PartialEq")
)]
pub struct Panes<T> {
    root: Node<T>,
    /// All of them, the one that was active last first.
    recent: Vec<PaneId>,
    /// The active one covers all others for a while.
    #[serde(skip)]
    fills: bool,
    #[serde(skip)]
    next: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Node<T> {
    Pane {
        id: PaneId,
        shows: Option<T>,
    },
    /// Two parts at least, none of which is divided in the same direction again.
    Split {
        axis: Axis,
        parts: Vec<Part<T>>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Part<T> {
    /// Of the whole split, which is 1.
    share: f32,
    node: Node<T>,
}

/// What was kept, which somebody may have changed since.
#[derive(Deserialize)]
struct Kept<T> {
    root: Node<T>,
    recent: Vec<PaneId>,
}

impl<T: Clone + PartialEq> From<Kept<T>> for Panes<T> {
    /// What makes no sense is forgotten.
    fn from(kept: Kept<T>) -> Self {
        let Some(root) = kept.root.tidied() else {
            return Self::new(None);
        };
        let panes = root.panes();
        let is_new = |nth: usize| {
            let (id, shows) = panes[nth];
            let mut before = panes[..nth].iter();
            before.all(|(other, shown)| *other != id && (shows.is_none() || *shown != shows))
        };
        if !(0..panes.len()).all(is_new) {
            return Self::new(None);
        }
        let ids: Vec<_> = panes.iter().map(|(id, _)| *id).collect();
        let next = ids.iter().map(|id| id.0).max().unwrap_or(0).wrapping_add(1);
        let mut recent = Vec::new();
        for id in kept.recent.into_iter().chain(ids.iter().copied()) {
            if ids.contains(&id) && !recent.contains(&id) {
                recent.push(id);
            }
        }
        Self {
            root,
            recent,
            fills: false,
            next,
        }
    }
}

impl<T: Clone + PartialEq> Panes<T> {
    pub fn new(shows: Option<T>) -> Self {
        let id = PaneId(0);
        Self {
            root: Node::Pane { id, shows },
            recent: vec![id],
            fills: false,
            next: 1,
        }
    }

    /// All panes with what they show, in the order in which one reads.
    pub fn all(&self) -> Vec<(PaneId, Option<&T>)> {
        self.root.panes()
    }

    pub fn is_alone(&self) -> bool {
        self.recent.len() == 1
    }

    pub fn active(&self) -> PaneId {
        self.recent[0]
    }

    pub fn shown(&self, pane: PaneId) -> Option<&T> {
        let mut panes = self.all().into_iter();
        panes.find(|(id, _)| *id == pane)?.1
    }

    pub fn pane_of(&self, what: &T) -> Option<PaneId> {
        let mut panes = self.all().into_iter();
        panes
            .find(|(_, shows)| *shows == Some(what))
            .map(|(id, _)| id)
    }

    pub fn activate(&mut self, pane: PaneId) {
        if let Some(at) = self.recent.iter().position(|id| *id == pane) {
            self.recent[..=at].rotate_right(1);
        }
    }

    /// Goes to the pane that was active before.
    pub fn go_back(&mut self) {
        if let Some(before) = self.recent.get(1) {
            self.activate(*before);
        }
    }

    /// Goes to the pane that has not been active for the longest time.
    pub fn go_far_back(&mut self) {
        self.recent.rotate_right(1);
    }

    /// Goes to the pane that shows this. If there is none, the active one shows it from now on.
    pub fn open(&mut self, what: T) {
        match self.pane_of(&what) {
            Some(pane) => self.activate(pane),
            None => self.show(self.active(), Some(what)),
        }
    }

    fn show(&mut self, pane: PaneId, what: Option<T>) {
        if let Some(Node::Pane { shows, .. }) = self.root.find(pane) {
            *shows = what;
        }
    }

    /// Makes a pane that asks what to show, and goes there.
    pub fn divide(&mut self, pane: PaneId, edge: Edge) -> PaneId {
        self.add(None, Target::Beside(pane, edge))
    }

    /// Puts something there, from wherever it is or from outside, and goes there.
    pub fn bring(&mut self, what: T, to: Target) {
        match (self.pane_of(&what), to) {
            (Some(pane), _) => self.move_pane(pane, to),
            (None, Target::Into(pane)) => {
                self.show(pane, Some(what));
                self.activate(pane);
            }
            (None, _) => {
                self.add(Some(what), to);
            }
        }
    }

    fn add(&mut self, shows: Option<T>, to: Target) -> PaneId {
        let id = PaneId(self.next);
        self.next += 1;
        self.recent.insert(0, id);
        self.put(Node::Pane { id, shows }, to);
        self.fills = false;
        id
    }

    pub fn move_pane(&mut self, pane: PaneId, to: Target) {
        self.activate(pane);
        match to {
            Target::Beside(other, _) if other == pane => {}
            Target::Into(other) => self.root.exchange(pane, other),
            Target::Along(_) if self.is_alone() => {}
            _ => {
                let taken = self.root.find(pane).map(Node::take);
                self.tidy();
                if let Some(taken) = taken {
                    self.put(taken, to);
                }
            }
        }
    }

    /// Moves a pane one step: it changes places with its neighbour, or takes a whole side of the
    /// content area where it has none.
    pub fn push(&mut self, pane: PaneId, edge: Edge, room: &Room) {
        let to = match self.neighbour(pane, edge, room) {
            Some(neighbour) => Target::Into(neighbour),
            None => Target::Along(edge),
        };
        self.move_pane(pane, to);
    }

    fn put(&mut self, node: Node<T>, to: Target) {
        let (place, edge, share) = match to {
            Target::Beside(pane, edge) => (self.root.find(pane), edge, 0.5),
            Target::Along(edge) => {
                let beside = match &self.root {
                    Node::Split { axis, parts } if *axis == edge.axis() => parts.len(),
                    _ => 1,
                };
                (Some(&mut self.root), edge, 1. / (beside as f32 + 1.))
            }
            Target::Into(_) => (None, Edge::Right, 0.),
        };
        if let Some(place) = place {
            let there = place.take();
            let mut parts = vec![
                Part { share, node },
                Part {
                    share: 1. - share,
                    node: there,
                },
            ];
            if !edge.is_first() {
                parts.reverse();
            }
            *place = Node::Split {
                axis: edge.axis(),
                parts,
            };
        }
        self.tidy();
    }

    fn tidy(&mut self) {
        if let Some(root) = self.root.take().tidied() {
            self.root = root;
        }
    }

    /// Its neighbours take its place. The last one stays, and asks what to show.
    pub fn close(&mut self, pane: PaneId) {
        if self.is_alone() {
            return self.show(pane, None);
        }
        if let Some(place) = self.root.find(pane) {
            place.take();
            self.tidy();
            self.recent.retain(|id| *id != pane);
            self.fills = false;
        }
    }

    /// Closes the panes that show something else.
    pub fn retain(&mut self, keep: impl Fn(&T) -> bool) {
        let panes = self.all().into_iter();
        let gone = panes.filter(|(_, shows)| shows.is_some_and(|shows| !keep(shows)));
        let gone: Vec<_> = gone.map(|(id, _)| id).collect();
        for pane in gone {
            self.close(pane);
        }
    }

    /// Whether the active pane covers all others.
    pub fn is_filled(&self) -> bool {
        self.fills
    }

    /// Lets the active pane cover all others, or go back to its place.
    pub fn toggle_filled(&mut self) {
        self.fills = !self.fills && !self.is_alone();
    }

    /// Whether every pane has the room it needs.
    pub fn has_room(&self, room: &Room) -> bool {
        let (least, there) = (self.root.least(room), room.area.size);
        least.width <= there.width && least.height <= there.height
    }

    /// Where the panes are now. Where there is too little room for all, only the active one is
    /// there.
    pub fn layout(&self, room: &Room) -> Layout {
        if self.fills || !self.has_room(room) {
            return Layout {
                panes: vec![(self.active(), room.area)],
                borders: Vec::new(),
            };
        }
        self.spread(room)
    }

    fn spread(&self, room: &Room) -> Layout {
        let mut layout = Layout::default();
        (self.root).spread(room.area, room, &mut Vec::new(), &mut layout);
        layout
    }

    /// Where the pane that is active after a change would be. `None` if there is no room for it.
    pub fn preview(&self, room: &Room, change: impl FnOnce(&mut Self)) -> Option<Bounds<Pixels>> {
        let mut panes = self.clone();
        change(&mut panes);
        let has_room = panes.has_room(room);
        has_room.then(|| panes.spread(room).bounds(panes.active()))?
    }

    /// Where something that is dragged goes if it is dropped here.
    pub fn target(&self, at: Point<Pixels>, room: &Room) -> Option<Target> {
        /// So much of a pane, from its middle on, is the middle.
        const MIDDLE: f32 = 0.2;

        if !room.area.contains(&at) {
            return None;
        }
        let from_edge = |edge: Edge| {
            let (start, end) = ends(room.area, edge.axis());
            let at = at.along(edge.axis());
            if edge.is_first() {
                at - start
            } else {
                end - at
            }
        };
        let along = Edge::ALL
            .into_iter()
            .find(|edge| from_edge(*edge) < room.gap * 2.);
        if let (Some(edge), false) = (along, self.is_alone()) {
            return Some(Target::Along(edge));
        }
        let layout = self.layout(room);
        let mut panes = layout.panes.iter();
        let (pane, bounds) =
            panes.find(|(_, bounds)| bounds.dilate(room.gap / 2.).contains(&at))?;
        let from_middle = |axis: Axis| {
            let (start, end) = ends(*bounds, axis);
            (at.along(axis) - start) / (end - start) - 0.5
        };
        let (x, y) = (from_middle(Axis::Horizontal), from_middle(Axis::Vertical));
        if x.abs() < MIDDLE && y.abs() < MIDDLE {
            return Some(Target::Into(*pane));
        }
        let edge = match x.abs() > y.abs() {
            true => Edge::of(Axis::Horizontal, x < 0.),
            false => Edge::of(Axis::Vertical, y < 0.),
        };
        Some(Target::Beside(*pane, edge))
    }

    /// The pane next to another one. Of several, the one that has most of the side.
    pub fn neighbour(&self, pane: PaneId, edge: Edge, room: &Room) -> Option<PaneId> {
        let layout = self.spread(room);
        let from = layout.bounds(pane)?;
        let distance = |to: Bounds<Pixels>| {
            let (from, to) = (ends(from, edge.axis()), ends(to, edge.axis()));
            let distance = match edge.is_first() {
                true => from.0 - to.1,
                false => to.0 - from.1,
            };
            f32::from(distance)
        };
        let shared = |to: Bounds<Pixels>| {
            let across = edge.axis().invert();
            let (from, to) = (ends(from, across), ends(to, across));
            f32::from(from.1.min(to.1) - from.0.max(to.0))
        };
        let panes = layout
            .panes
            .iter()
            .filter(|(id, bounds)| *id != pane && distance(*bounds) >= 0. && shared(*bounds) > 0.);
        let nearest = panes.min_by(|(_, a), (_, b)| {
            let nearer = distance(*a).total_cmp(&distance(*b));
            nearer.then(shared(*b).total_cmp(&shared(*a)))
        });
        nearest.map(|(id, _)| *id)
    }

    /// Moves a border, as far as those beside it can become smaller. It is taken as it was when
    /// the user took hold of it, and `by` counts from there.
    pub fn drag(&mut self, border: &Border, by: Pixels) {
        let nth = border.nth;
        let mut lengths = border.lengths.clone();
        let both = lengths[nth] + lengths[nth + 1];
        let most = (both - border.leasts[nth + 1]).max(border.leasts[nth]);
        lengths[nth] = (lengths[nth] + f32::from(by)).clamp(border.leasts[nth], most);
        lengths[nth + 1] = both - lengths[nth];
        self.share_out(border, &lengths);
    }

    /// Makes both sides of a border equal.
    pub fn even_out(&mut self, border: &Border) {
        let mut lengths = border.lengths.clone();
        let each = (lengths[border.nth] + lengths[border.nth + 1]) / 2.;
        lengths[border.nth..=border.nth + 1].fill(each);
        self.share_out(border, &lengths);
    }

    fn share_out(&mut self, border: &Border, lengths: &[f32]) {
        let mut node = &mut self.root;
        for step in &border.path {
            let Node::Split { parts, .. } = node else {
                return;
            };
            let Some(part) = parts.get_mut(*step) else {
                return;
            };
            node = &mut part.node;
        }
        let whole: f32 = lengths.iter().sum();
        if let Node::Split { parts, .. } = node
            && parts.len() == lengths.len()
        {
            for (part, length) in parts.iter_mut().zip(lengths) {
                part.share = length / whole;
            }
        }
    }
}

impl<T> Node<T> {
    /// Stands for a while where something was taken out.
    const NOTHING: Self = Self::Split {
        axis: Axis::Horizontal,
        parts: Vec::new(),
    };

    fn is_nothing(&self) -> bool {
        matches!(self, Self::Split { parts, .. } if parts.is_empty())
    }

    fn take(&mut self) -> Self {
        mem::replace(self, Self::NOTHING)
    }

    fn panes(&self) -> Vec<(PaneId, Option<&T>)> {
        match self {
            Self::Pane { id, shows } => vec![(*id, shows.as_ref())],
            Self::Split { parts, .. } => parts.iter().flat_map(|part| part.node.panes()).collect(),
        }
    }

    fn find(&mut self, pane: PaneId) -> Option<&mut Self> {
        match self {
            Self::Pane { id, .. } => (*id == pane).then_some(self),
            Self::Split { parts, .. } => (parts.iter_mut()).find_map(|part| part.node.find(pane)),
        }
    }

    /// Lets two panes change places.
    fn exchange(&mut self, one: PaneId, other: PaneId) {
        if one == other {
            return;
        }
        let taken = self.find(one).map(Self::take);
        let Some(taken) = taken else { return };
        let there = match self.find(other) {
            Some(place) => mem::replace(place, taken),
            None => taken,
        };
        if let Some(place) = self.find_nothing() {
            *place = there;
        }
    }

    fn find_nothing(&mut self) -> Option<&mut Self> {
        if self.is_nothing() {
            return Some(self);
        }
        match self {
            Self::Pane { .. } => None,
            Self::Split { parts, .. } => {
                (parts.iter_mut()).find_map(|part| part.node.find_nothing())
            }
        }
    }

    /// The same without places where nothing is and splits that divide nothing.
    fn tidied(self) -> Option<Self> {
        let Self::Split { axis, parts } = self else {
            return Some(self);
        };
        let mut tidy = Vec::new();
        for Part { share, node } in parts {
            let share = if share > 0. && share <= 1. {
                share
            } else {
                0.5
            };
            match node.tidied() {
                None => {}
                Some(Self::Split { axis: same, parts }) if same == axis => {
                    let parts = parts.into_iter().map(|part| Part {
                        share: part.share * share,
                        node: part.node,
                    });
                    tidy.extend(parts);
                }
                Some(node) => tidy.push(Part { share, node }),
            }
        }
        if tidy.len() < 2 {
            return tidy.pop().map(|part| part.node);
        }
        let whole: f32 = tidy.iter().map(|part| part.share).sum();
        for part in &mut tidy {
            part.share /= whole;
        }
        Some(Self::Split { axis, parts: tidy })
    }

    /// What it needs at least.
    fn least(&self, room: &Room) -> Size<Pixels> {
        let Self::Split { axis, parts } = self else {
            return room.least;
        };
        let parts = parts.iter().map(|part| part.node.least(room));
        let whole = parts.reduce(|a, b| match axis {
            Axis::Horizontal => size(a.width + room.gap + b.width, a.height.max(b.height)),
            Axis::Vertical => size(a.width.max(b.width), a.height + room.gap + b.height),
        });
        whole.unwrap_or_default()
    }

    fn spread(
        &self,
        bounds: Bounds<Pixels>,
        room: &Room,
        path: &mut Vec<usize>,
        layout: &mut Layout,
    ) {
        let (axis, parts) = match self {
            Self::Pane { id, .. } => return layout.panes.push((*id, bounds)),
            Self::Split { axis, parts } => (*axis, parts),
        };
        let gap = f32::from(room.gap);
        let (start, end) = ends(bounds, axis);
        let there = f32::from(end - start) - gap * (parts.len() - 1) as f32;
        let leasts = parts.iter().map(|part| part.node.least(room).along(axis));
        let leasts: Vec<_> = leasts.map(f32::from).collect();
        let lengths = dealt_out(there, parts.iter().map(|part| part.share), &leasts);
        // Edges lie on whole pixels.
        let piece = |from: f32, to: f32| {
            let (from, to) = (px(from.round()), px(to.round()));
            Bounds {
                origin: bounds.origin.apply_along(axis, |_| from),
                size: bounds.size.apply_along(axis, |_| to - from),
            }
        };
        let mut at = f32::from(start);
        for (nth, part) in parts.iter().enumerate() {
            let end = at + lengths[nth];
            path.push(nth);
            part.node.spread(piece(at, end), room, path, layout);
            path.pop();
            at = end + gap;
            if nth + 1 < parts.len() {
                layout.borders.push(Border {
                    bounds: piece(end, at),
                    axis,
                    path: path.clone(),
                    nth,
                    lengths: lengths.clone(),
                    leasts: leasts.clone(),
                });
            }
        }
    }
}

/// Deals out a length by shares, but to nobody less than they need.
fn dealt_out(length: f32, shares: impl Iterator<Item = f32>, leasts: &[f32]) -> Vec<f32> {
    let shares: Vec<_> = shares.collect();
    let mut dealt: Vec<Option<f32>> = vec![None; shares.len()];
    loop {
        let open = || (0..shares.len()).filter(|nth| dealt[*nth].is_none());
        let left = length - dealt.iter().flatten().sum::<f32>();
        let whole: f32 = open().map(|nth| shares[nth]).sum();
        let part = |nth: usize| left * shares[nth] / whole;
        let short: Vec<_> = open().filter(|nth| part(*nth) < leasts[*nth]).collect();
        if short.is_empty() {
            let all = dealt.iter().enumerate();
            return all
                .map(|(nth, dealt)| dealt.unwrap_or_else(|| part(nth)))
                .collect();
        }
        for nth in short {
            dealt[nth] = Some(leasts[nth]);
        }
    }
}

/// Where it begins and ends in one direction.
fn ends(bounds: Bounds<Pixels>, axis: Axis) -> (Pixels, Pixels) {
    let start = bounds.origin.along(axis);
    (start, start + bounds.size.along(axis))
}

#[cfg(test)]
mod tests {
    use gpui_kit::point;

    use super::*;

    /// Room for three panes side by side and four below each other.
    fn room() -> Room {
        Room {
            area: Bounds::new(point(px(100.), px(50.)), size(px(1016.), px(816.))),
            gap: px(8.),
            least: size(px(280.), px(180.)),
        }
    }

    /// What is where, as in `a 100 50 504 816`.
    fn picture(panes: &Panes<char>) -> Vec<String> {
        picture_in(panes, &room())
    }

    fn picture_in(panes: &Panes<char>, room: &Room) -> Vec<String> {
        let line = |(id, bounds): (PaneId, Bounds<Pixels>)| {
            let shown = panes.shown(id).copied().unwrap_or('?');
            let Bounds { origin, size } = bounds;
            let [x, y, width, height] =
                [origin.x, origin.y, size.width, size.height].map(f32::from);
            format!("{shown} {x} {y} {width} {height}")
        };
        panes.layout(room).panes.into_iter().map(line).collect()
    }

    fn beside(panes: &Panes<char>, what: char, edge: Edge) -> Target {
        Target::Beside(panes.pane_of(&what).unwrap(), edge)
    }

    /// `a` at the left, `b` above `c` at the right.
    fn three() -> Panes<char> {
        let mut panes = Panes::new(Some('a'));
        panes.bring('b', beside(&panes, 'a', Edge::Right));
        panes.bring('c', beside(&panes, 'b', Edge::Bottom));
        panes
    }

    fn active(panes: &Panes<char>) -> char {
        panes.shown(panes.active()).copied().unwrap_or('?')
    }

    #[test]
    fn a_pane_is_divided_in_every_direction() {
        for (edge, places) in [
            (Edge::Left, ["b 100 50 504 816", "a 612 50 504 816"]),
            (Edge::Right, ["a 100 50 504 816", "b 612 50 504 816"]),
            (Edge::Top, ["b 100 50 1016 404", "a 100 462 1016 404"]),
            (Edge::Bottom, ["a 100 50 1016 404", "b 100 462 1016 404"]),
        ] {
            let mut panes = Panes::new(Some('a'));
            panes.bring('b', beside(&panes, 'a', edge));
            assert_eq!(picture(&panes), places, "{edge:?}");
            assert_eq!(active(&panes), 'b');
        }
        assert_eq!(
            picture(&three()),
            ["a 100 50 504 816", "b 612 50 504 404", "c 612 462 504 404"]
        );
    }

    #[test]
    fn a_new_pane_asks_what_to_show() {
        let mut panes = Panes::new(Some('a'));
        let new = panes.divide(panes.active(), Edge::Right);
        assert_eq!((panes.active(), panes.shown(new)), (new, None));
        panes.open('b');
        assert_eq!(picture(&panes), ["a 100 50 504 816", "b 612 50 504 816"]);
    }

    #[test]
    fn what_has_a_pane_is_opened_there_and_everything_else_in_the_active_one() {
        let mut panes = three();
        panes.open('a');
        assert_eq!(active(&panes), 'a');
        panes.open('d');
        assert_eq!(
            picture(&panes),
            ["d 100 50 504 816", "b 612 50 504 404", "c 612 462 504 404"]
        );
    }

    #[test]
    fn panes_move_and_the_others_take_their_place() {
        let mut panes = three();
        panes.bring('a', beside(&panes, 'c', Edge::Right));
        assert_eq!(
            picture(&panes),
            [
                "b 100 50 1016 404",
                "c 100 462 504 404",
                "a 612 462 504 404"
            ]
        );
        assert_eq!(active(&panes), 'a');
        let own = beside(&panes, 'a', Edge::Left);
        let before = panes.clone();
        panes.bring('a', own);
        assert_eq!(panes, before);
    }

    #[test]
    fn a_pane_takes_a_whole_side_of_the_content_area() {
        let mut panes = three();
        panes.bring('c', Target::Along(Edge::Bottom));
        assert_eq!(
            picture(&panes),
            ["a 100 50 504 404", "b 612 50 504 404", "c 100 462 1016 404"]
        );
        // Beside others it gets as much as each of them on average.
        panes.bring('c', Target::Along(Edge::Left));
        assert_eq!(
            picture(&panes),
            ["c 100 50 333 816", "a 441 50 334 816", "b 783 50 333 816"]
        );
    }

    #[test]
    fn two_panes_change_places() {
        let mut panes = three();
        let of_b = panes.pane_of(&'b').unwrap();
        panes.bring('a', Target::Into(of_b));
        assert_eq!(
            picture(&panes),
            ["b 100 50 504 816", "a 612 50 504 404", "c 612 462 504 404"]
        );
        // What comes from outside has no place to give.
        panes.bring('d', Target::Into(of_b));
        assert_eq!(
            picture(&panes),
            ["d 100 50 504 816", "a 612 50 504 404", "c 612 462 504 404"]
        );
        assert_eq!(active(&panes), 'd');
    }

    #[test]
    fn a_closed_pane_leaves_its_place_to_its_neighbours() {
        let mut panes = three();
        panes.open('b');
        panes.close(panes.active());
        assert_eq!(picture(&panes), ["a 100 50 504 816", "c 612 50 504 816"]);
        assert_eq!(active(&panes), 'c');
        panes.close(panes.active());
        panes.close(panes.active());
        assert_eq!(picture(&panes), ["? 100 50 1016 816"]);
    }

    #[test]
    fn panes_whose_session_is_gone_are_closed() {
        let mut panes = three();
        panes.retain(|shows| *shows == 'b');
        assert_eq!(picture(&panes), ["b 100 50 1016 816"]);
        panes.retain(|_| false);
        assert_eq!(picture(&panes), ["? 100 50 1016 816"]);
    }

    #[test]
    fn a_border_is_dragged_as_far_as_both_sides_can_be_smaller() {
        let mut panes = three();
        let border = panes.layout(&room()).borders[0].clone();
        assert_eq!(border.axis, Axis::Horizontal);
        for (by, places) in [
            (
                100.,
                ["a 100 50 604 816", "b 712 50 404 404", "c 712 462 404 404"],
            ),
            (
                900.,
                ["a 100 50 728 816", "b 836 50 280 404", "c 836 462 280 404"],
            ),
            (
                -900.,
                ["a 100 50 280 816", "b 388 50 728 404", "c 388 462 728 404"],
            ),
        ] {
            panes.drag(&border, px(by));
            assert_eq!(picture(&panes), places);
        }
        panes.even_out(&panes.layout(&room()).borders[0].clone());
        assert_eq!(picture(&panes), picture(&three()));
    }

    #[test]
    fn a_pane_fills_the_content_area_and_goes_back() {
        let mut panes = three();
        panes.toggle_filled();
        assert_eq!(picture(&panes), ["c 100 50 1016 816"]);
        assert!(panes.layout(&room()).borders.is_empty());
        // The others can still be reached.
        panes.open('a');
        assert_eq!(picture(&panes), ["a 100 50 1016 816"]);
        panes.toggle_filled();
        assert_eq!(picture(&panes), picture(&three()));
    }

    #[test]
    fn where_there_is_little_room_panes_shrink_and_then_only_the_active_one_is_shown() {
        let mut panes = three();
        let border = panes.layout(&room()).borders[0].clone();
        panes.drag(&border, px(200.));
        let narrow = |width: f32| {
            let mut room = room();
            room.area.size.width = px(width);
            room
        };
        assert_eq!(
            picture_in(&panes, &narrow(588.)),
            ["a 100 50 300 816", "b 408 50 280 404", "c 408 462 280 404"]
        );
        assert!(!panes.has_room(&narrow(567.)));
        assert_eq!(picture_in(&panes, &narrow(567.)), ["c 100 50 567 816"]);
        // The arrangement itself has not changed.
        assert_eq!(picture(&panes)[0], "a 100 50 704 816");
    }

    #[test]
    fn a_change_can_be_looked_at_before_it_is_made() {
        let panes = three();
        let to = beside(&panes, 'a', Edge::Left);
        let place = panes.preview(&room(), |panes| panes.bring('c', to));
        let place = place.expect("there is room");
        assert_eq!(
            place,
            Bounds::new(point(px(100.), px(50.)), size(px(280.), px(816.)))
        );
    }

    #[test]
    fn where_something_is_dropped_says_where_it_goes() {
        let panes = three();
        let of = |what: char| panes.pane_of(&what).unwrap();
        for (x, y, target) in [
            (350., 450., Some(Target::Into(of('a')))),
            (150., 450., Some(Target::Beside(of('a'), Edge::Left))),
            (560., 500., Some(Target::Beside(of('a'), Edge::Right))),
            (860., 80., Some(Target::Beside(of('b'), Edge::Top))),
            (860., 430., Some(Target::Beside(of('b'), Edge::Bottom))),
            (105., 450., Some(Target::Along(Edge::Left))),
            (860., 860., Some(Target::Along(Edge::Bottom))),
            (90., 450., None),
        ] {
            assert_eq!(
                panes.target(point(px(x), px(y)), &room()),
                target,
                "{x} {y}"
            );
        }
        // A pane that is alone has no whole side beside its own.
        let alone = Panes::new(Some('a'));
        let left = Target::Beside(alone.active(), Edge::Left);
        assert_eq!(alone.target(point(px(105.), px(450.)), &room()), Some(left));
    }

    #[test]
    fn keys_lead_to_the_neighbour_and_push_a_pane_past_it() {
        let mut panes = three();
        let of = |what: char| panes.pane_of(&what);
        let neighbour = |what: char, edge| panes.neighbour(of(what).unwrap(), edge, &room());
        assert_eq!(neighbour('a', Edge::Right), of('b'));
        assert_eq!(neighbour('b', Edge::Bottom), of('c'));
        assert_eq!(neighbour('c', Edge::Left), of('a'));
        assert_eq!(neighbour('c', Edge::Right), None);

        let c = of('c').unwrap();
        panes.push(c, Edge::Top, &room());
        assert_eq!(
            picture(&panes),
            ["a 100 50 504 816", "c 612 50 504 404", "b 612 462 504 404"]
        );
        panes.push(c, Edge::Top, &room());
        assert_eq!(
            picture(&panes),
            [
                "c 100 50 1016 404",
                "a 100 462 504 404",
                "b 612 462 504 404"
            ]
        );
    }

    #[test]
    fn the_keys_go_back_through_the_panes_as_they_were_active() {
        let mut panes = three();
        panes.go_back();
        assert_eq!(active(&panes), 'b');
        panes.go_back();
        assert_eq!(active(&panes), 'c');
        panes.go_far_back();
        assert_eq!(active(&panes), 'a');
    }

    #[test]
    fn an_arrangement_is_kept() {
        let mut panes = three();
        panes.open('b');
        let border = panes.layout(&room()).borders[1].clone();
        panes.drag(&border, px(100.));
        panes.toggle_filled();
        let kept = serde_json::to_value(&panes).unwrap();
        let mut found: Panes<char> = serde_json::from_value(kept).unwrap();
        panes.toggle_filled();
        assert_eq!(picture(&found), picture(&panes));
        assert_eq!(active(&found), 'b');
        // Those that are made later are new.
        let new = found.divide(found.active(), Edge::Right);
        assert_eq!(panes.shown(new), None);
        assert_eq!(found.all().len(), 4);
    }

    #[test]
    fn what_was_kept_and_makes_no_sense_is_forgotten() {
        let pane = |id: u32, shows: char| serde_json::json!({ "share": -1., "node": { "Pane": { "id": id, "shows": shows } } });
        for parts in [
            vec![],
            vec![pane(1, 'a'), pane(1, 'b')],
            vec![pane(1, 'a'), pane(2, 'a')],
        ] {
            let kept = serde_json::json!({
                "root": { "Split": { "axis": "Horizontal", "parts": parts } },
                "recent": [7],
            });
            let found: Panes<char> = serde_json::from_value(kept).unwrap();
            assert_eq!(picture(&found), ["? 100 50 1016 816"]);
        }
        let kept = serde_json::json!({
            "root": { "Split": { "axis": "Vertical", "parts": [pane(3, 'a'), pane(4, 'b')] } },
            "recent": [7, 4],
        });
        let found: Panes<char> = serde_json::from_value(kept).unwrap();
        assert_eq!(picture(&found), ["a 100 50 1016 404", "b 100 462 1016 404"]);
        assert_eq!(active(&found), 'b');
    }
}
