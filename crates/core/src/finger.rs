//! A finger on a touch screen. Unlike a pointer it is not there before it presses, it trembles, and the same movement
//! can mean scrolling or dragging. What it means is decided here, once, and does not change until it lifts.
use crate::config::Edge;
use std::time::{Duration, Instant};

/// How long a finger rests before it means the right mouse button.
pub const HOLD: Duration = Duration::from_millis(500);
/// Travel that is still a tap, in units of the interface.
const TREMBLE: f32 = 10.0;
/// A finger that has rested this long before it lifts has stopped the list.
const STOPPED: Duration = Duration::from_millis(80);
/// Nobody follows a list that goes faster, in units per second.
const FASTEST: f32 = 5000.0;

/// What is under the finger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under {
    /// A slider, which follows a finger sideways.
    Slider,
    /// The bar at that edge: its icons and islands follow along it, and there is nothing to scroll.
    Bar(Edge),
    Page,
    /// A list that was still on its way. The finger stops it and presses nothing.
    Moving,
    /// That edge of the screen, while the bar is away.
    Edge(Edge),
    /// The right side of the screen.
    Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    Resting,
    Dragging,
    Scrolling,
    /// Something comes in from the side once it lifts.
    Pulling,
    /// Nothing more comes of it.
    Spent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Nothing,
    /// Take hold where the finger came down, then follow it.
    Take,
    Follow,
    /// The list moves by this much; positive shows what is further down.
    Scroll(f32),
    /// The bar is pulled in from the edge.
    Call,
    /// The bar is pushed back over the edge.
    Away,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lift {
    Nothing,
    Tap,
    /// What was dragged is let go.
    Drop,
    /// The list goes on with this speed, in units per second.
    Push(f32),
    /// Pulled in from the side. Only now, so that the finger is out of the way when the panel opens.
    Side,
}

#[derive(Clone, Copy, Debug)]
pub struct Finger {
    from: (f32, f32),
    under: Under,
    doing: Doing,
    y: f32,
    at: Instant,
    /// Units per second, smoothed.
    speed: f32,
}
impl Finger {
    pub fn down(under: Under, at: (f32, f32), now: Instant) -> Finger {
        Finger { from: at, under, doing: Doing::Resting, y: at.1, at: now, speed: 0.0 }
    }
    /// It has neither moved nor become anything else.
    pub fn resting(&self) -> bool {
        self.doing == Doing::Resting
    }
    pub fn dragging(&self) -> bool {
        self.doing == Doing::Dragging
    }
    /// It has done its work, such as opening a menu; lifting it means nothing.
    pub fn spend(&mut self) {
        self.doing = Doing::Spent;
    }

    pub fn moved(&mut self, (x, y): (f32, f32), now: Instant) -> Step {
        match self.doing {
            Doing::Spent | Doing::Pulling => Step::Nothing,
            Doing::Dragging => Step::Follow,
            Doing::Resting => {
                let (dx, dy) = (x - self.from.0, y - self.from.1);
                if dx.hypot(dy) <= TREMBLE {
                    return Step::Nothing;
                }
                // The list starts to move from here, without a jump.
                (self.y, self.at) = (y, now);
                let sideways = dx.abs() > dy.abs();
                let step = match self.under {
                    Under::Bar(e) | Under::Edge(e) if sideways == e.upright() => {
                        let (x, y) = e.inward(1.0);
                        match (self.under, dx * x + dy * y > 0.0) {
                            (Under::Edge(_), true) => Step::Call,
                            (Under::Bar(_), false) => Step::Away,
                            _ => Step::Nothing,
                        }
                    }
                    _ => Step::Nothing,
                };
                self.doing = match (self.under, sideways) {
                    (Under::Slider, true) => Doing::Dragging,
                    (Under::Bar(e), _) if sideways != e.upright() => Doing::Dragging,
                    (Under::Slider | Under::Page | Under::Moving, false) => Doing::Scrolling,
                    (Under::Side, true) if dx < 0.0 => Doing::Pulling,
                    _ => Doing::Spent,
                };
                if self.dragging() {
                    Step::Take
                } else {
                    step
                }
            }
            Doing::Scrolling => {
                let time = now.saturating_duration_since(self.at).as_secs_f32();
                // Several reports can come at the same time. The next one makes up for it.
                if time < 0.0005 {
                    return Step::Nothing;
                }
                let by = self.y - y;
                self.speed += (by / time - self.speed) * 0.5;
                (self.y, self.at) = (y, now);
                Step::Scroll(by)
            }
        }
    }

    pub fn lift(self, now: Instant) -> Lift {
        match self.doing {
            Doing::Resting if self.under != Under::Moving => Lift::Tap,
            Doing::Dragging => Lift::Drop,
            Doing::Pulling => Lift::Side,
            Doing::Scrolling if now.saturating_duration_since(self.at) < STOPPED => Lift::Push(self.speed.clamp(-FASTEST, FASTEST)),
            _ => Lift::Nothing,
        }
    }
}

/// Windows says when somebody last touched, pressed or typed anything, but not where. What we heard nothing of ourselves
/// happened elsewhere, such as a tap on another window.
#[derive(Clone, Copy, Debug)]
pub struct Elsewhere {
    last: u32,
    at: Instant,
    /// Nothing has moved for a moment, so what comes next has just come down. A thumb that holds a tablet never stops.
    quiet: bool,
    /// Something came. It counts at the next look, for our own windows may hear of it only now.
    came: bool,
}
impl Elsewhere {
    const QUIET: Duration = Duration::from_millis(100);

    /// `last` is when Windows saw anything last. We know what it was.
    pub fn ours(last: u32, now: Instant) -> Elsewhere {
        Elsewhere { last, at: now, quiet: false, came: false }
    }
    /// Has something happened that was not for us?
    pub fn look(&mut self, last: u32, now: Instant) -> bool {
        if self.came {
            return true;
        }
        if last != self.last {
            (self.last, self.at) = (last, now);
            self.came = std::mem::take(&mut self.quiet);
        } else if now.saturating_duration_since(self.at) >= Self::QUIET {
            self.quiet = true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t: Instant, n: u64) -> Instant {
        t + Duration::from_millis(n)
    }

    #[test]
    fn a_tap_elsewhere_is_noticed() {
        let t = Instant::now();
        let mut e = Elsewhere::ours(10, t);
        assert!(!e.look(10, ms(t, 50)));
        assert!(!e.look(10, ms(t, 120)));
        assert!(!e.look(170, ms(t, 170)));
        assert!(e.look(170, ms(t, 220)));
    }

    #[test]
    fn a_tap_on_us_is_not_elsewhere() {
        let t = Instant::now();
        let mut e = Elsewhere::ours(10, t);
        assert!(!e.look(10, ms(t, 120)));
        assert!(!e.look(170, ms(t, 170)));
        // The message about it comes after the look.
        e = Elsewhere::ours(170, ms(t, 175));
        assert!(!e.look(170, ms(t, 220)));
    }

    #[test]
    fn a_resting_thumb_is_no_tap() {
        let t = Instant::now();
        let mut e = Elsewhere::ours(0, t);
        assert!((1..80).all(|i| !e.look(i as u32 * 50, ms(t, i * 50))));
    }

    #[test]
    fn a_trembling_finger_still_taps() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Slider, (100.0, 100.0), t);
        assert_eq!(f.moved((106.0, 95.0), ms(t, 30)), Step::Nothing);
        assert!(f.resting());
        assert_eq!(f.lift(ms(t, 90)), Lift::Tap);
    }

    #[test]
    fn sideways_drags_and_stays_a_drag() {
        for under in [Under::Slider, Under::Bar(Edge::Bottom)] {
            let t = Instant::now();
            let mut f = Finger::down(under, (0.0, 0.0), t);
            assert_eq!(f.moved((14.0, 3.0), ms(t, 10)), Step::Take);
            assert_eq!(f.moved((14.0, 80.0), ms(t, 20)), Step::Follow);
            assert_eq!(f.lift(ms(t, 30)), Lift::Drop);
        }
    }

    #[test]
    fn an_upright_bar_is_dragged_up_and_down() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Bar(Edge::Left), (0.0, 0.0), t);
        assert_eq!(f.moved((3.0, -14.0), ms(t, 10)), Step::Take);
        let mut f = Finger::down(Under::Bar(Edge::Left), (0.0, 0.0), t);
        assert_eq!(f.moved((40.0, 3.0), ms(t, 10)), Step::Nothing);
        assert_eq!(f.lift(ms(t, 20)), Lift::Nothing);
    }

    #[test]
    fn up_and_down_on_a_slider_scrolls_the_page() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Slider, (0.0, 100.0), t);
        assert_eq!(f.moved((2.0, 88.0), ms(t, 10)), Step::Nothing);
        assert!(!f.resting() && !f.dragging());
        assert_eq!(f.moved((40.0, 68.0), ms(t, 20)), Step::Scroll(20.0));
        assert_eq!(f.moved((40.0, 73.0), ms(t, 30)), Step::Scroll(-5.0));
    }

    #[test]
    fn a_list_goes_on_only_when_pushed() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Page, (0.0, 500.0), t);
        for i in 1..=10 {
            f.moved((0.0, 500.0 - 12.0 * i as f32), ms(t, 10 * i));
        }
        assert!(matches!(f.lift(ms(t, 105)), Lift::Push(v) if v > 1000.0 && v <= 1200.0), "{:?}", f.lift(ms(t, 105)));
        assert_eq!(f.lift(ms(t, 400)), Lift::Nothing);
        f.moved((0.0, -5000.0), ms(t, 110));
        assert_eq!(f.lift(ms(t, 111)), Lift::Push(FASTEST));
    }

    #[test]
    fn stopping_a_list_presses_nothing_in_it() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Moving, (0.0, 100.0), t);
        assert_eq!(f.lift(ms(t, 60)), Lift::Nothing);
        f.moved((0.0, 80.0), ms(t, 10));
        assert_eq!(f.moved((0.0, 70.0), ms(t, 20)), Step::Scroll(10.0), "but it can move it on");
    }

    #[test]
    fn nothing_is_lost_when_reports_come_together() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Page, (0.0, 100.0), t);
        f.moved((0.0, 80.0), ms(t, 10));
        assert_eq!(f.moved((0.0, 70.0), ms(t, 10)), Step::Nothing);
        assert_eq!(f.moved((0.0, 60.0), ms(t, 20)), Step::Scroll(20.0));
    }

    /// Into the screen, along the edge a little.
    fn inward(e: Edge, by: f32) -> (f32, f32) {
        let ((x, y), (a, b)) = (e.inward(by), e.turn((3.0, 0.0)));
        (x + a, y + b)
    }

    #[test]
    fn only_a_push_away_from_the_edge_calls_the_bar() {
        let t = Instant::now();
        for e in Edge::ALL.iter().copied() {
            let along = e.turn((20.0, 0.0));
            for (to, step) in [(inward(e, 14.0), Step::Call), (inward(e, -14.0), Step::Nothing), (along, Step::Nothing)] {
                let mut f = Finger::down(Under::Edge(e), (0.0, 0.0), t);
                assert_eq!(f.moved((0.0, 0.0), ms(t, 5)), Step::Nothing);
                assert_eq!(f.moved(to, ms(t, 10)), step, "{e:?} {to:?}");
                // Once is enough, and lifting it clicks nothing.
                assert_eq!(f.moved((to.0 * 4.0, to.1 * 4.0), ms(t, 20)), Step::Nothing);
                assert_eq!(f.lift(ms(t, 30)), Lift::Nothing);
            }
            // The pill can be out there alone, and is still tapped.
            assert_eq!(Finger::down(Under::Edge(e), (0.0, 0.0), t).lift(ms(t, 50)), Lift::Tap);
        }
    }

    #[test]
    fn the_bar_is_pushed_back_and_the_side_is_pulled_in() {
        let t = Instant::now();
        let bars = Edge::ALL.iter().flat_map(|e| [(Under::Bar(*e), inward(*e, -14.0), Step::Away, Lift::Nothing), (Under::Bar(*e), inward(*e, 14.0), Step::Nothing, Lift::Nothing)]);
        let side = [((-14.0, 3.0), Lift::Side), ((14.0, 3.0), Lift::Nothing), ((-3.0, 14.0), Lift::Nothing)].map(|(to, lift)| (Under::Side, to, Step::Nothing, lift));
        for (under, to, step, lift) in bars.chain(side) {
            let mut f = Finger::down(under, (0.0, 0.0), t);
            assert_eq!(f.moved(to, ms(t, 10)), step, "{under:?} {to:?}");
            assert_eq!(f.moved((to.0 * 4.0, to.1 * 4.0), ms(t, 20)), Step::Nothing);
            assert_eq!(f.lift(ms(t, 30)), lift);
        }
    }

    #[test]
    fn neither_a_swipe_over_the_bar_nor_a_finger_that_opened_a_menu_does_anything() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Bar(Edge::Bottom), (0.0, 0.0), t);
        assert_eq!(f.moved((3.0, -40.0), ms(t, 20)), Step::Nothing);
        assert_eq!(f.lift(ms(t, 30)), Lift::Nothing);
        let mut f = Finger::down(Under::Page, (0.0, 0.0), t);
        f.spend();
        assert_eq!(f.moved((0.0, 90.0), ms(t, 600)), Step::Nothing);
        assert_eq!(f.lift(ms(t, 700)), Lift::Nothing);
    }
}
