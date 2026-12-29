use std::{
    collections::HashMap,
    mem::{size_of, zeroed},
    sync::Mutex,
};
#[repr(C)]
struct Entry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    name: [u16; 260],
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Sample {
    pub pid: u32,
    pub parent: u32,
    pub threads: u32,
    pub flags: u32,
    pub cpu: f64,
    pub ram: u64,
    pub private: u64,
    pub faults: Option<u32>,
    pub read: u64,
    pub write: u64,
    pub name: [u16; 260],
}
#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Process32FirstW(h: isize, e: *mut Entry) -> i32;
    fn Process32NextW(h: isize, e: *mut Entry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn CloseHandle(h: isize) -> i32;
    fn GetProcessTimes(h: isize, c: *mut u64, x: *mut u64, k: *mut u64, u: *mut u64) -> i32;
    fn GetProcessIoCounters(h: isize, v: *mut u64) -> i32;
    fn K32GetProcessMemoryInfo(h: isize, v: *mut u64, n: u32) -> i32;
    fn GetSystemTimes(i: *mut u64, k: *mut u64, u: *mut u64) -> i32;
    fn GlobalMemoryStatusEx(v: *mut u64) -> i32;
}
struct Handle(isize);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
#[derive(Default)]
struct State {
    total: u64,

    idle: u64,
    prev: HashMap<(u32, u64), (u64, u64, u64, Option<u32>)>,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);
#[no_mangle]
pub unsafe extern "C" fn sample(out: *mut Sample, cap: u32, stats: *mut f64) -> i32 {
    if out.is_null() || stats.is_null() {
        return -1;
    }
    let mut guard = STATE.lock().unwrap();
    let st = guard.get_or_insert_with(State::default);
    let (mut idle, mut k, mut u) = (0, 0, 0);
    let mut mem = [0u64; 8];
    mem[0] = 64;
    if GetSystemTimes(&mut idle, &mut k, &mut u) == 0
        || GlobalMemoryStatusEx(mem.as_mut_ptr()) == 0
        || mem[1] == 0
    {
        return -1;
    }
    let total = k + u;
    let elapsed = total.saturating_sub(st.total);
    if elapsed == 0 {
        return -1;
    }
    *stats = if st.total == 0 {
        -1.0
    } else {
        100.0 * (1.0 - idle.saturating_sub(st.idle) as f64 / elapsed as f64)
    };
    *stats.add(1) = 100.0 * (1.0 - mem[2] as f64 / mem[1] as f64);
    *stats.add(2) = mem[2] as f64 / 1073741824.0;
    let raw = CreateToolhelp32Snapshot(2, 0);
    if raw == -1 {
        return -1;
    }
    let snap = Handle(raw);
    let mut entry: Entry = zeroed();
    entry.size = size_of::<Entry>() as u32;
    let mut next = HashMap::with_capacity(st.prev.len() + 16);
    let mut n = 0;
    let mut more = Process32FirstW(snap.0, &mut entry);
    while more != 0 {
        let pid = entry.pid;
        if pid != 0 {
            if n >= cap {
                return -2;
            }
            let mut row = Sample {
                pid,
                parent: entry.parent,
                threads: entry.threads,
                flags: 0,
                cpu: 0.,
                ram: 0,
                private: 0,
                faults: None,
                read: 0,
                write: 0,
                name: entry.name,
            };
            let h = OpenProcess(0x1000, 0, pid);
            if h != 0 {
                let handle = Handle(h);
                let (mut born, mut end, mut kernel, mut user) = (0, 0, 0, 0);
                let mut counters = [0u64; 10];
                counters[0] = 80;
                if K32GetProcessMemoryInfo(handle.0, counters.as_mut_ptr(), 80) != 0 {
                    row.ram = counters[2];
                    row.private = counters[9];
                    row.flags |= 1;
                }
                if GetProcessTimes(handle.0, &mut born, &mut end, &mut kernel, &mut user) != 0 {
                    let mut io = [0u64; 6];
                    let have = GetProcessIoCounters(handle.0, io.as_mut_ptr()) != 0;
                    let t = kernel + user;
                    let faults = (row.flags & 1 != 0).then_some((counters[0] >> 32) as u32);
                    if let Some(&(prev, r, w, old)) = st.prev.get(&(pid, born)) {
                        row.faults = faults.zip(old).and_then(|(a, b)| a.checked_sub(b));
                        row.cpu = 100.0 * t.saturating_sub(prev) as f64 / elapsed as f64;
                        row.flags |= 2;
                        if have && r != u64::MAX {
                            row.read = io[3].saturating_sub(r);
                            row.write = io[4].saturating_sub(w);
                            row.flags |= 4;
                        }
                    }
                    next.insert(
                        (pid, born),
                        (t, if have { io[3] } else { u64::MAX }, io[4], faults),
                    );
                }
            }
            out.add(n as usize).write(row);
            n += 1;
        }
        more = Process32NextW(snap.0, &mut entry);
    }
    st.prev = next;
    st.total = total;
    st.idle = idle;
    n as i32
}
