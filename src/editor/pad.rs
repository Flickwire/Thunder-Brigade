//! The editor by controller: a pointer of its own that the right stick moves, and
//! buttons that stand in for the mouse's and for keys. Menus and windows take the
//! rest through `Nav`, like all others.
use super::{Editor, Pointer, menus::{Act, Open}, plan::{Frame, Grip, MAP, movable}};
use crate::{map::{Mark, cells, pick}, nav::{Hands, Nav}, pages::inside};
use glam::{Vec2, vec2};
use thunder_brigade::{assets::{draft::{Key, Thing, What}, ui::Atlas}, input::PadState};

/// The pointer's speed, as on the battle's map, in the 640x480 layout.
const SPEED: f32 = 420.0;
/// How much of it is left over something that can be picked.
const SLOW: f32 = 0.4;
/// How near the pointer has to be to something to take it.
const NEAR: f32 = 12.0;
/// How long B is held to delete.
const HOLD: f32 = 0.6;
/// Object, New Tank, with the first tank lit.
const QUICK: Open = Open { menu: 3, item: Some(1), out: true, sub: Some(0) };

#[derive(Default)]
pub struct Stick {
    /// The controller was used since the mouse last moved.
    pub on: bool,
    pub at: Vec2,
    /// The pointer or the view under it moved in this frame.
    moved: bool,
    /// The pointer is over something that can be picked.
    slow: bool,
    /// What B is held on, and for how long.
    held: Option<(Key, f32)>,
}

impl Stick {
    /// Lets go of what B was held on.
    pub fn forget(&mut self) { self.held = None; }
    /// What is about to be deleted, and how far along that is.
    pub fn doomed(&self) -> Option<(Key, f32)> { self.held.map(|(k, t)| (k, t / HOLD)) }
    /// A is the mouse's button.
    pub fn pointer(&self, hands: &Hands) -> Pointer {
        let (now, was) = (hands.was.climb, hands.before.climb);
        Pointer { at: self.at, moved: self.moved, down: now, pressed: now && !was, released: was && !now }
    }
}

/// How far a stick takes the pointer in one frame, down the screen being positive.
fn push(stick: Vec2, dt: f32) -> Vec2 { stick * vec2(1.0, -1.0) * stick.length() * SPEED * dt }

impl Editor {
    /// The mouse takes over as soon as it moves, and the controller when it's used.
    /// `mouse` is where the mouse is, which is where the pointer starts from.
    pub(super) fn wake(&mut self, nav: &Nav, hands: &Hands, mouse: Vec2) {
        let now = hands.was;
        if nav.moved || nav.click { self.stick.on = false; }
        else if now.left != Vec2::ZERO || now.right != Vec2::ZERO || (now != hands.before && now != PadState::default()) {
            if !self.stick.on { self.stick.at = if inside([0.0, 0.0, 640.0, 480.0], mouse) { mouse } else { vec2(MAP[0] + MAP[2] / 2.0, MAP[1] + MAP[3] / 2.0) }; }
            self.stick.on = true;
        }
    }

    /// Looks further along, by a distance on the screen.
    fn pan(&mut self, by: Vec2) {
        if by != Vec2::ZERO { self.plan.look(self.plan.mid + by * vec2(1.0, -1.0) / (self.plan.zoom as f32).exp2()); }
    }

    /// The sticks: the right one points and the left one scrolls.
    pub(super) fn roam(&mut self, hands: &Hands, dt: f32) {
        self.stick.moved = false;
        if !self.stick.on { return; }
        let (now, was, mid) = (hands.was, self.stick.at, self.plan.mid);
        self.pan(push(now.left, dt));
        let slow = if self.stick.slow && self.plan.grip == Grip::None { SLOW } else { 1.0 };
        let holding = self.plan.carry.is_some() || matches!(self.plan.grip, Grip::Thing(..));
        // Anything held stays on the map, which scrolls when pushed at its edge.
        let (low, high) = if holding { (vec2(MAP[0], MAP[1]), vec2(MAP[0] + MAP[2], MAP[1] + MAP[3]) - 1.0) } else { (Vec2::ZERO, vec2(639.0, 479.0)) };
        let to = self.stick.at.clamp(low, high) + push(now.right, dt) * slow;
        self.stick.at = to.clamp(low, high);
        if holding { self.pan(to - self.stick.at); }
        self.stick.moved = self.stick.at != was || self.plan.mid != mid;
    }

    /// What is under the pointer, `at` from the map's corner. A controller also
    /// takes what is near, and rather what it can move.
    pub(super) fn under(&mut self, a: &Atlas, f: &Frame, things: &[Thing], list: &[Mark], at: Vec2) -> Option<Key> {
        let shape = |f: usize| a.frames("MapBitmaps").get(f).copied().unwrap_or_default();
        let find = |list: &[Mark], slack| pick(&f.view, list, at, slack, |f| vec2(shape(f).w, shape(f).h), |f, q| a.solid(&shape(f), q)).and_then(|i| list[i].id);
        let can = |k: &Key| things.iter().any(|t| t.key == *k && movable(t, self.team));
        let hit = if self.stick.on {
            let mine: Vec<Mark> = list.iter().filter(|m| m.id.as_ref().is_some_and(can)).cloned().collect();
            find(list, 0.0).or_else(|| find(&mine, NEAR)).or_else(|| find(list, NEAR))
        } else { find(list, 0.0) };
        self.stick.slow = hit.as_ref().is_some_and(can);
        hit
    }

    /// The buttons that work the menus, apart from those that `Nav` has. True if one
    /// of them was pressed.
    pub(super) fn skim(&mut self, o: Open, hands: &Hands) -> bool {
        let hit = |f: fn(&PadState) -> bool| f(&hands.was) && !f(&hands.before);
        let to = |menu| Some(Open { menu, item: Some(0), ..Default::default() });
        if hit(|p| p.pause) { self.menu = None; }
        else if hit(|p| p.target) { self.menu = Some(QUICK); }
        else if hit(|p| p.prev) { self.menu = to((o.menu + 4) % 5); }
        else if hit(|p| p.next) { self.menu = to((o.menu + 1) % 5); }
        else { return false; }
        true
    }

    /// Selects the next or last thing that can be, and takes the pointer to it.
    fn walk(&mut self, by: i32, (s, d): (f32, Vec2)) {
        let all: Vec<Thing> = self.draft.things().into_iter().filter(|t| movable(t, self.team)).collect();
        if all.is_empty() { return; }
        let i = all.iter().position(|t| Some(t.key) == self.plan.chosen).map_or(0, |i| (i as i32 + by).rem_euclid(all.len() as i32) as usize);
        let at = cells(all[i].at);
        self.plan.chosen = Some(all[i].key);
        let place = |f: Frame| f.view.place(at) + f.from;
        if !inside(MAP, place(self.plan.frame(s, d))) { self.plan.look(at); }
        self.stick.at = place(self.plan.frame(s, d));
        self.stick.on = true;
    }

    /// The other buttons, on the map. True if it's time to leave.
    pub(super) fn buttons(&mut self, hands: &Hands, screen: (f32, Vec2), dt: f32) -> bool {
        let now = hands.was;
        let hit = |f: fn(&PadState) -> bool| f(&now) && !f(&hands.before);
        if hit(|p| p.pause) { self.menu = Some(Open { item: Some(0), ..Default::default() }); }
        else if hit(|p| p.target) { self.menu = Some(QUICK); }
        if self.menu.is_some() { self.stick.forget(); return false; }
        if hit(|p| p.prev) { self.plan.zoom(-1); }
        if hit(|p| p.next) { self.plan.zoom(1); }
        if hit(|p| p.sensors) && self.state().target.is_some() { self.act(Act::Target); }
        if hit(|p| p.restart) && self.state().info { self.act(Act::Info); self.stick.forget(); return false; }
        if hit(|p| p.dpad[1]) { self.turn(1.0); }
        if hit(|p| p.dpad[3]) { self.turn(-1.0); }
        if self.plan.carry.is_none() && self.plan.grip == Grip::None {
            if hit(|p| p.dpad[0]) { self.walk(-1, screen); }
            if hit(|p| p.dpad[2]) { self.walk(1, screen); }
        }
        // B undoes one thing at a time, and deletes if it's held.
        if hit(|p| p.descend) {
            if self.plan.carry.take().is_some() { return false; }
            match self.chosen().filter(|t| t.what != What::Pilot) {
                Some(t) => self.stick.held = Some((t.key, 0.0)),
                None => return self.act(Act::Exit),
            }
        } else if let Some((key, t)) = self.stick.held.take() && self.plan.chosen == Some(key) {
            if !now.descend { self.deselect(); }
            else if t + dt >= HOLD { self.act(Act::Delete); }
            else { self.stick.held = Some((key, t + dt)); }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tests::editor;

    const FRAME: f32 = 1.0 / 60.0;
    /// An editor at the original's size with a controller, and no pictures.
    struct Rig { e: Editor, a: Atlas, hands: Hands }
    impl Rig {
        fn new() -> Self { Rig { e: editor(), a: Atlas::blank(vec![]), hands: Hands::default() } }
        /// One frame with the controller like this; true if it's time to leave.
        fn pad(&mut self, now: PadState, dt: f32) -> bool {
            let mut nav = Nav::default();
            self.hands.pad(&mut nav, now);
            self.e.input(&self.a, &nav, &self.hands, Pointer::away(), (1.0, Vec2::ZERO), self.e.windows.open(), dt).0
        }
        /// A press and release.
        fn tap(&mut self, now: PadState) -> bool { let a = self.pad(now, FRAME); a | self.pad(PadState::default(), FRAME) }
        /// Puts the pointer over a cell.
        fn point(&mut self, cell: Vec2) { let f = self.e.plan.frame(1.0, Vec2::ZERO); (self.e.stick.on, self.e.stick.at) = (true, f.view.place(cell) + f.from); }
        /// A new tank of the edited side, at a cell.
        fn tank(&mut self, at: Vec2) -> Key { self.e.act(Act::Tank("UTB")); self.e.put(at); self.e.plan.chosen.unwrap() }
        fn pilot(&self) -> Key { self.e.pilot().unwrap().key }
        fn things(&self) -> usize { self.e.draft.things().len() }
    }
    fn a() -> PadState { PadState { climb: true, ..Default::default() } }
    fn b() -> PadState { PadState { descend: true, ..Default::default() } }
    fn y() -> PadState { PadState { target: true, ..Default::default() } }
    fn right(x: f32, y: f32) -> PadState { PadState { right: vec2(x, y), ..Default::default() } }
    fn dpad(i: usize) -> PadState { let mut p = PadState::default(); p.dpad[i] = true; p }

    #[test]
    fn a_selects_and_drags() {
        let mut r = Rig::new();
        let tank = r.tank(vec2(40.0, 0.0));
        r.e.deselect();
        // A little off it is near enough.
        r.point(vec2(48.0, 0.0));
        r.pad(a(), FRAME);
        assert_eq!(r.e.plan.chosen, Some(tank));
        for _ in 0..30 { r.pad(PadState { climb: true, ..right(0.0, 1.0) }, FRAME); }
        r.pad(PadState::default(), FRAME);
        let at = cells(r.e.chosen().unwrap().at);
        assert!((at.x - 40.0).abs() < 0.1 && (at.y - 210.0).abs() < 3.0 && r.e.plan.grip == Grip::None, "{at}");
        // Dragging empty ground moves the view instead.
        r.point(vec2(-100.0, 0.0));
        let mid = r.e.plan.mid;
        r.pad(a(), FRAME);
        r.pad(PadState { climb: true, ..right(1.0, 0.0) }, 0.1);
        assert!((r.e.plan.mid.x - (mid.x - 42.0)).abs() < 0.1, "{}", r.e.plan.mid);
    }
    #[test]
    fn speed_is_by_time_and_slower_over_what_can_be_picked() {
        let go = |frames: usize, dt: f32| {
            let mut r = Rig::new();
            r.point(vec2(-100.0, 0.0));
            let was = r.e.stick.at;
            for _ in 0..frames { r.pad(PadState { left: vec2(0.0, 1.0), ..right(1.0, 0.0) }, dt); }
            (r.e.stick.at - was, r.e.plan.mid)
        };
        let (slow, fast) = (go(15, 1.0 / 30.0), go(120, 1.0 / 240.0));
        assert!((slow.0 - fast.0).length() < 0.1 && (slow.1 - fast.1).length() < 0.1 && (slow.0.x - 210.0).abs() < 0.1 && slow.1.y > 200.0, "{slow:?} {fast:?}");
        let mut r = Rig::new();
        r.point(Vec2::ZERO);
        r.pad(dpad(1), FRAME);
        let was = r.e.stick.at.x;
        r.pad(right(1.0, 0.0), 0.01);
        assert!((r.e.stick.at.x - was - 4.2 * SLOW).abs() < 0.01);
    }
    #[test]
    fn a_new_tank_is_added_carried_and_put_down() {
        let mut r = Rig::new();
        r.tap(y());
        assert_eq!(r.e.menu, Some(QUICK));
        r.tap(a());
        assert!(r.e.menu.is_none() && r.e.plan.carry.is_some_and(|c| c.kind == "UTS1") && r.things() == 1);
        // Pushed against the edge, the map scrolls and the pointer stays.
        r.point(vec2(0.0, 0.0));
        for _ in 0..120 { r.pad(right(1.0, 0.0), FRAME); }
        assert!(r.e.stick.at.x == MAP[0] + MAP[2] - 1.0 && r.e.plan.mid.x > 500.0, "{} {}", r.e.stick.at, r.e.plan.mid);
        r.tap(a());
        assert!(r.e.plan.carry.is_none() && r.things() == 2 && cells(r.e.chosen().unwrap().at).x > 600.0);
        // B drops one that is carried, and only that.
        r.tap(y());
        r.tap(a());
        r.tap(b());
        assert!(r.e.plan.carry.is_none() && r.things() == 2 && r.e.chosen().is_some_and(|t| t.what == What::Tank));
    }
    #[test]
    fn menus_go_by_buttons() {
        let mut r = Rig::new();
        let pause = PadState { pause: true, ..Default::default() };
        r.tap(pause);
        assert_eq!(r.e.menu, Some(Open { item: Some(0), ..Default::default() }));
        r.tap(PadState { next: true, ..Default::default() });
        assert_eq!(r.e.menu.map(|o| o.menu), Some(1));
        r.tap(PadState { prev: true, ..Default::default() });
        r.tap(PadState { prev: true, ..Default::default() });
        assert_eq!(r.e.menu.map(|o| o.menu), Some(4));
        r.tap(pause);
        assert!(r.e.menu.is_none() && r.e.plan.zoom == 0);
        // B closes one level at a time.
        r.tap(y());
        r.tap(b());
        assert!(r.e.menu.is_some_and(|o| !o.out));
        r.tap(b());
        assert!(r.e.menu.is_none() && !r.e.windows.open());
        r.e.plan.land = Some([Vec2::splat(-2000.0), Vec2::splat(2000.0)]);
        r.tap(PadState { next: true, ..Default::default() });
        r.tap(PadState { prev: true, ..Default::default() });
        r.tap(PadState { prev: true, ..Default::default() });
        assert_eq!(r.e.plan.zoom, -1);
    }
    #[test]
    fn holding_b_deletes_and_a_short_press_deselects() {
        let mut r = Rig::new();
        let tank = r.tank(vec2(40.0, 0.0));
        r.pad(b(), 0.1);
        for _ in 0..5 { r.pad(b(), 0.1); }
        assert!(r.things() == 2 && r.e.stick.doomed().is_some_and(|d| d.0 == tank && d.1 > 0.8));
        r.pad(PadState::default(), 0.1);
        assert!(r.things() == 2 && r.e.plan.chosen == Some(r.pilot()) && r.e.stick.doomed().is_none());
        r.tank(vec2(60.0, 0.0));
        for _ in 0..7 { assert!(!r.pad(b(), 0.11)); }
        assert!(r.things() == 2 && r.e.plan.chosen == Some(r.pilot()));
        // Still held, it does no more; pressed anew with nothing selected, it leaves.
        for _ in 0..20 { assert!(!r.pad(b(), 0.11)); }
        assert!(!r.e.windows.open());
        r.tank(Vec2::ZERO);
        r.e.deselect();
        r.pad(PadState::default(), FRAME);
        assert!(!r.tap(b()) && r.e.windows.open(), "changes are asked about");
        assert!(Rig::new().tap(b()));
    }
    #[test]
    fn dpad_walks_and_turns_and_x_marks() {
        let mut r = Rig::new();
        r.e.act(Act::Edit(1));
        r.e.act(Act::Tank("MTB"));
        r.e.put(vec2(900.0, 0.0));
        let foe = r.e.plan.chosen;
        r.tap(PadState { sensors: true, ..Default::default() });
        assert!(r.e.chosen().unwrap().target);
        r.tap(PadState { restart: true, ..Default::default() });
        assert!(r.e.windows.open());
        r.e.windows = Default::default();
        // The pilot and the side's own, round and round, wherever they are.
        r.tap(dpad(2));
        assert_eq!(r.e.plan.chosen, Some(r.pilot()));
        r.tap(dpad(0));
        assert!(r.e.plan.chosen == foe && r.e.plan.mid.x == 900.0 && inside(MAP, r.e.stick.at));
        r.tap(dpad(2));
        r.tap(dpad(1));
        r.tap(dpad(1));
        assert_eq!(r.e.chosen().map(|t| (t.what, t.dir)), Some((What::Pilot, 45.0)));
        r.tap(dpad(3));
        assert!((r.e.chosen().unwrap().dir - 22.5).abs() <= 0.5);
    }
    #[test]
    fn the_mouse_and_the_controller_take_over_from_each_other() {
        let mut r = Rig::new();
        r.pad(PadState::default(), FRAME);
        assert!(!r.e.pointing());
        r.pad(right(0.5, 0.0), FRAME);
        assert!(r.e.pointing() && r.e.stick.at.y == 272.5);
        let nav = Nav { moved: true, ..Default::default() };
        r.e.input(&r.a, &nav, &r.hands, Pointer { at: vec2(100.0, 200.0), moved: true, ..Default::default() }, (1.0, Vec2::ZERO), false, FRAME);
        assert!(!r.e.pointing());
    }
}
