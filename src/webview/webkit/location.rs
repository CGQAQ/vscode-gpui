//! Where this computer is, for the sites that may know it. WebKit asks nobody on
//! macOS, so a script of ours asks here, and Core Location finds the place.
use super::*;
use objc2::{
    DefinedClass, MainThreadOnly, class, define_class,
    encode::{Encode, Encoding},
    msg_send,
    runtime::{AnyObject, NSObject, NSObjectProtocol},
};
use objc2_foundation::{NSArray, NSError};
use serde_json::{Value, json};
use std::cell::RefCell;

#[link(name = "CoreLocation", kind = "framework")]
unsafe extern "C" {}

/// The numbers that pages know for a place that is not there.
const DENIED: u8 = 1;
const UNKNOWN: u8 = 2;
/// The numbers of Core Location for what the user decided in the settings.
const RESTRICTED: i32 = 1;
const REFUSED: i32 = 2;
/// The same in an error.
const ERROR_DENIED: isize = 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct Coordinate {
    latitude: f64,
    longitude: f64,
}

// SAFETY: It has the same parts as the type of the system, in the same order.
unsafe impl Encode for Coordinate {
    const ENCODING: Encoding =
        Encoding::Struct("CLLocationCoordinate2D", &[f64::ENCODING, f64::ENCODING]);
}

type Answer = Box<dyn FnOnce(Value)>;

/// A script that waits for a place.
struct Wait {
    key: String,
    /// It knows those until this time, in milliseconds since 1970.
    after: f64,
    answer: Answer,
}

#[derive(Default)]
pub struct State {
    waits: RefCell<Vec<Wait>>,
    manager: RefCell<Option<Retained<AnyObject>>>,
}

/// What a page gets for a place, and when the computer was there.
fn read(place: &AnyObject) -> (f64, Value) {
    // SAFETY: Places have all of these, which take nothing.
    unsafe {
        let at: Coordinate = msg_send![place, coordinate];
        let number = |value: f64, known: bool| known.then_some(value);
        let exact: f64 = msg_send![place, horizontalAccuracy];
        let height: f64 = msg_send![place, altitude];
        let height_exact: f64 = msg_send![place, verticalAccuracy];
        let (course, speed): (f64, f64) = (msg_send![place, course], msg_send![place, speed]);
        let time: Retained<NSDate> = msg_send![place, timestamp];
        let time = (time.timeIntervalSince1970() * 1000.).floor();
        let coords = json!({
            "latitude": at.latitude, "longitude": at.longitude, "accuracy": exact.max(0.),
            "altitude": number(height, height_exact > 0.),
            "altitudeAccuracy": number(height_exact, height_exact > 0.),
            "heading": number(course, course >= 0.), "speed": number(speed, speed >= 0.),
        });
        (time, json!({"coords": coords, "timestamp": time}))
    }
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CodeGpuiTabLocation"]
    #[ivars = State]
    pub struct Finder;

    unsafe impl NSObjectProtocol for Finder {}

    impl Finder {
        #[unsafe(method(locationManager:didUpdateLocations:))]
        fn finds(&self, _: &AnyObject, places: &NSArray<AnyObject>) {
            let Some(place) = places.lastObject() else {
                return;
            };
            let (time, found) = read(&place);
            for wait in self.take(|wait| wait.after < time) {
                (wait.answer)(found.clone());
            }
        }

        #[unsafe(method(locationManager:didFailWithError:))]
        fn fails(&self, _: &AnyObject, error: &NSError) {
            match error.code() {
                ERROR_DENIED => self.refuse(),
                _ => self.end(UNKNOWN, "Position unavailable"),
            }
        }

        #[unsafe(method(locationManagerDidChangeAuthorization:))]
        fn is_decided(&self, manager: &AnyObject) {
            // SAFETY: The method takes nothing and gives a number.
            let state: i32 = unsafe { msg_send![manager, authorizationStatus] };
            if matches!(state, RESTRICTED | REFUSED) {
                self.refuse();
            }
        }
    }
);

impl Finder {
    pub fn new(main: MainThreadMarker) -> Retained<Self> {
        let finder = Self::alloc(main).set_ivars(State::default());
        // SAFETY: `init` of NSObject takes nothing.
        unsafe { msg_send![super(finder), init] }
    }

    /// Tell a place that is newer than `after`, or why there is none.
    pub fn find(&self, key: String, after: f64, answer: impl FnOnce(Value) + 'static) {
        self.forget(|known| known == key);
        let answer = Box::new(answer);
        self.ivars()
            .waits
            .borrow_mut()
            .push(Wait { key, after, answer });
        let mut manager = self.ivars().manager.borrow_mut();
        let manager = manager.get_or_insert_with(|| {
            // SAFETY: This is the UI thread, which runs the events of the
            // manager. It does not keep the delegate, and `end_all` ends that.
            unsafe {
                let manager: Retained<AnyObject> = msg_send![class!(CLLocationManager), new];
                let _: () = msg_send![&manager, setDelegate: self];
                manager
            }
        });
        // SAFETY: Both methods take nothing. The first one asks only once.
        unsafe {
            let _: () = msg_send![&**manager, requestWhenInUseAuthorization];
            let _: () = msg_send![&**manager, startUpdatingLocation];
        }
    }

    /// Whoever asked is no longer there.
    pub fn forget(&self, gone: impl Fn(&str) -> bool) {
        for wait in self.take(|wait| gone(&wait.key)) {
            (wait.answer)(Value::Null);
        }
    }

    /// Take some that wait. The search ends with the last one.
    fn take(&self, wanted: impl Fn(&Wait) -> bool) -> Vec<Wait> {
        let mut waits = self.ivars().waits.borrow_mut();
        let (taken, rest) = waits.drain(..).partition(wanted);
        *waits = rest;
        if waits.is_empty()
            && let Some(manager) = &*self.ivars().manager.borrow()
        {
            // SAFETY: The method takes nothing.
            let _: () = unsafe { msg_send![&**manager, stopUpdatingLocation] };
        }
        taken
    }

    fn end(&self, code: u8, message: &str) {
        for wait in self.take(|_| true) {
            (wait.answer)(json!({"code": code, "message": message}));
        }
    }

    fn refuse(&self) {
        self.end(DENIED, "macOS does not tell the location to Code GPUI");
    }

    /// The tab closes.
    pub fn end_all(&self) {
        self.forget(|_| true);
        if let Some(manager) = self.ivars().manager.take() {
            let nobody: *const AnyObject = std::ptr::null();
            // SAFETY: Nobody has to hear of places from now on.
            let _: () = unsafe { msg_send![&manager, setDelegate: nobody] };
        }
    }
}
