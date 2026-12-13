//! A worker belongs to exactly one extension host. Keep native queries and
//! assertions off GPUI, including cleanup if the host exits without disposing.
use super::queue::Sender;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Native;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    request_id: Option<u64>,
    #[serde(flatten)]
    operation: Operation,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Operation {
    Watch,
    IdleState { threshold: u32 },
    IdleTime,
    Thermal,
    Battery,
    Start { id: u32, mode: Mode },
    Stop { id: u32 },
    IsStarted { id: u32 },
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
enum Mode {
    PreventAppSuspension,
    PreventDisplaySleep,
}

#[derive(Clone, Copy, Default)]
struct Status {
    locked: Option<bool>,
    battery: Option<bool>,
    thermal: Option<&'static str>,
    speed: Option<u8>,
}

trait Platform {
    fn sample(&self) -> Status;
    fn idle(&self) -> Option<u32>;
    fn block(&mut self, level: Option<Mode>) -> bool;
}

#[cfg(not(any(windows, target_os = "macos")))]
struct Native;
#[cfg(not(any(windows, target_os = "macos")))]
impl Native {
    fn new(_: Sender) -> Self {
        Self
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
impl Platform for Native {
    fn sample(&self) -> Status {
        Status::default()
    }
    fn idle(&self) -> Option<u32> {
        None
    }
    fn block(&mut self, _: Option<Mode>) -> bool {
        false
    }
}

fn event(name: &str, value: impl serde::Serialize) -> Value {
    json!({"type":"power","event":name,"value":value})
}

struct Monitor<P: Platform> {
    platform: P,
    previous: Status,
    blockers: HashMap<u32, Mode>,
    level: Option<Mode>,
}

impl<P: Platform> Monitor<P> {
    fn new(platform: P) -> Self {
        Self {
            previous: platform.sample(),
            platform,
            blockers: HashMap::new(),
            level: None,
        }
    }

    fn sync(&mut self) -> bool {
        let level = self.blockers.values().copied().max();
        if level == self.level {
            return true;
        }
        if !self.platform.block(level) {
            return false;
        }
        self.level = level;
        true
    }

    fn handle(&mut self, operation: Operation) -> Value {
        match operation {
            Operation::Watch => Value::Null,
            Operation::IdleState { threshold } => {
                let state = if self.platform.sample().locked == Some(true) {
                    "locked"
                } else {
                    match self.platform.idle() {
                        Some(seconds) if seconds >= threshold => "idle",
                        Some(_) => "active",
                        None => "unknown",
                    }
                };
                json!(state)
            }
            Operation::IdleTime => json!(self.platform.idle().unwrap_or_default()),
            Operation::Thermal => json!(self.platform.sample().thermal.unwrap_or("unknown")),
            Operation::Battery => json!(self.platform.sample().battery.unwrap_or(false)),
            Operation::Start { id, mode } => {
                if self.blockers.len() >= 128 || self.blockers.contains_key(&id) {
                    return Value::Bool(false);
                }
                self.blockers.insert(id, mode);
                let ok = self.sync();
                if !ok {
                    self.blockers.remove(&id);
                }
                Value::Bool(ok)
            }
            Operation::Stop { id } => {
                Value::Bool(self.blockers.remove(&id).is_some() && self.sync())
            }
            Operation::IsStarted { id } => Value::Bool(self.blockers.contains_key(&id)),
        }
    }

    fn poll(&mut self, mut emit: impl FnMut(Value)) {
        // Retry a failed downgrade rather than leaving the stronger assertion.
        self.sync();
        let current = self.platform.sample();
        let old = &mut self.previous;
        // Missing measurements (e.g. while waking) are not transitions.
        fn changed<T: Copy + Eq>(old: &mut Option<T>, new: Option<T>) -> Option<T> {
            let value = new?;
            (old.replace(value)? != value).then_some(value)
        }
        if let Some(v) = changed(&mut old.battery, current.battery) {
            emit(event("battery", v));
        }
        if let Some(v) = changed(&mut old.thermal, current.thermal) {
            emit(event("thermal", v));
        }
        if let Some(v) = changed(&mut old.speed, current.speed) {
            emit(event("speed", v));
        }
        if let Some(v) = changed(&mut old.locked, current.locked) {
            emit(event(if v { "lock" } else { "unlock" }, ()));
        }
    }
}

impl<P: Platform> Drop for Monitor<P> {
    fn drop(&mut self) {
        if self.level.is_some() {
            self.platform.block(None);
        }
    }
}

#[derive(Default)]
pub struct Service {
    worker: Option<mpsc::SyncSender<Request>>,
    cancelled: Arc<AtomicBool>,
}

impl Service {
    pub fn submit(&mut self, request: Request, sender: &Sender) {
        if self.worker.is_none() {
            let (tx, rx) = mpsc::sync_channel(256);
            let cancelled = Arc::new(AtomicBool::new(false));
            self.cancelled = cancelled.clone();
            let output = sender.clone();
            if thread::Builder::new()
                .name("extension-power".into())
                .spawn(move || run(rx, output, cancelled))
                .is_ok()
            {
                self.worker = Some(tx);
            }
        }
        let id = request.request_id;
        let stopping = matches!(request.operation, Operation::Stop { .. });
        if let Some(worker) = &self.worker
            && worker.try_send(request).is_ok()
        {
            return;
        }
        // A stop must never be lost under backpressure. Dropping this worker
        // releases its entire assertion set without waiting for queued starts.
        if stopping {
            self.cancelled.store(true, Ordering::Release);
            self.worker.take();
        }
        if let Some(id) = id {
            let _ = sender.send(json!({"type":"result","requestId":id,"ok":false}));
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        // Dropping worker disconnects the channel and wakes recv_timeout.
    }
}

fn run(rx: mpsc::Receiver<Request>, output: Sender, cancelled: Arc<AtomicBool>) {
    let mut monitor = Monitor::new(Native::new(output.clone()));
    let period = Duration::from_secs(2);
    let mut next = Instant::now() + period;
    while !cancelled.load(Ordering::Acquire) {
        if Instant::now() >= next {
            monitor.poll(|value| {
                let _ = output.send(value);
            });
            next = Instant::now() + period;
        }
        match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(request) => {
                if cancelled.load(Ordering::Acquire) {
                    break;
                }
                let value = monitor.handle(request.operation);
                if let Some(id) = request.request_id
                    && output
                        .send(json!({"type":"result","requestId":id,"ok":true,"value":value}))
                        .is_err()
                {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests;
