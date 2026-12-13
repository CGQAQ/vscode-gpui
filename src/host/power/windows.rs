//! Win32 power queries and thread-scoped sleep inhibition. All calls run
//! on the same worker for the lifetime of this extension host.
use super::{Mode, Platform, Sender, Status, event};
use std::{
    collections::HashMap,
    ffi::c_void,
    ptr,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

type Handle = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct PowerStatus {
    ac_line: u8,
    battery_flag: u8,
    percent: u8,
    system_status: u8,
    life: u32,
    full_life: u32,
}

#[repr(C)]
struct LastInput {
    size: u32,
    tick: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CpuPower {
    index: u32,
    max_mhz: u32,
    current_mhz: u32,
    limit_mhz: u32,
    max_idle: u32,
    current_idle: u32,
}

#[repr(C)]
struct Subscription {
    callback: unsafe extern "system" fn(Handle, u32, Handle) -> u32,
    context: Handle,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemPowerStatus(status: *mut PowerStatus) -> i32;
    fn GetTickCount() -> u32;
    fn GetActiveProcessorCount(group: u16) -> u32;
    fn SetThreadExecutionState(flags: u32) -> u32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetLastInputInfo(info: *mut LastInput) -> i32;
}
#[link(name = "powrprof")]
unsafe extern "system" {
    fn CallNtPowerInformation(
        level: u32,
        input: Handle,
        length: u32,
        output: Handle,
        size: u32,
    ) -> i32;
    fn PowerRegisterSuspendResumeNotification(
        flags: u32,
        recipient: *const Subscription,
        registration: *mut Handle,
    ) -> u32;
    fn PowerUnregisterSuspendResumeNotification(registration: Handle) -> u32;
}
#[link(name = "wtsapi32")]
unsafe extern "system" {
    fn WTSQuerySessionInformationW(
        server: Handle,
        session: u32,
        info: u32,
        data: *mut Handle,
        size: *mut u32,
    ) -> i32;
    fn WTSFreeMemory(data: Handle);
}

fn locked() -> Option<bool> {
    // WTSINFOEXW starts with a DWORD and an 8-byte-aligned union. We only
    // need the first three fields of its level-1 record, not user details.
    #[repr(C)]
    struct Prefix {
        level: u32,
        alignment: u32,
        session: u32,
        state: i32,
        flags: i32,
    }
    let mut data = ptr::null_mut();
    let mut size = 0;
    // SAFETY: Request WTSSessionInfoEx for this session. Read only the
    // validated prefix of the WTS-allocated buffer and free it once.
    unsafe {
        if WTSQuerySessionInformationW(ptr::null_mut(), u32::MAX, 25, &mut data, &mut size) == 0
            || data.is_null()
        {
            return None;
        }
        let value = if size as usize >= size_of::<Prefix>() {
            let info = &*data.cast::<Prefix>();
            match (info.level, info.flags) {
                (1, 0) => Some(true),
                (1, 1) => Some(false),
                _ => None,
            }
        } else {
            None
        };
        WTSFreeMemory(data);
        value
    }
}

fn speed() -> Option<u8> {
    // SAFETY: Allocate one PROCESSOR_POWER_INFORMATION per logical CPU.
    // This reads the advertised limit, never the momentary clock rate.
    unsafe {
        let count = GetActiveProcessorCount(u16::MAX) as usize;
        if !(1..=65536).contains(&count) {
            return None;
        }
        let mut cpus = vec![CpuPower::default(); count];
        let size = size_of_val(cpus.as_slice()) as u32;
        if CallNtPowerInformation(11, ptr::null_mut(), 0, cpus.as_mut_ptr().cast(), size) != 0 {
            return None;
        }
        cpus.iter()
            .filter(|cpu| cpu.max_mhz > 0 && cpu.limit_mhz > 0)
            .map(|cpu| ((cpu.limit_mhz as u64 * 100 / cpu.max_mhz as u64).min(100)) as u8)
            .min()
    }
}

struct Listener {
    sender: Sender,
    suspended: Option<bool>,
}

// Win32 can call us from another thread. Pass a non-reused integer key,
// never a pointer into a worker that could already have been dropped.
static NEXT: AtomicUsize = AtomicUsize::new(1);
static LISTENERS: LazyLock<Mutex<HashMap<usize, Listener>>> = LazyLock::new(Mutex::default);

unsafe extern "system" fn notify(context: Handle, kind: u32, _: Handle) -> u32 {
    let suspended = match kind {
        4 => true,       // PBT_APMSUSPEND
        7 | 18 => false, // PBT_APMRESUMESUSPEND and PBT_APMRESUMEAUTOMATIC
        _ => return 0,
    };
    let sender = {
        let Ok(mut listeners) = LISTENERS.lock() else {
            return 0;
        };
        let Some(entry) = listeners.get_mut(&(context as usize)) else {
            return 0;
        };
        if entry.suspended.replace(suspended) == Some(suspended) {
            return 0;
        }
        entry.sender.clone()
    };
    let _ = sender.send(event(if suspended { "suspend" } else { "resume" }, ()));
    0
}

pub(super) struct Native {
    id: usize,
    registration: Handle,
}

impl Native {
    pub(super) fn new(sender: Sender) -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        LISTENERS.lock().unwrap().insert(
            id,
            Listener {
                sender,
                suspended: None,
            },
        );
        let params = Subscription {
            callback: notify,
            context: id as Handle,
        };
        let mut registration = ptr::null_mut();
        // SAFETY: DEVICE_NOTIFY_CALLBACK uses the above ABI and copies the
        // subscription. The callback only looks up registered IDs.
        if unsafe { PowerRegisterSuspendResumeNotification(2, &params, &mut registration) } != 0 {
            registration = ptr::null_mut();
        }
        Self { id, registration }
    }
}

impl Platform for Native {
    fn sample(&self) -> Status {
        let mut raw = PowerStatus::default();
        // SAFETY: raw is a writable SYSTEM_POWER_STATUS.
        let battery = match unsafe { GetSystemPowerStatus(&mut raw) } {
            0 => None,
            _ if raw.ac_line <= 1 => Some(raw.ac_line == 0),
            _ => None,
        };
        Status {
            battery,
            speed: speed(),
            locked: locked(),
            thermal: None,
        }
    }
    fn idle(&self) -> Option<u32> {
        let mut last = LastInput {
            size: size_of::<LastInput>() as u32,
            tick: 0,
        };
        // SAFETY: LASTINPUTINFO includes the required size field. Its tick
        // count uses the same wrapping 32-bit clock as GetTickCount.
        unsafe {
            (GetLastInputInfo(&mut last) != 0)
                .then(|| GetTickCount().wrapping_sub(last.tick) / 1000)
        }
    }
    fn block(&mut self, level: Option<Mode>) -> bool {
        const CONTINUOUS: u32 = 0x80000000;
        const SYSTEM_REQUIRED: u32 = 1;
        const DISPLAY_REQUIRED: u32 = 2;
        let flags = match level {
            None => 0,
            Some(Mode::PreventAppSuspension) => SYSTEM_REQUIRED,
            Some(Mode::PreventDisplaySleep) => SYSTEM_REQUIRED | DISPLAY_REQUIRED,
        };
        // SAFETY: Only this worker's execution state is changed. The OS also
        // releases its request when the thread ends, even after a panic.
        unsafe { SetThreadExecutionState(CONTINUOUS | flags) != 0 }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        LISTENERS.lock().unwrap().remove(&self.id);
        if !self.registration.is_null() {
            // SAFETY: Only registrations successfully created by this worker.
            unsafe { PowerUnregisterSuspendResumeNotification(self.registration) };
        }
    }
}
