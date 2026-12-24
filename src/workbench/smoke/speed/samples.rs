//! Where the thread of the window spends its time: another thread stops it a
//! thousand times each second and notes the calls it is in.
//! Needs a build with `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only`.
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

type Handle = *mut c_void;
const DEPTH: usize = 128;

#[repr(C, align(16))]
struct Registers([u8; 1232]);

impl Registers {
    fn read(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.0[at..at + 8].try_into().unwrap())
    }
    fn write(&mut self, at: usize, value: u64) {
        self.0[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }
}
const FLAGS: usize = 0x30;
const RSP: usize = 0x98;
const RIP: usize = 0xf8;

#[repr(C)]
#[derive(Default)]
struct Counters {
    size: u32,
    faults: u32,
    /// The last one is what belongs to this process alone.
    bytes: [usize; 9],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenThread(access: u32, inherit: i32, id: u32) -> Handle;
    fn GetCurrentThreadId() -> u32;
    fn GetCurrentThread() -> Handle;
    fn SuspendThread(thread: Handle) -> u32;
    fn ResumeThread(thread: Handle) -> u32;
    fn GetThreadContext(thread: Handle, context: *mut Registers) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn K32GetProcessMemoryInfo(process: Handle, counters: *mut Counters, size: u32) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn QueryThreadCycleTime(thread: Handle, cycles: *mut u64) -> i32;
    fn RtlLookupFunctionEntry(at: u64, base: *mut u64, history: *mut c_void) -> *mut c_void;
    fn RtlVirtualUnwind(
        kind: u32,
        base: u64,
        at: u64,
        entry: *mut c_void,
        context: *mut Registers,
        handler: *mut *mut c_void,
        frame: *mut u64,
        pointers: *mut c_void,
    ) -> *mut c_void;
}
#[link(name = "dbghelp")]
unsafe extern "system" {
    fn SymSetOptions(options: u32) -> u32;
    fn SymInitializeW(process: Handle, path: *const u16, all: i32) -> i32;
    fn SymFromAddr(process: Handle, at: u64, offset: *mut u64, symbol: *mut c_void) -> i32;
}

/// How much this thread has worked. Other programs don't count.
pub fn cycles() -> u64 {
    let mut cycles = 0;
    // SAFETY: The handle of the own thread is always valid.
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) };
    cycles
}

pub fn memory() -> usize {
    let mut counters = Counters::default();
    let size = size_of::<Counters>() as u32;
    counters.size = size;
    // SAFETY: The numbers have the layout of PROCESS_MEMORY_COUNTERS_EX.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    counters.bytes[8]
}

pub struct Samples {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Vec<Vec<u64>>>,
}

fn stack(thread: Handle, out: &mut [u64; DEPTH]) -> usize {
    let mut context = Registers([0; 1232]);
    // CONTEXT_AMD64 with control and integer registers.
    context.0[FLAGS..FLAGS + 4].copy_from_slice(&0x0010_0003u32.to_le_bytes());
    let mut count = 0;
    // SAFETY: The thread is stopped, so its stack does not change. Nothing here
    // allocates, because the thread may hold the lock of the heap.
    unsafe {
        if SuspendThread(thread) == u32::MAX {
            return 0;
        }
        if GetThreadContext(thread, &mut context) != 0 {
            while count < DEPTH {
                let at = context.read(RIP);
                if at == 0 {
                    break;
                }
                out[count] = at;
                count += 1;
                let mut base = 0;
                let entry = RtlLookupFunctionEntry(at, &mut base, std::ptr::null_mut());
                if entry.is_null() {
                    // A function that calls nothing only has its way back there.
                    let top = context.read(RSP);
                    if count > 1 || top == 0 {
                        break;
                    }
                    context.write(RIP, *(top as *const u64));
                    context.write(RSP, top + 8);
                    continue;
                }
                let (mut handler, mut frame) = (std::ptr::null_mut(), 0);
                RtlVirtualUnwind(
                    0,
                    base,
                    at,
                    entry,
                    &mut context,
                    &mut handler,
                    &mut frame,
                    std::ptr::null_mut(),
                );
            }
        }
        ResumeThread(thread);
    }
    count
}

impl Samples {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        // SAFETY: The numbers ask for stopping and reading the thread.
        let target = unsafe { OpenThread(0x0002 | 0x0008 | 0x0040, 0, GetCurrentThreadId()) };
        let target = target as usize;
        let thread = std::thread::spawn(move || {
            let target = target as Handle;
            let mut stacks = Vec::with_capacity(100_000);
            let mut frames = [0; DEPTH];
            while !done.load(Ordering::Relaxed) {
                let count = stack(target, &mut frames);
                stacks.push(frames[..count].to_vec());
                let start = std::time::Instant::now();
                while start.elapsed() < Duration::from_micros(500) {
                    std::hint::spin_loop();
                }
            }
            // SAFETY: This thread opened it.
            unsafe { CloseHandle(target) };
            stacks
        });
        Self { stop, thread }
    }

    /// Prints the functions that took most, themselves and with all they call.
    pub fn finish(self, title: &str, most: usize) {
        self.stop.store(true, Ordering::Relaxed);
        let stacks = self.thread.join().unwrap();
        let mut names = HashMap::new();
        let (mut own, mut all) = (HashMap::new(), HashMap::new());
        let mut count = 0;
        for stack in &stacks {
            let stack: Vec<_> = (stack.iter())
                .map(|at| names.entry(*at).or_insert_with(|| name(*at)).clone())
                .collect();
            // The thread waits for messages.
            if stack.first().is_some_and(|name| {
                name.contains("NtUserMsgWait")
                    || name.contains("NtUserGetMessage")
                    || name.contains("NtWaitFor")
                    || name.contains("NtUserPeekMessage")
            }) {
                continue;
            }
            count += 1;
            if let Some(name) = stack.first() {
                *own.entry(name.clone()).or_insert(0) += 1;
            }
            for name in stack.into_iter().collect::<HashSet<_>>() {
                *all.entry(name).or_insert(0) += 1;
            }
        }
        println!("== {title}: {count} of {} samples", stacks.len());
        let here = |(name, _): &(&String, &i32)| {
            name.contains("code_gpui::") && !name.contains("::smoke::")
        };
        let ours: HashMap<_, _> = (all.iter().filter(here))
            .map(|(name, n)| (name.clone(), *n))
            .collect();
        for (kind, map) in [("itself", own), ("in all", all), ("of this app", ours)] {
            let mut list: Vec<_> = map.into_iter().collect();
            list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            println!("-- {kind}");
            for (name, n) in list.into_iter().take(most) {
                println!("{:5.1}% {name}", n as f64 * 100. / count.max(1) as f64);
            }
        }
    }
}

fn name(at: u64) -> String {
    use std::sync::Once;
    static READY: Once = Once::new();
    // SAFETY: The buffer has the layout of SYMBOL_INFO with room for the name.
    unsafe {
        let process = GetCurrentProcess();
        READY.call_once(|| {
            SymSetOptions(0x0000_0002 | 0x0000_0004);
            SymInitializeW(process, std::ptr::null(), 1);
        });
        let mut buffer = [0u64; 11 + 256];
        let bytes = buffer.as_mut_ptr().cast::<u8>();
        *bytes.cast::<u32>() = 88;
        *bytes.add(80).cast::<u32>() = 2000;
        let mut offset = 0;
        if SymFromAddr(process, at - 1, &mut offset, bytes.cast()) == 0 {
            return format!("{at:x}");
        }
        let length = *bytes.add(76).cast::<u32>() as usize;
        let text = std::slice::from_raw_parts(bytes.add(84), length.min(1900));
        String::from_utf8_lossy(text).into_owned()
    }
}
