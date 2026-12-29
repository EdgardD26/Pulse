use super::*;
use std::io::{Seek, SeekFrom};
static FAST: Mutex<VecDeque<(Instant, String)>> = Mutex::new(VecDeque::new());
pub static PID: AtomicU32 = AtomicU32::new(0);
pub fn burst() -> String {
    let mut ring = FAST.lock().unwrap();
    ring.retain(|x| x.0.elapsed() < Duration::from_secs(5));
    ring.iter()
        .map(|x| x.1.as_str())
        .collect::<Vec<_>>()
        .join("|")
}
pub static FOCUS: Mutex<VecDeque<(i64, u32)>> = Mutex::new(VecDeque::new());
pub fn fast() {
    use windows_sys::Win32::System::Threading::{
        GetProcessIoCounters, GetProcessTimes, OpenProcess, IO_COUNTERS,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    while !STOP.load(Ordering::Relaxed) {
        let id = PID.load(Ordering::Relaxed);
        if id == 0 {
            thread::sleep(Duration::from_millis(400));
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
            if h.is_null() {
                thread::sleep(Duration::from_secs(1));
                continue;
            }
            let mut prev = None;
            while PID.load(Ordering::Relaxed) == id && !STOP.load(Ordering::Relaxed) {
                let mut fg = 0;
                GetWindowThreadProcessId(GetForegroundWindow(), &mut fg);
                {
                    let mut f = FOCUS.lock().unwrap();
                    if f.len() >= 120 {
                        f.pop_front();
                    }
                    f.push_back((frames::now(), fg));
                }
                let mut io: IO_COUNTERS = zeroed();
                let (mut a, mut b, mut k, mut u) = (zeroed(), zeroed(), zeroed(), zeroed());
                if GetProcessIoCounters(h, &mut io) == 0
                    || GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u) == 0
                {
                    break;
                }
                let ticks =
                    |f: FILETIME| ((f.dwHighDateTime as u64) << 32) + f.dwLowDateTime as u64;
                let t = ticks(k) + ticks(u);
                let now = Instant::now();
                if let Some((ts, old, r, w)) = prev {
                    let ms = now.duration_since(ts).as_millis();
                    let mut ring = FAST.lock().unwrap();
                    if ring.len() >= 55 {
                        ring.pop_front();
                    }
                    ring.push_back((
                        now,
                        format!(
                            "{},{},{:.2},{},{},{}",
                            &stamp()[11..],
                            ms,
                            t.saturating_sub(old) as f64 / 10000.,
                            io.ReadTransferCount.saturating_sub(r),
                            io.WriteTransferCount.saturating_sub(w),
                            fg
                        ),
                    ));
                }
                prev = Some((now, t, io.ReadTransferCount, io.WriteTransferCount));
                thread::sleep(Duration::from_millis(100));
            }
            CloseHandle(h);
            FAST.lock().unwrap().clear();
        }
        thread::sleep(Duration::from_millis(100));
    }
}
#[derive(Default)]
pub struct League {
    dir: Option<PathBuf>,
    size: u64,
    offset: u64,
    net: [String; 4],
    seen: Option<Instant>,
}
impl League {
    pub fn discover(&mut self, allow_old: bool) {
        let root = PathBuf::from(r"C:\Riot Games\League of Legends\Logs\GameLogs");
        let Ok(dirs) = fs::read_dir(root) else { return };
        let latest = dirs
            .flatten()
            .filter_map(|d| {
                let m = d.metadata().ok()?;
                if !m.is_dir() {
                    return None;
                }
                let t = m.created().or_else(|_| m.modified()).ok()?;
                if !allow_old && t.elapsed().ok()?.as_secs() > 14400 {
                    return None;
                }
                Some((t, d.path()))
            })
            .max_by_key(|e| e.0);
        if let Some((_, p)) = latest {
            if self.dir.as_ref() != Some(&p) {
                *self = Self {
                    dir: Some(p),
                    ..Default::default()
                }
            }
        }
    }
    pub fn poll(&mut self) -> [String; 5] {
        let Some(dir) = self.dir.as_ref() else {
            return Default::default();
        };
        let name = dir.file_name().unwrap().to_string_lossy();
        let mut alerts = vec![];
        if let Ok(mut f) = File::open(dir.join(format!("{name}_r3dlog.txt"))) {
            if let Ok(meta) = f.metadata() {
                let len = meta.len();
                if len < self.offset {
                    self.offset = 0
                }
                if len > self.offset {
                    let from = self.offset.max(len.saturating_sub(131072));
                    let _ = f.seek(SeekFrom::Start(from));
                    let mut bytes = Vec::new();
                    let _ = f.take(131072).read_to_end(&mut bytes);
                    if let Some(end) = bytes.iter().rposition(|x| *x == 10) {
                        for line in String::from_utf8_lossy(&bytes[..end]).lines() {
                            if let Some((_, tail)) = line.split_once("Detected very long frame:") {
                                if let Ok(s) = tail.trim().trim_end_matches('s').parse::<f64>() {
                                    let tick = line
                                        .split('|')
                                        .next()
                                        .unwrap_or("")
                                        .trim()
                                        .parse::<f64>()
                                        .unwrap_or_default();
                                    alerts.push(format!("t+{tick:.3}s {:.0}ms", s * 1000.));
                                }
                            }
                        }
                        self.offset = from + end as u64 + 1;
                    }
                }
            }
        }
        if let Ok(mut f) = File::open(dir.join(format!("{name}_netstats.csv"))) {
            let len = f.metadata().map(|m| m.len()).unwrap_or(0);
            if len != self.size && len > 0 {
                let mut head = String::new();
                let _ = io::BufReader::new(&mut f).read_line(&mut head);
                let _ = f.seek(SeekFrom::Start(len.saturating_sub(8192)));
                let mut tail = String::new();
                let _ = f.take(8192).read_to_string(&mut tail);
                let columns: Vec<_> = head.trim().split(',').collect();
                if let Some(last) = tail.lines().rev().find(|line| {
                    line.split(',').count() == columns.len() && !line.starts_with("game.")
                }) {
                    let fields: Vec<_> = last.split(',').collect();
                    for (i, key) in [
                        "network.rtt_average",
                        "network.rtt_jitter",
                        "network.packets_lost",
                        "game.time",
                    ]
                    .iter()
                    .enumerate()
                    {
                        self.net[i] = columns
                            .iter()
                            .position(|k| k == key)
                            .and_then(|idx| fields[idx].parse::<f64>().ok())
                            .map(|v| {
                                if i < 2 {
                                    format!("{:.1}", 1000. * v)
                                } else {
                                    v.to_string()
                                }
                            })
                            .unwrap_or_default();
                    }
                    self.size = len;
                    self.seen = Some(Instant::now());
                }
            }
        }
        let mut out: [String; 5] = Default::default();
        if self.seen.is_some_and(|t| t.elapsed().as_secs() < 25) {
            out[..4].clone_from_slice(&self.net);
        }
        out[4] = alerts.join("|");
        out
    }
}
