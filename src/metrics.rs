use super::*;
use windows_sys::Win32::System::{Memory::*, Performance::*};
pub unsafe fn core_temp() -> [String; 4] {
    let mut out: [String; 4] = Default::default();
    let h = OpenFileMappingW(FILE_MAP_READ, 0, w("CoreTempMappingObjectEx").as_ptr());
    if h.is_null() {
        return out;
    }
    let map = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 3712);
    if !map.Value.is_null() {
        let b = std::slice::from_raw_parts(map.Value.cast::<u8>(), 3712);
        let uint = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let f = |i| f32::from_bits(uint(i));
        if (1..=256).contains(&uint(1536)) && (1..=128).contains(&uint(1540)) {
            let mut temp = f(1544);
            if b[2684] != 0 {
                temp = (temp - 32.) / 1.8;
            }
            if b[2685] != 0 {
                temp = uint(1024) as f32 - temp
            }
            if (1.0..=125.).contains(&temp) {
                out[0] = format!("{temp:.1}")
            }
            let vid = f(2568);
            if (0.1..=2.0).contains(&vid) {
                out[1] = format!("{vid:.4}")
            }
            let clk = f(2572);
            if (100.0..=8000.).contains(&clk) {
                out[2] = format!("{clk:.0}")
            }
            if b[2687] != 0 && uint(2688) >= 2 {
                let p = f(3204);
                if (0.1..=600.).contains(&p) {
                    out[3] = format!("{p:.2}")
                }
            }
        }
        UnmapViewOfFile(map);
    }
    CloseHandle(h);
    out
}
pub struct Extra {
    q: isize,
    hs: Vec<isize>,
    n: usize,
}
unsafe fn values(h: isize) -> Vec<(String, f64)> {
    let mut out = vec![];
    if h == 0 {
        return out;
    }
    let (mut size, mut n) = (0, 0);
    let flags = PDH_FMT_DOUBLE | 0x8000;
    PdhGetFormattedCounterArrayW(h, flags, &mut size, &mut n, null_mut());
    if size == 0 || size > 4000000 {
        return out;
    }
    let mut buf = vec![0u64; size as usize / 8 + 128];
    size = buf.len() as u32 * 8;
    let ptr = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    if PdhGetFormattedCounterArrayW(h, flags, &mut size, &mut n, ptr) == 0 {
        for v in std::slice::from_raw_parts(ptr, n as usize) {
            if v.FmtValue.CStatus > 1 || v.szName.is_null() {
                continue;
            }
            let mut len = 0;
            while len < 512 && *v.szName.add(len) != 0 {
                len += 1
            }
            let key = String::from_utf16_lossy(std::slice::from_raw_parts(v.szName, len));
            let num = v.FmtValue.Anonymous.doubleValue;
            if num.is_finite() {
                out.push((key, num));
            }
        }
    }
    out
}
impl Extra {
    pub unsafe fn new() -> Self {
        let mut q = 0;
        PdhOpenQueryW(null(), 0, &mut q);
        let mut hs = vec![];
        for path in [
            r"\Processor Information(*)\% Processor Time",
            r"\Processor Information(*)\% Processor Performance",
            r"\Processor Information(_Total)\% DPC Time",
            r"\Processor Information(_Total)\% Interrupt Time",
            r"\Processor Information(_Total)\Interrupts/sec",
            r"\Memory\Committed Bytes",
            r"\Memory\Commit Limit",
            r"\Memory\Page Reads/sec",
            r"\Memory\Page Writes/sec",
            r"\GPU Adapter Memory(*)\Dedicated Usage",
            r"\GPU Adapter Memory(*)\Shared Usage",
            r"\GPU Process Memory(*)\Dedicated Usage",
            r"\Paging File(_Total)\% Usage",
            r"\Processor Information(*)\% Idle Time",
        ] {
            let mut h = 0;
            PdhAddEnglishCounterW(q, w(path).as_ptr(), 0, &mut h);
            hs.push(h);
        }
        PdhCollectQueryData(q);
        Self {
            q,
            hs,
            n: std::thread::available_parallelism()
                .map(|v| v.get())
                .unwrap_or(16),
        }
    }
    pub unsafe fn poll(&self, base: f64, id: u32) -> Vec<String> {
        PdhCollectQueryData(self.q);
        let all: Vec<_> = self.hs.iter().map(|h| values(*h)).collect();
        let mut out = vec![];
        let mut active = vec![];
        let mut eff = vec![];
        let mut load = vec![];
        let mut total = 0.;
        let mut counted = 0;
        for i in 0..self.n {
            let key = format!("{},{}", i / 64, i % 64);
            let find = |idx: usize| all[idx].iter().find(|a| a.0 == key).map(|x| x.1);
            let usage = find(0).map(|n| n.clamp(0., 100.));
            let busy = find(13).map(|n| (100. - n).clamp(0., 100.)).or(usage);
            let mhz = find(1)
                .map(|n| base * n / 100.)
                .filter(|n| *n >= 0. && *n < 8500.);
            let fmt = |v: Option<f64>| v.map(|x| format!("{x:.1}")).unwrap_or_else(|| "ND".into());
            load.push(fmt(usage));
            active.push(fmt(mhz));
            eff.push(fmt(mhz.zip(busy).map(|(f, u)| f * u / 100.)));
            if let Some(f) = mhz {
                if f > 0. {
                    total += f;
                    counted += 1
                }
            }
        }
        out.push(if counted > 0 {
            format!("{:.0}", total / counted as f64)
        } else {
            String::new()
        });
        out.extend([load.join("|"), active.join("|"), eff.join("|")]);
        for i in 2..=12 {
            let mut count = 0;
            let mut sum = 0.;
            for (name, x) in &all[i] {
                if i == 11 && (id == 0 || !name.starts_with(&format!("pid_{id}_"))) {
                    continue;
                }
                count += 1;
                sum += x;
            }
            if matches!(i, 5 | 6 | 9 | 10 | 11) {
                sum /= 1048576.
            }
            out.push(if count > 0 {
                format!("{sum:.2}")
            } else {
                String::new()
            });
        }
        out
    }
}
pub static WAN: Mutex<[String; 3]> = Mutex::new([String::new(), String::new(), String::new()]);
pub fn internet() {
    let mut history = VecDeque::new();
    while !STOP.load(Ordering::Relaxed) {
        let now = Instant::now();
        let ms = unsafe { ping(u32::from_ne_bytes([1, 1, 1, 1])) };
        history.push_back(ms);
        if history.len() > 60 {
            history.pop_front();
        }
        let (mut sum, mut count) = (0u64, 0);
        for (a, b) in history.iter().zip(history.iter().skip(1)) {
            if let (Some(a), Some(b)) = (a, b) {
                sum += a.abs_diff(*b) as u64;
                count += 1;
            }
        }
        *WAN.lock().unwrap() = [
            ms.map(|v| v.to_string())
                .unwrap_or_else(|| "Sin respuesta".into()),
            if count > 0 {
                format!("{:.1}", sum as f64 / count as f64)
            } else {
                String::new()
            },
            format!(
                "{:.1}",
                100. * history.iter().filter(|x| x.is_none()).count() as f64 / history.len() as f64
            ),
        ];
        thread::sleep(Duration::from_secs(1).saturating_sub(now.elapsed()));
    }
}
