use super::{Mode, Platform, Sender, Status, event};
use objc2::{
    AnyThread, DefinedClass, class, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
    sel,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSObject, NSProcessInfo, NSProcessInfoThermalState,
    NSString,
};
use std::{ffi::c_void, ptr};

type CF = *const c_void;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    fn CGSessionCopyCurrentDictionary() -> CF;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: CF);
    fn CFDictionaryGetValue(dict: CF, key: CF) -> CF;
    fn CFGetTypeID(value: CF) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(number: CF, kind: isize, value: *mut i32) -> u8;
    fn CFEqual(a: CF, b: CF) -> u8;
    static kCFBooleanTrue: CF;
}
#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> CF;
    fn IOPSGetProvidingPowerSourceType(info: CF) -> CF;
    fn IOPMCopyCPUPowerStatus(dict: *mut CF) -> i32;
    fn IOPMAssertionCreateWithName(kind: CF, level: u32, name: CF, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSWorkspaceWillSleepNotification: &'static NSString;
    static NSWorkspaceDidWakeNotification: &'static NSString;
    static NSWorkspaceWillPowerOffNotification: &'static NSString;
}

fn string(value: &NSString) -> CF {
    ptr::from_ref(value).cast()
}

fn idle() -> Option<u32> {
    // Combined session, kCGAnyInputEventType. No individual input is read.
    let elapsed = unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) };
    (elapsed.is_finite() && elapsed >= 0.0).then_some(elapsed as u32)
}

fn status() -> Status {
    // SAFETY: Each non-null Copy result is released once. Get results are
    // borrowed only while the owning object is alive. NSString is toll-free
    // bridged to CFString. No Mach ports or input hooks are required.
    autoreleasepool(|_| unsafe {
        let mut result = Status::default();
        let session = CGSessionCopyCurrentDictionary();
        if !session.is_null() {
            let key = NSString::from_str("CGSSessionScreenIsLocked");
            let lock = CFDictionaryGetValue(session, string(&key));
            result.locked = Some(!lock.is_null() && CFEqual(lock, kCFBooleanTrue) != 0);
            CFRelease(session);
        }
        let info = IOPSCopyPowerSourcesInfo();
        if !info.is_null() {
            let source = IOPSGetProvidingPowerSourceType(info);
            if !source.is_null() {
                result.battery =
                    Some(CFEqual(source, string(&NSString::from_str("Battery Power"))) != 0);
            }
            CFRelease(info);
        }
        let mut dict = ptr::null();
        if IOPMCopyCPUPowerStatus(&mut dict) == 0 && !dict.is_null() {
            let key = NSString::from_str("CPU_Speed_Limit");
            let speed = CFDictionaryGetValue(dict, string(&key));
            let mut limit = 0;
            if !speed.is_null()
                && CFGetTypeID(speed) == CFNumberGetTypeID()
                && CFNumberGetValue(speed, 3, &mut limit) != 0
                && (0..=100).contains(&limit)
            {
                result.speed = Some(limit as u8);
            }
            CFRelease(dict);
        }
        use NSProcessInfoThermalState as Thermal;
        result.thermal = match NSProcessInfo::processInfo().thermalState() {
            Thermal::Nominal => Some("nominal"),
            Thermal::Fair => Some("fair"),
            Thermal::Serious => Some("serious"),
            Thermal::Critical => Some("critical"),
            _ => None,
        };
        result
    })
}

define_class!(
    // SAFETY: NSObject has no subclass requirements. These observers only
    // enqueue messages and their state is safe on any posting thread.
    #[unsafe(super = NSObject)]
    #[ivars = Sender]
    #[name = "CodeGPUIWorkspacePowerObserver"]
    struct Observer;
    impl Observer {
        #[unsafe(method(willSleep:))]
        fn sleep(&self, _: &NSNotification) { let _ = self.ivars().send(event("suspend", ())); }
        #[unsafe(method(didWake:))]
        fn wake(&self, _: &NSNotification) { let _ = self.ivars().send(event("resume", ())); }
        #[unsafe(method(willPowerOff:))]
        fn shutdown(&self, _: &NSNotification) { let _ = self.ivars().send(event("shutdown", ())); }
    }
);

pub(super) struct Native {
    observer: Retained<Observer>,
    center: Retained<NSNotificationCenter>,
    assertion: Option<u32>,
}

impl Native {
    pub(super) fn new(sender: Sender) -> Self {
        // SAFETY: The NSWorkspace notification center uses NSObject's
        // selector observer convention. Keep both objects until unregistered.
        autoreleasepool(|_| unsafe {
            let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
            let center: Retained<NSNotificationCenter> = msg_send![&workspace, notificationCenter];
            let this = Observer::alloc().set_ivars(sender);
            let observer: Retained<Observer> = msg_send![super(this), init];
            for (name, action) in [
                (NSWorkspaceWillSleepNotification, sel!(willSleep:)),
                (NSWorkspaceDidWakeNotification, sel!(didWake:)),
                (NSWorkspaceWillPowerOffNotification, sel!(willPowerOff:)),
            ] {
                center.addObserver_selector_name_object(&observer, action, Some(name), None);
            }
            Self {
                observer,
                center,
                assertion: None,
            }
        })
    }
}

impl Platform for Native {
    fn sample(&self) -> Status {
        status()
    }
    fn idle(&self) -> Option<u32> {
        idle()
    }
    fn block(&mut self, level: Option<Mode>) -> bool {
        // Acquire the new assertion first. This keeps the old one effective
        // on failure, and never inhibits lid-close or explicit system sleep.
        let mut next = None;
        if let Some(mode) = level {
            let kind = NSString::from_str(match mode {
                Mode::PreventAppSuspension => "PreventUserIdleSystemSleep",
                Mode::PreventDisplaySleep => "PreventUserIdleDisplaySleep",
            });
            let reason = NSString::from_str("Code GPUI extension activity");
            let mut id = 0;
            // SAFETY: Inputs live through the call and id is a valid out pointer.
            if unsafe { IOPMAssertionCreateWithName(string(&kind), 255, string(&reason), &mut id) }
                != 0
            {
                return false;
            }
            next = Some(id);
        }
        if let Some(old) = self.assertion
            && unsafe { IOPMAssertionRelease(old) } != 0
        {
            if let Some(id) = next {
                unsafe { IOPMAssertionRelease(id) };
            }
            return false;
        }
        self.assertion = next;
        true
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        // SAFETY: This is the same observer registered during construction.
        unsafe { self.center.removeObserver(&self.observer) };
        if let Some(id) = self.assertion.take() {
            unsafe { IOPMAssertionRelease(id) };
        }
    }
}

#[test]
fn read_only_status() {
    let value = status();
    assert!(value.speed.is_none_or(|speed| speed <= 100));
    assert!(value.thermal.is_some());
    assert!(idle().is_some());
}
