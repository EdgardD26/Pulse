use super::*;
use std::sync::atomic::AtomicU64;
use windows_sys::{
    core::GUID,
    Win32::System::{
        Diagnostics::Etw::*,
        Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    },
};
const PROVIDER: GUID = GUID::from_u128(0xedd08927_9cc4_4e65_b970_c2560fb5c289);
static PID: AtomicU32 = AtomicU32::new(0);
static HZ: AtomicU64 = AtomicU64::new(1);
static DPC: AtomicU64 = AtomicU64::new(0);
static ISR: AtomicU64 = AtomicU64::new(0);
#[derive(Default)]
struct Files {
    objects: HashMap<u64, String>,
    keys: HashMap<u64, String>,
    reads: HashMap<String, (u64, u32, u64, u64)>,
    miss: u64,
    unknown: u32,
}
static RECENT: Mutex<VecDeque<(u32, i64, u64, String)>> = Mutex::new(VecDeque::new());
pub fn nearby(pid: u32, start: i64, end: i64) -> String {
    let mut hits = HashMap::new();
    let r = RECENT.lock().unwrap();
    for (p, q, b, name) in r
        .iter()
        .filter(|(p, q, _, _)| *p == pid && *q >= start && *q <= end)
    {
        let _ = p;
        let entry = hits.entry(name.as_str()).or_insert((0i64, 0u64));
        entry.0 = (*q - end).min(entry.0);
        entry.1 += b;
    }
    let mut v = hits.into_iter().collect::<Vec<_>>();
    v.sort_unstable_by_key(|x| std::cmp::Reverse(x.1 .1));
    v.iter()
        .take(8)
        .map(|(n, (dt, b))| format!("{} {} B {:+.1}ms", n, b, frames::millis(*dt)))
        .collect::<Vec<_>>()
        .join("|")
}
static SLOW: Mutex<VecDeque<(i64, u64, u8)>> = Mutex::new(VecDeque::new());
pub fn slow(start: i64, end: i64) -> [u64; 2] {
    let mut max = [0; 2];
    for &(q, d, op) in SLOW.lock().unwrap().iter() {
        if q >= start && q - (d as i64 * frames::hz() / 1000000) <= end {
            let i = usize::from(op == 67);
            max[i] = max[i].max(d)
        }
    }
    max
}
static DATA: Mutex<Option<Files>> = Mutex::new(None);
fn u64at(d: &[u8], off: usize) -> u64 {
    d.get(off..off + 8)
        .map(|x| u64::from_le_bytes(x.try_into().unwrap()))
        .unwrap_or(0)
}
fn filename(d: &[u8], off: usize) -> String {
    let chars = d
        .get(off..)
        .unwrap_or(&[])
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .take_while(|c| *c != 0)
        .take(1024);
    let s = String::from_utf16_lossy(&chars.collect::<Vec<_>>());
    let s = s.replace([';', '|', '\n', '\r', '"'], "_");
    if let Some(i) = s.find(r"\Riot Games\") {
        return s[i + 1..].to_string();
    }
    s.rsplit('\\').next().unwrap_or("").to_owned()
}
impl Files {
    fn process(&mut self, event: u16, v: u8, d: &[u8], ts: u64) {
        if self.objects.len() > 8192 {
            self.objects.clear()
        }
        if self.keys.len() > 8192 {
            self.keys.clear()
        }
        match event {
            10 => {
                let f = filename(d, 8);
                if !f.is_empty() {
                    self.keys.insert(u64at(d, 0), f);
                }
            }
            11 => {
                self.keys.remove(&u64at(d, 0));
            }
            12 => {
                let f = filename(d, if v == 0 { 36 } else { 32 });
                if !f.is_empty() {
                    self.objects
                        .insert(u64at(d, if v == 0 { 16 } else { 8 }), f);
                }
            }
            14 => {
                self.objects.remove(&u64at(d, if v == 0 { 16 } else { 8 }));
            }
            15 => {
                let o = if v == 0 { 24 } else { 16 };
                let key = u64at(d, o + 8);
                let bytes = u64at(d, if v == 0 { 40 } else { 36 }) & 0xffffffff;
                if bytes == 0 {
                    return;
                }
                let obj = u64at(d, o);
                let path = self.objects.get(&obj).or_else(|| self.keys.get(&key));
                {
                    let mut r = RECENT.lock().unwrap();
                    if r.len() >= 2048 {
                        r.pop_front();
                    }
                    r.push_back((
                        PID.load(Ordering::Relaxed),
                        ts as i64,
                        bytes,
                        path.map(|n| n.rsplit('\\').next().unwrap_or(n).to_owned())
                            .unwrap_or_else(|| "Sin ruta".into()),
                    ));
                }
                if let Some(f) = path {
                    if self.reads.len() < 512 || self.reads.contains_key(f) {
                        let entry = self.reads.entry(f.clone()).or_insert((0, 0, ts, ts));
                        entry.0 += bytes;
                        entry.1 += 1;
                        entry.3 = ts;
                        return;
                    }
                }
                self.miss += bytes;
                self.unknown += 1;
            }
            _ => {}
        }
    }
}
unsafe extern "system" fn callback(rec: *mut EVENT_RECORD) {
    if rec.is_null() {
        return;
    }
    let r = &*rec;
    if r.UserData.is_null() {
        return;
    }
    let h = &r.EventHeader;
    let desc = h.EventDescriptor;
    let data = std::slice::from_raw_parts(r.UserData.cast::<u8>(), r.UserDataLength as usize);
    if h.ProviderId.data1 == PerfInfoGuid.data1 && matches!(desc.Opcode, 66..=69) {
        let dt = (h.TimeStamp as u64).saturating_sub(u64at(data, 0));
        let hz = HZ.load(Ordering::Relaxed);
        if dt > 0 && dt < hz {
            let dest = if desc.Opcode == 67 { &ISR } else { &DPC };
            let us = dt * 1000000 / hz;
            dest.fetch_max(us, Ordering::Relaxed);
            if us >= 500 {
                if let Ok(mut r) = SLOW.lock() {
                    if r.len() >= 512 {
                        r.pop_front();
                    }
                    r.push_back((h.TimeStamp, us, desc.Opcode));
                }
            }
        }
        return;
    }
    if h.ProviderId.data1 == FileIoGuid.data1 && matches!(desc.Opcode, 0 | 32 | 35 | 36) {
        let file = filename(data, 8);
        if file.starts_with("Riot Games\\") || file.starts_with("pulse-lectura-") {
            if let Ok(mut g) = DATA.lock() {
                if let Some(f) = g.as_mut() {
                    f.keys.insert(u64at(data, 0), file);
                }
            }
        }
        return;
    }
    if h.ProviderId.data1 != PROVIDER.data1
        || h.ProcessId != PID.load(Ordering::Relaxed)
        || !matches!(desc.Id, 10 | 11 | 12 | 14 | 15)
    {
        return;
    }
    if let Ok(mut g) = DATA.lock() {
        if let Some(files) = g.as_mut() {
            files.process(desc.Id, desc.Version, data, h.TimeStamp as u64)
        }
    }
}
pub struct Trace {
    props: Box<[u64; 256]>,
    session: CONTROLTRACE_HANDLE,
    consumer: PROCESSTRACE_HANDLE,
    thread: Option<thread::JoinHandle<()>>,
    pub code: u32,
    pub pid: u32,
    pub kernel: bool,
}
impl Trace {
    pub fn new() -> Self {
        Self {
            props: Box::new([0; 256]),
            session: unsafe { zeroed() },
            consumer: PROCESSTRACE_HANDLE { Value: u64::MAX },
            thread: None,
            code: 0,
            pid: 0,
            kernel: false,
        }
    }
    pub fn switch(&mut self, pid: u32) {
        if pid == self.pid {
            return;
        }
        self.end();
        self.pid = pid;
        self.code = 0;
        if pid == 0 {
            return;
        }
        self.code = unsafe { self.start(pid, true) };
        if self.code != 0 {
            self.end();
            self.code = unsafe { self.start(pid, false) };
        }
        if self.code != 0 {
            self.end();
        }
    }
    unsafe fn start(&mut self, pid: u32, kernel: bool) -> u32 {
        let mut name = w(&format!("Pulse80-{}-{}", std::process::id(), pid));
        let mut freq = 0;
        QueryPerformanceFrequency(&mut freq);
        HZ.store(freq.max(1) as u64, Ordering::Relaxed);
        self.props.fill(0);
        let p = self.props.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>();
        (*p).Wnode.BufferSize = 2048;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        (*p).Wnode.ClientContext = 1;
        (*p).Wnode.Guid =
            GUID::from_u128(0x1c4383c2_f4bd_4cfc_a98b_378b00000000 + std::process::id() as u128);
        (*p).BufferSize = 32;
        (*p).MinimumBuffers = 8;
        (*p).MaximumBuffers = 64;
        (*p).FlushTimer = 1;
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        if kernel {
            (*p).LogFileMode |= EVENT_TRACE_SYSTEM_LOGGER_MODE;
            (*p).EnableFlags = EVENT_TRACE_FLAG_DPC
                | EVENT_TRACE_FLAG_INTERRUPT
                | EVENT_TRACE_FLAG_DISK_IO
                | EVENT_TRACE_FLAG_DISK_FILE_IO;
        }
        (*p).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        let mut session = zeroed();
        let rc = StartTraceW(&mut session, name.as_ptr(), p);
        if rc != 0 {
            return rc;
        }
        self.session = session;
        let mut args: ENABLE_TRACE_PARAMETERS = zeroed();
        let mut filter = EVENT_FILTER_DESCRIPTOR {
            Ptr: (&pid as *const u32) as u64,
            Size: 4,
            Type: EVENT_FILTER_TYPE_PID,
        };
        args.Version = 2;
        args.EnableFilterDesc = &mut filter;
        args.FilterDescCount = 1;
        let rc = EnableTraceEx2(session, &PROVIDER, 1, 5, 0x190, 0, 2000, &args);
        if rc != 0 {
            return rc;
        }
        let mut log: EVENT_TRACE_LOGFILEW = zeroed();
        log.LoggerName = name.as_mut_ptr();
        log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_EVENT_RECORD
            | PROCESS_TRACE_MODE_REAL_TIME
            | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
        log.Anonymous2.EventRecordCallback = Some(callback);
        let reader = OpenTraceW(&mut log);
        if reader.Value == u64::MAX {
            return GetLastError().max(1);
        }
        self.consumer = reader;
        self.kernel = kernel;
        PID.store(pid, Ordering::Relaxed);
        *DATA.lock().unwrap() = Some(Files::default());
        self.thread = Some(thread::spawn(move || {
            ProcessTrace(&reader, 1, null(), null());
        }));
        0
    }
    pub unsafe fn rundown(&mut self) {
        let mut prop = Box::new([0u64; 256]);
        let p = prop.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>();
        let name = w(&format!("PulseInventory{}", std::process::id()));
        (*p).Wnode.BufferSize = 2048;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        (*p).Wnode.ClientContext = 1;
        (*p).Wnode.Guid =
            GUID::from_u128(0x2c4383c2_f4bd_4cfc_a98b_378b00000000 + std::process::id() as u128);
        (*p).BufferSize = 64;
        (*p).MinimumBuffers = 16;
        (*p).MaximumBuffers = 128;
        (*p).FlushTimer = 1;
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
        (*p).EnableFlags = EVENT_TRACE_FLAG_DISK_IO
            | EVENT_TRACE_FLAG_DISK_FILE_IO
            | EVENT_TRACE_FLAG_FILE_IO
            | EVENT_TRACE_FLAG_FILE_IO_INIT;
        (*p).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        let mut session = zeroed();
        if StartTraceW(&mut session, name.as_ptr(), p) != 0 {
            return;
        }
        let mut log: EVENT_TRACE_LOGFILEW = zeroed();
        log.LoggerName = name.as_ptr() as *mut _;
        log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_EVENT_RECORD
            | PROCESS_TRACE_MODE_REAL_TIME
            | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
        log.Anonymous2.EventRecordCallback = Some(callback);
        let reader = OpenTraceW(&mut log);
        if reader.Value == u64::MAX {
            ControlTraceW(session, null(), p, 1);
            return;
        }
        let t = thread::spawn(move || {
            ProcessTrace(&reader, 1, null(), null());
        });
        thread::sleep(Duration::from_millis(150));
        ControlTraceW(session, null(), p, 1);
        let _ = t.join();
        CloseTrace(reader);
    }
    fn end(&mut self) {
        unsafe {
            if self.session.Value != 0 {
                ControlTraceW(
                    self.session,
                    null(),
                    self.props.as_mut_ptr().cast(),
                    EVENT_TRACE_CONTROL_STOP,
                );
                self.session.Value = 0
            }
            if self.consumer.Value != u64::MAX {
                CloseTrace(self.consumer);
                self.consumer.Value = u64::MAX
            }
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
            self.kernel = false;
            *DATA.lock().unwrap() = None;
            DPC.store(0, Ordering::Relaxed);
            ISR.store(0, Ordering::Relaxed);
        }
    }
    pub fn collect(&mut self) -> Vec<String> {
        let mut qpc = 0;
        unsafe {
            QueryPerformanceCounter(&mut qpc);
        }
        let hz = HZ.load(Ordering::Relaxed);
        let age = |ts| (qpc as u64).saturating_sub(ts) * 1000 / hz;
        let mut read = vec![];
        let mut miss = String::new();
        if let Some(f) = DATA.lock().unwrap().as_mut() {
            for (name, (bytes, n, a, b)) in f.reads.drain() {
                read.push((
                    bytes,
                    format!("{name} [{bytes} B x{n} t-{}..{}ms]", age(a), age(b)),
                ))
            }
            miss = format!("{} B / {}", f.miss, f.unknown);
            f.miss = 0;
            f.unknown = 0;
        }
        read.sort_unstable_by(|a, b| b.0.cmp(&a.0));
        let time = |v: &AtomicU64| {
            if self.kernel {
                v.swap(0, Ordering::Relaxed).to_string()
            } else {
                String::new()
            }
        };
        let label = match (self.pid, self.code) {
            (0, _) => "En espera".into(),
            (_, 5) => "Requiere administrador".into(),
            (_, 0) => {
                if self.kernel {
                    "ETW + DPC".into()
                } else {
                    "ETW".into()
                }
            }
            (_, c) => format!("ETW error {c}"),
        };
        vec![
            label,
            if read.is_empty() {
                if self.pid == 0 || self.code != 0 {
                    "N/D".into()
                } else {
                    "Sin lecturas resueltas".into()
                }
            } else {
                read.into_iter().map(|x| x.1).collect::<Vec<_>>().join("|")
            },
            miss,
            time(&DPC),
            time(&ISR),
        ]
    }
}
impl Drop for Trace {
    fn drop(&mut self) {
        self.end()
    }
}
