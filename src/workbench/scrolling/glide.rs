//! Editors that go on for a moment after fingers leave a trackpad. Some
//! systems do this by themselves, and Linux doesn't.
use super::*;

/// Less than this between two events, and the fingers still move.
const PAUSE: Duration = Duration::from_millis(30);
const FRAME: f32 = 1. / 60.;

struct Glide {
    event: ScrollEvent,
    /// Pixels in a frame.
    speed: Point<f32>,
    last: Instant,
    /// Whether the fingers are gone.
    free: bool,
}

#[derive(Default)]
pub(super) struct Store {
    glide: RefCell<Option<Glide>>,
    /// Whether the next frame already goes on with it.
    waits: Cell<bool>,
}

/// How far it goes in some frames, and how fast it is then.
fn advance(speed: Point<f32>, frames: f32) -> (Point<f32>, Point<f32>) {
    let left = 0.9_f32.powf(frames);
    // The same as step by step, also when a frame takes longer.
    let way = (1. - left) / (1. - 0.9);
    (speed * way, speed * left)
}

impl Motion {
    pub(super) fn stop_glide(&self) {
        self.0.glide.glide.take();
    }

    /// Remember the speed. It counts as soon as no more events come.
    pub(super) fn glide(&self, event: &ScrollEvent, w: &Window) {
        let ScrollDelta::Pixels(delta) = event.delta else {
            return;
        };
        self.0.glide.glide.replace(Some(Glide {
            event: event.clone(),
            speed: point(delta.x.into(), delta.y.into()),
            last: Instant::now(),
            free: false,
        }));
        self.await_glide(w);
    }

    fn await_glide(&self, w: &Window) {
        if !self.0.glide.waits.replace(true) {
            let motion = self.clone();
            w.on_next_frame(move |w, cx| motion.go_on(w, cx));
        }
    }

    fn go_on(&self, w: &mut Window, cx: &mut App) {
        let store = &self.0.glide;
        store.waits.set(false);
        let Some(mut glide) = store.glide.take() else {
            return;
        };
        let elapsed = glide.last.elapsed();
        if !glide.free && elapsed < PAUSE {
            store.glide.replace(Some(glide));
            return self.await_glide(w);
        }
        // A window that was busy doesn't jump.
        let frames = match glide.free {
            true => (elapsed.as_secs_f32() / FRAME).min(6.),
            false => 1.,
        };
        let (way, speed) = advance(glide.speed, frames);
        let mut event = glide.event.clone();
        event.delta = ScrollDelta::Pixels(point(px(way.x), px(way.y)));
        event.touch_phase = gpui::TouchPhase::Moved;
        (glide.speed, glide.last, glide.free) = (speed, Instant::now(), true);
        if speed.x.abs().max(speed.y.abs()) >= 0.5 {
            store.glide.replace(Some(glide));
            self.await_glide(w);
        }
        self.replay(event, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gets_slower_and_goes_the_same_way_at_any_rate() {
        let start = point(0., 10.);
        let (one, speed) = advance(start, 1.);
        let (two, speed) = {
            let (way, speed) = advance(speed, 1.);
            (one + way, speed)
        };
        let (both, last) = advance(start, 2.);
        assert!((one.y - 10.).abs() < 0.01 && (two.y - 19.).abs() < 0.01);
        assert!((both.y - two.y).abs() < 0.01 && (last.y - speed.y).abs() < 0.01);
        assert!((advance(start, 1000.).0.y - 100.).abs() < 0.1);
        assert_eq!(both.x, 0.);
    }
}
