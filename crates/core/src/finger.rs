//! A finger on a touch screen. Unlike a pointer it is not there before it presses, it trembles, and the same movement
//! can mean scrolling or dragging. What it means is decided here, once, and does not change until it lifts.
use std::time::{Duration, Instant};

/// How long a finger rests before it means the right mouse button.
pub const HOLD: Duration = Duration::from_millis(500);
/// Travel that is still a tap, in units of the interface.
const TREMBLE: f32 = 10.0;
/// How long a page goes on after a finger has pushed it away.
const GLIDE: f32 = 0.22;
/// The furthest it goes on.
const FURTHEST: f32 = 900.0;
/// A finger that has rested this long before it lifts has stopped the page.
const STOPPED: Duration = Duration::from_millis(80);

/// What is under the finger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under {
    /// Something that follows a finger sideways, such as a slider.
    Handle,
    /// The bar with its icons: there is nothing to scroll. `up`: it came from below.
    Bar { up: bool },
    Page,
    /// The edge of the screen while the bar is away. `up`: the bar comes from below.
    Edge { up: bool },
    /// The right side of the screen.
    Side,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doing {
    Resting,
    Dragging,
    Scrolling,
    /// In from the side, until it lifts.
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
    /// The page moves by this much; positive shows what is further down.
    Scroll(f32),
    /// Pushed in from the edge: the bar is wanted.
    Call,
    /// Pushed back over the edge.
    Away,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lift {
    Nothing,
    Tap,
    /// What was dragged is let go.
    Drop,
    /// The page goes on by this much.
    Glide(f32),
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
    pub fn resting(&self) -> bool {
        self.doing == Doing::Resting
    }
    pub fn dragging(&self) -> bool {
        self.doing == Doing::Dragging
    }
    /// It has become something else, such as a menu; lifting it means nothing.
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
                // The page starts to move from here, without a jump.
                (self.y, self.at) = (y, now);
                let sideways = dx.abs() > dy.abs();
                let step = match self.under {
                    Under::Edge { up } if !sideways && (dy < 0.0) == up => Step::Call,
                    Under::Bar { up } if !sideways && (dy > 0.0) == up => Step::Away,
                    _ => Step::Nothing,
                };
                self.doing = match self.under {
                    Under::Handle | Under::Bar { .. } if sideways => Doing::Dragging,
                    Under::Handle | Under::Page if !sideways => Doing::Scrolling,
                    Under::Side if sideways && dx < 0.0 => Doing::Pulling,
                    _ => Doing::Spent,
                };
                if self.doing == Doing::Dragging {
                    Step::Take
                } else {
                    step
                }
            }
            Doing::Scrolling => {
                let by = self.y - y;
                let time = now.saturating_duration_since(self.at).as_secs_f32();
                // Several reports can come at the same time.
                if time > 0.0005 {
                    self.speed += (by / time - self.speed) * 0.5;
                    self.at = now;
                    self.y = y;
                    Step::Scroll(by)
                } else {
                    Step::Nothing
                }
            }
        }
    }

    pub fn lift(self, now: Instant) -> Lift {
        match self.doing {
            Doing::Resting => Lift::Tap,
            Doing::Dragging => Lift::Drop,
            Doing::Pulling => Lift::Side,
            Doing::Scrolling if now.saturating_duration_since(self.at) < STOPPED => Lift::Glide((self.speed * GLIDE).clamp(-FURTHEST, FURTHEST)),
            Doing::Scrolling | Doing::Spent => Lift::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t: Instant, n: u64) -> Instant {
        t + Duration::from_millis(n)
    }

    #[test]
    fn a_trembling_finger_still_taps() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Handle, (100.0, 100.0), t);
        assert_eq!(f.moved((106.0, 95.0), ms(t, 30)), Step::Nothing);
        assert!(f.resting());
        assert_eq!(f.lift(ms(t, 90)), Lift::Tap);
    }

    #[test]
    fn sideways_drags_a_handle_and_stays_a_drag() {
        for under in [Under::Handle, Under::Bar { up: true }] {
            let t = Instant::now();
            let mut f = Finger::down(under, (0.0, 0.0), t);
            assert_eq!(f.moved((14.0, 3.0), ms(t, 10)), Step::Take);
            assert_eq!(f.moved((14.0, 80.0), ms(t, 20)), Step::Follow);
            assert_eq!(f.lift(ms(t, 30)), Lift::Drop);
        }
    }

    #[test]
    fn up_and_down_on_a_slider_scrolls_the_page() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Handle, (0.0, 100.0), t);
        assert_eq!(f.moved((2.0, 88.0), ms(t, 10)), Step::Nothing);
        assert!(!f.resting() && !f.dragging());
        assert_eq!(f.moved((40.0, 68.0), ms(t, 20)), Step::Scroll(20.0));
        assert_eq!(f.moved((40.0, 73.0), ms(t, 30)), Step::Scroll(-5.0));
    }

    #[test]
    fn a_page_glides_on_only_when_pushed() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Page, (0.0, 500.0), t);
        for i in 1..=10 {
            f.moved((0.0, 500.0 - 12.0 * i as f32), ms(t, 10 * i));
        }
        assert!(matches!(f.lift(ms(t, 105)), Lift::Glide(d) if d > 100.0 && d <= FURTHEST));
        assert_eq!(f.lift(ms(t, 400)), Lift::Nothing);
    }

    #[test]
    fn nothing_is_lost_when_reports_come_together() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Page, (0.0, 100.0), t);
        f.moved((0.0, 80.0), ms(t, 10));
        assert_eq!(f.moved((0.0, 70.0), ms(t, 10)), Step::Nothing);
        assert_eq!(f.moved((0.0, 60.0), ms(t, 20)), Step::Scroll(20.0));
    }

    #[test]
    fn only_a_push_away_from_the_edge_calls_the_bar() {
        let t = Instant::now();
        for (up, to, step) in [
            (true, (4.0, -14.0), Step::Call),
            (false, (4.0, 14.0), Step::Call),
            (true, (4.0, 14.0), Step::Nothing),
            (false, (4.0, -14.0), Step::Nothing),
            (true, (20.0, -8.0), Step::Nothing),
        ] {
            let mut f = Finger::down(Under::Edge { up }, (0.0, 0.0), t);
            assert_eq!(f.moved((0.0, 0.0), ms(t, 5)), Step::Nothing);
            assert_eq!(f.moved(to, ms(t, 10)), step);
            // Once is enough, and lifting it clicks nothing.
            assert_eq!(f.moved((to.0, to.1 * 4.0), ms(t, 20)), Step::Nothing);
            assert_eq!(f.lift(ms(t, 30)), Lift::Nothing);
        }
        // The pill can be out there alone, and is still tapped.
        assert_eq!(Finger::down(Under::Edge { up: true }, (0.0, 0.0), t).lift(ms(t, 50)), Lift::Tap);
    }

    #[test]
    fn the_bar_is_pushed_back_and_the_side_is_pulled_in() {
        let t = Instant::now();
        for (under, to, step, lift) in [
            (Under::Bar { up: true }, (3.0, 14.0), Step::Away, Lift::Nothing),
            (Under::Bar { up: false }, (3.0, -14.0), Step::Away, Lift::Nothing),
            (Under::Bar { up: false }, (3.0, 14.0), Step::Nothing, Lift::Nothing),
            (Under::Side, (-14.0, 3.0), Step::Nothing, Lift::Side),
            (Under::Side, (14.0, 3.0), Step::Nothing, Lift::Nothing),
            (Under::Side, (-3.0, 14.0), Step::Nothing, Lift::Nothing),
        ] {
            let mut f = Finger::down(under, (0.0, 0.0), t);
            assert_eq!(f.moved(to, ms(t, 10)), step, "{under:?} {to:?}");
            assert_eq!(f.moved((to.0 * 4.0, to.1 * 4.0), ms(t, 20)), Step::Nothing);
            assert_eq!(f.lift(ms(t, 30)), lift);
        }
    }

    #[test]
    fn neither_a_swipe_over_the_bar_nor_a_finger_that_opened_a_menu_does_anything() {
        let t = Instant::now();
        let mut f = Finger::down(Under::Bar { up: true }, (0.0, 0.0), t);
        assert_eq!(f.moved((3.0, -40.0), ms(t, 20)), Step::Nothing);
        assert_eq!(f.lift(ms(t, 30)), Lift::Nothing);
        let mut f = Finger::down(Under::Page, (0.0, 0.0), t);
        f.spend();
        assert_eq!(f.moved((0.0, 90.0), ms(t, 600)), Step::Nothing);
        assert_eq!(f.lift(ms(t, 700)), Lift::Nothing);
    }
}
