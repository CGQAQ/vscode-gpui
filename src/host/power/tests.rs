use super::Mode::{PreventAppSuspension as App, PreventDisplaySleep as Display};
use super::*;
use std::sync::Mutex;

#[derive(Default)]
struct Fake {
    status: Status,
    idle: Option<u32>,
    attempts: Arc<Mutex<Vec<Option<Mode>>>>,
    fail: bool,
}

impl Platform for Fake {
    fn sample(&self) -> Status {
        self.status
    }
    fn idle(&self) -> Option<u32> {
        self.idle
    }
    fn block(&mut self, level: Option<Mode>) -> bool {
        self.attempts.lock().unwrap().push(level);
        !self.fail
    }
}

#[test]
fn blocker_precedence_release_and_shutdown() {
    let mut monitor = Monitor::new(Fake::default());
    let attempts = monitor.platform.attempts.clone();
    for (id, mode) in [(1, App), (2, App), (3, Display), (4, Display)] {
        assert_eq!(monitor.handle(Operation::Start { id, mode }), true);
        assert_eq!(monitor.handle(Operation::IsStarted { id }), true);
    }
    assert_eq!(
        monitor.handle(Operation::Start {
            id: 1,
            mode: Display
        }),
        false
    );
    for id in [2, 3, 4] {
        assert_eq!(monitor.handle(Operation::Stop { id }), true);
        assert_eq!(monitor.handle(Operation::Stop { id }), false);
        assert_eq!(monitor.handle(Operation::IsStarted { id }), false);
    }
    // Losing the extension host releases even an undisposed blocker.
    drop(monitor);
    assert_eq!(
        *attempts.lock().unwrap(),
        [Some(App), Some(Display), Some(App), None]
    );
}

#[test]
fn failed_assertions_do_not_acquire_handles_and_failed_stops_are_retried() {
    let mut monitor = Monitor::new(Fake::default());
    monitor.handle(Operation::Start { id: 1, mode: App });
    monitor.platform.fail = true;
    assert_eq!(
        monitor.handle(Operation::Start {
            id: 2,
            mode: Display
        }),
        false
    );
    assert_eq!(monitor.handle(Operation::IsStarted { id: 2 }), false);
    assert_eq!(monitor.level, Some(App));
    assert_eq!(monitor.handle(Operation::Stop { id: 1 }), false);
    monitor.platform.fail = false;
    monitor.poll(|_| panic!("unexpected state change"));
    assert_eq!(monitor.level, None);
}

#[test]
fn idle_threshold_and_lock_override_are_distinct_from_unknown_status() {
    let mut monitor = Monitor::new(Fake::default());
    let state =
        |monitor: &mut Monitor<Fake>| monitor.handle(Operation::IdleState { threshold: 10 });
    assert_eq!(state(&mut monitor), "unknown");
    assert_eq!(monitor.handle(Operation::Thermal), "unknown");
    monitor.platform.idle = Some(10);
    assert_eq!(state(&mut monitor), "idle");
    assert_eq!(monitor.handle(Operation::IdleTime), 10);
    monitor.platform.idle = Some(0);
    assert_eq!(state(&mut monitor), "active");
    monitor.platform.status.locked = Some(true);
    assert_eq!(state(&mut monitor), "locked");
}

#[test]
fn changes_skip_initial_unknown_and_repeated_samples() {
    let mut monitor = Monitor::new(Fake::default());
    let mut events = vec![];
    let initial = Status {
        locked: Some(false),
        battery: Some(true),
        speed: Some(100),
        thermal: Some("nominal"),
    };
    let changed = Status {
        locked: Some(true),
        battery: Some(false),
        speed: Some(60),
        thermal: Some("fair"),
    };
    for status in [
        initial,
        initial,
        Status::default(),
        changed,
        changed,
        Status::default(),
        initial,
    ] {
        monitor.platform.status = status;
        monitor.poll(|event| events.push(event));
    }
    assert_eq!(
        events,
        [
            event("battery", false),
            event("thermal", "fair"),
            event("speed", 60),
            event("lock", ()),
            event("battery", true),
            event("thermal", "nominal"),
            event("speed", 100),
            event("unlock", ()),
        ]
    );
}

#[test]
fn typed_protocol_rejects_invalid_requests() {
    let request: Request = serde_json::from_value(json!({
        "type":"power","requestId":3,"op":"start","id":2,"mode":"prevent-display-sleep"
    }))
    .unwrap();
    assert_eq!(request.request_id, Some(3));
    assert!(matches!(
        request.operation,
        Operation::Start {
            id: 2,
            mode: Display
        }
    ));
    for bad in [
        json!({"op":"start","id":4,"mode":"invalid"}),
        json!({"op":"stop","id":-1}),
        json!({"op":"idleState","threshold":"text"}),
        json!({"op":"unknown"}),
    ] {
        assert!(serde_json::from_value::<Request>(bad).is_err());
    }
}

#[test]
fn dropping_service_cancels_a_queued_start_before_it_can_run() {
    let (tx, rx) = mpsc::sync_channel(1);
    let mut service = Service {
        worker: Some(tx),
        cancelled: Arc::default(),
    };
    let cancelled = service.cancelled.clone();
    let (sender, _) = super::super::queue::channel(|| unreachable!());
    service.submit(
        Request {
            request_id: Some(1),
            operation: Operation::Start {
                id: 1,
                mode: Display,
            },
        },
        &sender,
    );
    drop(service);
    assert!(cancelled.load(Ordering::Acquire));
    assert!(rx.try_recv().is_ok());
    assert!(matches!(
        rx.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
}

#[test]
fn queue_overflow_never_orphans_an_assertion() {
    let (tx, _rx) = mpsc::sync_channel(1);
    let mut service = Service {
        worker: Some(tx),
        cancelled: Arc::default(),
    };
    let (sender, _) = super::super::queue::channel(|| unreachable!());
    service.submit(
        Request {
            request_id: None,
            operation: Operation::Watch,
        },
        &sender,
    );
    service.submit(
        Request {
            request_id: None,
            operation: Operation::Stop { id: 3 },
        },
        &sender,
    );
    assert!(service.cancelled.load(Ordering::Acquire));
    assert!(service.worker.is_none());
}

#[test]
fn native_worker_replies_to_read_only_queries_and_releases_the_host_pipe() {
    struct Sink(mpsc::Sender<Value>);
    impl std::io::Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.send(serde_json::from_slice(bytes).unwrap()).unwrap();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut service = Service::default();
    let (sender, input) = super::super::queue::channel(|| unreachable!());
    let (tx, rx) = mpsc::channel();
    let writer = thread::spawn(move || input.write_to(Sink(tx)));
    for (id, op) in [
        "watch",
        "idleTime",
        "thermal",
        "battery",
        "idleState",
        "isStarted",
    ]
    .into_iter()
    .enumerate()
    {
        let request = serde_json::from_value(json!({
            "requestId":id, "op":op, "threshold":30, "id":1
        }))
        .unwrap();
        service.submit(request, &sender);
        let reply = loop {
            let value = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            if value["type"] == "result" {
                break value;
            }
        };
        assert_eq!(reply["requestId"], id);
        assert_eq!(reply["ok"], true);
        let value = &reply["value"];
        match op {
            "idleTime" => assert!(value.is_u64()),
            "thermal" | "idleState" => assert!(value.is_string()),
            "battery" => assert!(value.is_boolean()),
            "isStarted" => assert_eq!(value, false),
            _ => assert!(value.is_null()),
        }
    }
    drop(service);
    drop(sender);
    loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => panic!("native worker retained the host pipe"),
            Ok(_) => (),
        }
    }
    assert!(writer.join().unwrap().is_ok());
}
