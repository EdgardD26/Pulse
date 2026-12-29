use super::*;
use windows_sys::Win32::{
    NetworkManagement::IpHelper::*,
    Storage::FileSystem::*,
    System::{EventLog::*, LibraryLoader::*, Performance::*, IO::DeviceIoControl},
};
type Api = unsafe extern "system" fn(i32, *mut i32) -> i32;
type Temp = unsafe extern "system" fn(i32, i32, *mut i32) -> i32;
pub struct Adl {
    activity: Api,
    temp: Temp,
    adapter: i32,
    power: Option<unsafe extern "system" fn(isize, i32, i32, *mut i32) -> i32>,
}
extern "C" {
    fn malloc(n: usize) -> *mut std::ffi::c_void;
}
unsafe extern "system" fn alloc(n: i32) -> *mut std::ffi::c_void {
    malloc(n as usize)
}
impl Adl {
    pub unsafe fn init() -> Option<Self> {
        let h = LoadLibraryExW(
            w("atiadlxx.dll").as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if h.is_null() {
            return None;
        }
        let start: unsafe extern "system" fn(
            unsafe extern "system" fn(i32) -> *mut std::ffi::c_void,
            i32,
        ) -> i32 = std::mem::transmute(GetProcAddress(h, b"ADL_Main_Control_Create\0".as_ptr())?);
        if start(alloc, 1) != 0 {
            return None;
        }
        let activity: Api = std::mem::transmute(GetProcAddress(
            h,
            b"ADL_Overdrive5_CurrentActivity_Get\0".as_ptr(),
        )?);
        let temp: Temp = std::mem::transmute(GetProcAddress(
            h,
            b"ADL_Overdrive5_Temperature_Get\0".as_ptr(),
        )?);
        for adapter in 0..8 {
            let mut t = [8, 0];
            let mut a = [0; 10];
            a[0] = 40;
            if temp(adapter, 0, t.as_mut_ptr()) == 0 || activity(adapter, a.as_mut_ptr()) == 0 {
                return Some(Self {
                    activity,
                    temp,
                    adapter,
                    power: GetProcAddress(h, b"ADL2_Overdrive6_CurrentPower_Get\0".as_ptr())
                        .map(|f| std::mem::transmute(f)),
                });
            }
        }
        None
    }
    pub unsafe fn power(&self) -> String {
        let mut p = 0;
        if let Some(get) = self.power {
            if get(0, self.adapter, 0, &mut p) == 0 && (1..=153600).contains(&p) {
                return format!("{:.1}", p as f64 / 256.);
            }
        }
        String::new()
    }
    pub unsafe fn read(&self) -> [String; 5] {
        let mut r: [String; 5] = Default::default();
        let mut t = [8, 0];
        let mut a = [0; 10];
        a[0] = 40;
        if (self.temp)(self.adapter, 0, t.as_mut_ptr()) == 0 && (1000..=125000).contains(&t[1]) {
            r[0] = format!("{:.1}", t[1] as f64 / 1000.)
        }
        if (self.activity)(self.adapter, a.as_mut_ptr()) == 0 {
            for (i, (v, max)) in [(a[1], 500000), (a[2], 500000), (a[3], 2000), (a[4], 100)]
                .iter()
                .enumerate()
            {
                if (*v > 0 || (i == 3 && *v == 0)) && v <= max {
                    r[i + 1] = if i < 2 {
                        format!("{:.0}", *v as f64 / 100.)
                    } else {
                        v.to_string()
                    }
                }
            }
        }
        r
    }
}
pub unsafe fn nvme() -> [String; 6] {
    let mut r: [String; 6] = Default::default();
    let h = CreateFileW(
        w(r"\\.\PhysicalDrive0").as_ptr(),
        0,
        3,
        null(),
        OPEN_EXISTING,
        0,
        null_mut(),
    );
    if h == INVALID_HANDLE_VALUE {
        return r;
    }
    for prop in [49u32, 50] {
        let mut d = [0u32; 140];
        d[0] = prop;
        d[2] = 3;
        d[3] = 2;
        d[4] = 2;
        d[6] = 40;
        d[7] = 512;
        let mut n = 0;
        let p = d.as_mut_ptr().cast();
        if DeviceIoControl(h, 0x2d1400, p, 560, p, 560, &mut n, null_mut()) == 0
            || n < 560
            || d[6] != 40
            || d[7] < 512
        {
            continue;
        }
        let bytes = std::slice::from_raw_parts(p as *const u8, 560);
        let b = &bytes[48..];
        let c = u16::from_le_bytes([b[1], b[2]]) as i32 - 273;
        if !(0..=125).contains(&c) {
            continue;
        }
        r = [
            c.to_string(),
            b[0].to_string(),
            b[3].to_string(),
            b[5].to_string(),
            u128::from_le_bytes(b[160..176].try_into().unwrap()).to_string(),
            u128::from_le_bytes(b[144..160].try_into().unwrap()).to_string(),
        ];
        break;
    }
    CloseHandle(h);
    r
}
pub struct Counters {
    q: isize,
    handles: Vec<isize>,
}
impl Counters {
    pub unsafe fn new() -> Self {
        let mut q = 0;
        PdhOpenQueryW(null(), 0, &mut q);
        let mut handles = vec![];
        for path in [
            r"\PhysicalDisk(_Total)\Disk Read Bytes/sec",
            r"\PhysicalDisk(_Total)\Disk Write Bytes/sec",
            r"\PhysicalDisk(_Total)\Avg. Disk sec/Transfer",
            r"\PhysicalDisk(_Total)\Current Disk Queue Length",
            r"\Memory\Pages Input/sec",
            r"\Processor Information(_Total)\Processor Frequency",
            r"\GPU Engine(*)\Utilization Percentage",
        ] {
            let mut h = 0;
            PdhAddEnglishCounterW(q, w(path).as_ptr(), 0, &mut h);
            handles.push(h)
        }
        PdhCollectQueryData(q);
        Self { q, handles }
    }
    pub unsafe fn poll(&self) -> (Vec<String>, HashMap<u32, f64>) {
        let mut fields = vec![];
        let mut engines: HashMap<String, HashMap<u32, f64>> = HashMap::new();
        PdhCollectQueryData(self.q);
        for (i, h) in self.handles[..6].iter().enumerate() {
            let mut value: PDH_FMT_COUNTERVALUE = zeroed();
            let mut s = String::new();
            if *h != 0
                && PdhGetFormattedCounterValue(*h, PDH_FMT_DOUBLE, null_mut(), &mut value) == 0
                && value.CStatus <= 1
            {
                let v = value.Anonymous.doubleValue;
                if v.is_finite() {
                    s = if i == 2 {
                        format!("{:.2}", v * 1000.)
                    } else {
                        format!("{:.0}", v)
                    }
                }
            }
            fields.push(s)
        }
        let h = self.handles[6];
        let (mut len, mut count) = (0, 0);
        if h != 0 {
            PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut len, &mut count, null_mut());
        }
        if len > 0 && len < 16000000 {
            let mut buf = vec![0u64; len as usize / 8 + 256];
            len = buf.len() as u32 * 8;
            let ptr = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(h, PDH_FMT_DOUBLE, &mut len, &mut count, ptr) == 0 {
                for item in std::slice::from_raw_parts(ptr, count as usize) {
                    if item.FmtValue.CStatus > 1 || item.szName.is_null() {
                        continue;
                    }
                    let mut n = 0;
                    while n < 512 && *item.szName.add(n) != 0 {
                        n += 1
                    }
                    let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.szName, n));
                    if name.contains("engtype_3D") {
                        if let Some(id) = name.split('_').nth(1).and_then(|s| s.parse::<u32>().ok())
                        {
                            let v = item.FmtValue.Anonymous.doubleValue;
                            if (0.0..=100.).contains(&v) {
                                let engine = name.split_once("_luid_").map(|v| v.1).unwrap_or("3D");
                                *engines
                                    .entry(engine.to_owned())
                                    .or_default()
                                    .entry(id)
                                    .or_default() += v;
                            }
                        }
                    }
                }
            }
        }
        let gpu = engines
            .into_values()
            .max_by(|x, y| x.values().sum::<f64>().total_cmp(&y.values().sum::<f64>()))
            .unwrap_or_default();
        (fields, gpu)
    }
}
pub unsafe fn traffic() -> Option<(u64, u64, u32)> {
    let mut rt: MIB_IPFORWARDROW = zeroed();
    if GetBestRoute(u32::from_ne_bytes([1, 1, 1, 1]), 0, &mut rt) != 0 {
        return None;
    }
    let mut r: MIB_IF_ROW2 = zeroed();
    r.InterfaceIndex = rt.dwForwardIfIndex;
    if GetIfEntry2(&mut r) != 0 {
        return None;
    }
    Some((r.InOctets, r.OutOctets, rt.dwForwardNextHop))
}
pub unsafe fn ping(host: u32) -> Option<u32> {
    if host == 0 {
        return None;
    }
    let h = IcmpCreateFile();
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut b = [0u32; 64];
    let n = IcmpSendEcho(
        h,
        host,
        b"Pulse".as_ptr().cast(),
        5,
        null(),
        b.as_mut_ptr().cast(),
        256,
        700,
    );
    IcmpCloseHandle(h);
    if n > 0 && b[1] == 0 {
        Some(b[2])
    } else {
        None
    }
}
fn part<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    s.split_once(start)
        .and_then(|x| x.1.split_once(end))
        .map(|v| v.0)
        .unwrap_or("")
}
pub unsafe fn events(last: &mut u64) -> String {
    let mut found = vec![];
    let query="*[System[TimeCreated[timediff(@SystemTime) <= 120000] and (Provider[@Name='Microsoft-Windows-WHEA-Logger'] or Provider[@Name='Display'] or Provider[@Name='Microsoft-Windows-Kernel-Power'] or Provider[@Name='disk'] or Provider[@Name='stornvme'] or Provider[@Name='amdwddmg'] or Provider[@Name='storahci']) and (Level=1 or Level=2 or Level=3)]]";
    let q = EvtQuery(0, w("System").as_ptr(), w(query).as_ptr(), 0x201);
    if q == 0 {
        return "eventos_no_disponibles".into();
    }
    let mut latest = *last;
    for _ in 0..32 {
        let (mut ev, mut n) = (0, 0);
        if EvtNext(q, 1, &mut ev, 0, 0, &mut n) == 0 {
            break;
        }
        let mut buf = vec![0u16; 32768];
        let mut used = 0;
        let mut count = 0;
        if EvtRender(
            0,
            ev,
            1,
            65536,
            buf.as_mut_ptr().cast(),
            &mut used,
            &mut count,
        ) != 0
        {
            let s = String::from_utf16_lossy(&buf[..used as usize / 2]);
            let id = part(&s, "<EventRecordID>", "<").parse::<u64>().unwrap_or(0);
            if id > *last {
                latest = latest.max(id);
                found.push(format!(
                    "{}:{}@{}",
                    part(&s, "Provider Name='", "'"),
                    part(&s, "<EventID", "<").split('>').last().unwrap_or(""),
                    part(&s, "SystemTime='", "'")
                ))
            }
        }
        EvtClose(ev);
    }
    EvtClose(q);
    *last = latest;
    found.join("|")
}
