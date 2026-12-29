#![windows_subsystem = "windows"]
use std::{
    collections::{HashMap, VecDeque},
    fs::{self, File, OpenOptions},
    io::{self, BufRead, Read, Write},
    mem::{size_of, zeroed},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*, System::SystemInformation::GetLocalTime, UI::WindowsAndMessaging::*,
};
mod core;
mod game;
mod metrics;
mod sensors;
mod timeline;
mod trace;
use sensors::*;
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn stamp() -> String {
    unsafe {
        let mut t = zeroed();
        GetLocalTime(&mut t);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        )
    }
}

mod frames;
mod log;
mod session;
mod ui;
use log::clean;
static STOP: AtomicBool = AtomicBool::new(false);
static MARK: Mutex<String> = Mutex::new(String::new());
static NOTE: Mutex<String> = Mutex::new(String::new());
static NET: Mutex<Option<[String; 4]>> = Mutex::new(None);
static STATE: Mutex<Option<View>> = Mutex::new(None);
static PIN: AtomicU32 = AtomicU32::new(0);
static TEST_ID: AtomicU32 = AtomicU32::new(0);
#[derive(Clone, Default)]
struct View {
    v: Vec<String>,
    plot: VecDeque<[f32; 3]>,
    top: Vec<(String, f64, u64, f64)>,
    bytes: u64,
    alerts: VecDeque<String>,
}
fn path() -> PathBuf {
    if let Ok(p) = std::env::var("PULSE_TEST_DIR") {
        return PathBuf::from(p).join("Pulse.csv");
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
        .join("Pulse")
        .join("Pulse.csv")
}
fn network() {
    let (mut gateway, mut sent, mut lost, mut prev, mut total, mut pairs) =
        (0, 0u64, 0u64, None::<u32>, 0u64, 0u64);
    while !STOP.load(Ordering::Relaxed) {
        let start = Instant::now();
        if let Some((_, _, ip)) = unsafe { traffic() }.filter(|x| x.2 != 0) {
            if gateway != ip {
                gateway = ip;
                sent = 0;
                lost = 0;
                prev = None;
                total = 0;
                pairs = 0
            }
            let r = unsafe { ping(ip) };
            sent += 1;
            if r.is_none() {
                lost += 1
            }
            if let (Some(a), Some(b)) = (prev, r) {
                total += a.abs_diff(b) as u64;
                pairs += 1
            }
            prev = r;
            *NET.lock().unwrap() = Some([
                std::net::Ipv4Addr::from(ip.to_ne_bytes()).to_string(),
                r.map(|x| x.to_string()).unwrap_or_default(),
                if pairs > 0 {
                    format!("{:.1}", total as f64 / pairs as f64)
                } else {
                    String::new()
                },
                format!("{:.2}", lost as f64 * 100. / sent as f64),
            ])
        } else {
            *NET.lock().unwrap() = None
        }
        thread::sleep(Duration::from_secs(1).saturating_sub(start.elapsed()));
    }
}
fn name(p: &core::Sample) -> String {
    clean(&String::from_utf16_lossy(
        &p.name[..p.name.iter().position(|x| *x == 0).unwrap_or(260)],
    ))
}
fn alert(ms: u128, peak: f64) -> Vec<String> {
    let mut r = vec![];
    if ms > 1600 {
        r.push(format!("PAUSA_MUESTREO_{ms}ms"))
    }
    if peak >= 250. {
        r.push(format!("PAUSA_FRAME_{peak:.0}ms"))
    }
    r
}
fn num(s: &str) -> f64 {
    s.parse().unwrap_or(-1.)
}
fn monitor(check: bool) -> io::Result<()> {
    let path = path();
    fs::create_dir_all(path.parent().unwrap())?;
    let adl = unsafe { Adl::init() };
    let pdh = unsafe { Counters::new() };
    let extra = unsafe { metrics::Extra::new() };
    let mut etw = trace::Trace::new();
    let mut league = game::League::default();
    let mut after = 0;

    let mut buff: Vec<core::Sample> = vec![unsafe { zeroed() }; 4096];
    let mut stats = [0.; 3];
    let read = |b: &mut Vec<core::Sample>, s: &mut [f64; 3]| loop {
        let n = unsafe { core::sample(b.as_mut_ptr(), b.len() as u32, s.as_mut_ptr()) };
        if n != -2 || b.len() >= 65536 {
            break n;
        }
        b.resize(b.len() * 2, unsafe { zeroed() })
    };
    read(&mut buff, &mut stats);
    let mut last = Instant::now();
    let mut prev = HashMap::<u32, String>::new();
    let mut prev_net = unsafe { traffic() };
    let mut ssd: [String; 6] = Default::default();
    let mut idx = 0u64;
    let mut last_ev = 0;
    let mut line = timeline::Timeline::default();
    let mut boundary = frames::now();
    let mut last_id = 0;
    let mut started = String::new();
    let mut view = View::default();
    let mut stable = HashMap::<u32, u32>::new();
    let mut rotated = false;
    let mut cpu_extra: [String; 2] = Default::default();
    loop {
        thread::sleep(Duration::from_secs(1).saturating_sub(last.elapsed()));
        if check && idx == 3 && TEST_ID.load(Ordering::Relaxed) == 0 {
            thread::sleep(Duration::from_millis(850))
        }
        let ms = last.elapsed().as_millis();
        last = Instant::now();
        let begin = boundary;
        boundary = frames::now();
        let when = stamp();
        let recording = session::ACTIVE.lock().unwrap().is_some();
        let current_start = session::ACTIVE
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.start.clone())
            .unwrap_or_default();
        let fresh = recording && started != current_start;
        started = current_start;
        if fresh {
            after = 0;
            rotated = true;
            line = timeline::Timeline::default();
            view.alerts.clear();
        }
        let n = read(&mut buff, &mut stats);
        let mut err = vec![];
        if n < 0 {
            err.push("ERROR_PROCESOS".to_string());
            stats = [-1.; 3]
        }
        if idx % 30 == 0 {
            ssd = unsafe { nvme() };
        }
        if idx % 5 == 0 {
            cpu_extra = ui::extra();
        }
        let ev = if idx % 5 == 0 {
            unsafe { events(&mut last_ev) }
        } else {
            String::new()
        };
        let ad = adl
            .as_ref()
            .map(|x| unsafe { x.read() })
            .unwrap_or_default();
        let (disk, gpu) = unsafe { pdh.poll() };
        let sum = gpu.values().sum::<f64>();
        let gpu_pct = if gpu.is_empty() || !(0.0..=105.).contains(&sum) {
            String::new()
        } else {
            format!("{:.1}", sum.min(100.))
        };
        let net = unsafe { traffic() };
        let mut rate = [String::new(), String::new()];
        if let (Some((a, b, c)), Some((x, y, z))) = (prev_net, net) {
            if c == z && x >= a && y >= b {
                rate = [(x - a).to_string(), (y - b).to_string()]
            }
        }
        prev_net = net;
        let fg = unsafe { GetForegroundWindow() };
        let mut fid = 0;
        unsafe {
            GetWindowThreadProcessId(fg, &mut fid);
        }
        let mut changes = vec![];
        let mut faults = String::new();
        let mut active = String::with_capacity(1024);
        let mut apps = HashMap::with_capacity(n.max(0) as usize);
        let mut own = [String::new(), String::new()];
        let mut id = TEST_ID.load(Ordering::Relaxed);
        let pinned = PIN.load(Ordering::Relaxed);
        if pinned != 0 && buff[..n.max(0) as usize].iter().any(|p| p.pid == pinned) {
            id = pinned
        } else {
            PIN.store(0, Ordering::Relaxed);
        }
        if !fg.is_null() && unsafe { IsHungAppWindow(fg) } != 0 {
            err.push("VENTANA_NO_RESPONDE".into())
        }
        let mut top = vec![];
        for p in &buff[..n.max(0) as usize] {
            let pid = p.pid;
            let label = name(p);
            let gr = gpu.get(&pid).copied().unwrap_or(0.);
            let mem = p.ram / 1048576;
            if rotated || idx % 60 == 0 || prev.get(&pid) != Some(&label) {
                changes.push(format!("+{}:{}:{}", &pid, p.parent, label));
            }
            if pid == std::process::id() {
                own = [
                    format!("{:.3}", p.cpu),
                    format!("{:.1}", p.ram as f64 / 1048576.),
                ]
            }
            if p.flags & 1 != 0
                && (fresh || idx % 60 == 0 || p.faults.unwrap_or(0) > 0 || p.cpu >= 0.05)
            {
                use std::fmt::Write;
                let _ = write!(
                    &mut faults,
                    "{}:{}:{}|",
                    pid,
                    p.private / 1048576,
                    p.faults.map(|n| n.to_string()).unwrap_or_default()
                );
            }
            let flag = frames::game(&label);
            let hits = stable.entry(pid).or_default();
            if pid == fid
                && mem > 300
                && gr > 15.
                && ![
                    "brave.exe",
                    "chrome.exe",
                    "msedge.exe",
                    "firefox.exe",
                    "dwm.exe",
                    "explorer.exe",
                    "leagueclientuxrender.exe",
                    "obs64.exe",
                    "discord.exe",
                ]
                .contains(&label.to_lowercase().as_str())
            {
                *hits = hits.saturating_add(1)
            } else if pid == fid {
                *hits = 0
            }
            if id == 0 && (flag || *hits >= 5 || pid == last_id && last_id != 0 && pid == fid) {
                id = pid
            }
            if pid == fid && flag && pinned == 0 && TEST_ID.load(Ordering::Relaxed) == 0 {
                id = pid
            }
            if p.flags != 0
                && (idx % 60 == 0
                    || p.cpu >= 0.05
                    || p.read + p.write > 0
                    || gr >= 0.1
                    || pid == fid
                    || pid == id)
            {
                use std::fmt::Write;
                let _ = write!(&mut active, "{}:", pid);
                if p.flags & 2 > 0 {
                    let _ = write!(&mut active, "{:.2}", p.cpu);
                }
                active.push(':');
                if p.flags & 1 > 0 {
                    let _ = write!(&mut active, "{mem}");
                }
                active.push(':');
                if p.flags & 4 > 0 {
                    let _ = write!(&mut active, "{}:{}", p.read, p.write);
                } else {
                    active.push(':')
                }
                active.push(':');
                if !gpu_pct.is_empty() {
                    let _ = write!(&mut active, "{gr:.1}");
                }
                active.push('|');
            }
            if p.flags > 0 || gr > 0. {
                top.push((label.clone(), p.cpu, mem, gr))
            }
            apps.insert(pid, label);
        }
        if (rotated || idx % 60 == 0) && idx > 0 {
            changes.insert(0, "INVENTARIO".into());
        }
        if n >= 0 {
            for (pid, label) in &prev {
                if !apps.contains_key(pid) {
                    changes.push(format!("-{pid}:{label}"));
                    stable.remove(pid);
                }
            }
            prev = apps;
        }
        let is_lol = prev
            .get(&id)
            .is_some_and(|n| n.eq_ignore_ascii_case("League of Legends.exe"));
        if id != last_id {
            league = game::League::default();
        }
        if is_lol && (idx % 5 == 0 || id != last_id) {
            league.discover(false)
        }
        let riot = if is_lol {
            league.poll()
        } else {
            Default::default()
        };
        if !riot[4].is_empty() {
            err.push(format!("LoL {}", riot[4]))
        }
        let tracked = if recording && (is_lol || check || pinned == id) {
            id
        } else {
            0
        };
        if tracked != etw.pid {
            etw.switch(tracked);
            if tracked != 0 && etw.kernel {
                unsafe {
                    etw.rundown();
                }
            }
        }
        game::PID.store(if recording { id } else { 0 }, Ordering::Relaxed);
        if id != last_id {
            frames::TARGET.store(id, Ordering::Relaxed);
            last_id = id
        }
        err.extend(alert(ms, 0.));
        if fresh {
            err.push("Inicio del registro".into())
        }
        if !ev.is_empty() {
            err.push("EVENTO_SISTEMA".into())
        }
        if !ssd[1].is_empty() && ssd[1] != "0" {
            err.push("ALERTA_NVME".into())
        }
        if num(&ad[0]) >= 90. {
            err.push("GPU_90C".into())
        }
        if stats[1] >= 95. {
            err.push("RAM_95".into())
        }
        let mark = std::mem::take(&mut *MARK.lock().unwrap());
        if !mark.is_empty()
            || !riot[4].is_empty()
            || ms > 1600
            || err.iter().any(|e| e == "SIN_FRAMES")
        {
            after = 5;
        }
        if !mark.is_empty() {
            err.push(format!("MARCA_{mark}"))
        }
        let stop = STOP.load(Ordering::Relaxed);
        if stop {
            err.push("CIERRE".into())
        }
        let mut leaders = vec![];
        for col in [2, 3, 1] {
            let val = |a: &(String, f64, u64, f64)| match col {
                1 => a.1,
                2 => a.2 as f64,
                _ => a.3,
            };
            if col == 1 {
                top.sort_unstable_by(|a, b| b.1.total_cmp(&a.1))
            }
            let lead = top
                .iter()
                .max_by(|a, b| val(a).total_cmp(&val(b)))
                .filter(|x| val(x) > 0.)
                .map(|x| format!("{} {:.2}", x.0, val(x)))
                .unwrap_or_default();
            leaders.push(lead)
        }
        let ct = unsafe { metrics::core_temp() };
        let mut extra_cpu = cpu_extra.clone();
        if !ct[0].is_empty() {
            extra_cpu[0] = ct[0].clone();
        }
        let base = disk[5].clone();
        let mut perf = unsafe { extra.poll(num(&base).max(0.), id) };
        let actual = perf.remove(0);
        let mut v = vec![when.clone(), ms.to_string(), err.join("|")];
        v.extend(stats.iter().map(|v| {
            if *v >= 0. {
                format!("{v:.2}")
            } else {
                String::new()
            }
        }));
        v.push(gpu_pct);
        v.extend(ad);
        v.extend(ssd.clone());
        v.extend(disk);
        v.extend(rate);
        v.extend(NET.lock().unwrap().clone().unwrap_or_default());
        v.push(prev.get(&fid).cloned().unwrap_or_default());
        v.push(prev.get(&id).cloned().unwrap_or_default());
        v.resize(39, String::new());
        v.push(n.to_string());
        v.extend(own);
        v.extend([
            leaders[2].clone(),
            leaders[0].clone(),
            leaders[1].clone(),
            changes.join("|"),
            active,
            ev,
            if id == 0 {
                String::new()
            } else {
                frames::STATUS.lock().unwrap().clone()
            },
        ]);
        v.extend(extra_cpu);
        v.push(
            if v[49].is_empty() {
                "CPU_sin_sensor"
            } else {
                if !ct[0].is_empty() {
                    "Core Temp"
                } else {
                    "HWiNFO"
                }
            }
            .into(),
        );
        v[23] = actual;
        v.extend([ct[3].clone(), ct[1].clone(), ct[2].clone(), base]);
        v.extend(perf);
        v.extend(metrics::WAN.lock().unwrap().clone());
        v.extend(riot);
        let et = etw.collect();
        v.extend(et);
        let proc = buff[..n.max(0) as usize].iter().find(|p| p.pid == id);
        v.push(
            proc.and_then(|p| p.faults)
                .map(|f| f.to_string())
                .unwrap_or_default(),
        );
        v.push(
            proc.filter(|p| p.flags & 1 != 0)
                .map(|p| format!("{:.1}", p.private as f64 / 1048576.))
                .unwrap_or_default(),
        );
        v.push(faults);
        v.push(if after > 0 && recording && id != 0 {
            let mut data = game::burst();
            if after < 5 {
                data = data
                    .split('|')
                    .rev()
                    .take(10)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("|")
            }
            after -= 1;
            data
        } else {
            String::new()
        });
        v.push(
            adl.as_ref()
                .map(|a| unsafe { a.power() })
                .unwrap_or_default(),
        );
        v.push(
            if !is_lol {
                "Sin partida"
            } else if v[73].is_empty() {
                "Esperando registro de Riot"
            } else {
                "Riot / netstats"
            }
            .into(),
        );
        if (fresh || idx % 60 == 0) && session::ACTIVE.lock().unwrap().is_some() {
            let mut free = 0;
            unsafe {
                if windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                    w(&path.parent().unwrap().to_string_lossy()).as_ptr(),
                    &mut free,
                    null_mut(),
                    null_mut(),
                ) != 0
                    && free < 1073741824
                {
                    return Err(io::Error::other("Queda menos de 1 GB libre"));
                }
            }
        }
        if check
            && idx
                == if TEST_ID.load(Ordering::Relaxed) == 0 {
                    10
                } else {
                    59
                }
        {
            session::save()
        }
        let saving = stop
            || session::ACTIVE
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|s| s.saving);
        let burst = if recording && id != 0 {
            game::burst()
        } else {
            String::new()
        };
        line.queue.push_back(timeline::Row {
            pid: id,
            begin,
            end: boundary,
            v,
            at: last,
            burst,
        });
        if saving && id != 0 && !stop {
            thread::sleep(Duration::from_millis(3000));
            last = Instant::now();
            boundary = frames::now();
        }
        let live = line.queue.back().unwrap().v.clone();
        let mut v = Vec::new();
        while !line.queue.is_empty()
            && (saving || line.queue.len() > 3 || line.queue.iter().all(|x| x.pid == 0))
        {
            let row = line.queue.pop_front().unwrap();
            v = line.finish(row);
            view.bytes = session::record(&v, stop, check, line.queue.is_empty())?;
            if v[2].contains("TIRON_") || v[2].contains("PAUSA_FRAME_") {
                view.alerts
                    .push_front(format!("{}   {} ms   ·   {}", &v[0][11..19], v[35], v[99]));
                view.alerts.truncate(5)
            }
        }
        let mut display = live;
        if !v.is_empty() && display[31] == v[31] {
            display[32..39].clone_from_slice(&v[32..39]);
        }
        let mut v = display;

        if !err.is_empty() {
            view.alerts
                .push_front(format!("{}   {}", &when[11..19], err.join(" ")));
            view.alerts.truncate(5)
        }
        view.plot
            .push_back([stats[0] as f32, stats[1] as f32, num(&v[6]) as f32]);
        if view.plot.len() > 90 {
            view.plot.pop_front();
        }
        top.truncate(5);
        view.top = top;

        rotated = check && view.bytes >= 15000;
        v[46].clear();
        v[45].clear();
        v[85].clear();
        v[86].clear();
        view.v = v;
        *STATE.lock().unwrap() = Some(view.clone());
        idx += 1;
        if stop
            || check
                && idx
                    >= if TEST_ID.load(Ordering::Relaxed) == 0 {
                        11
                    } else {
                        60
                    }
        {
            break;
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--test-session") && std::env::var_os("PULSE_TEST_DIR").is_none() {
        std::env::set_var(
            "PULSE_TEST_DIR",
            std::env::temp_dir().join(format!("Pulse-Test-{}", std::process::id())),
        );
    }
    let check =
        args.iter().any(|s| s == "--test-session") && std::env::var_os("PULSE_TEST_DIR").is_some();
    if !check {
        std::env::remove_var("PULSE_TEST_DIR");
    }
    if check {
        TEST_ID.store(
            args.last().and_then(|x| x.parse().ok()).unwrap_or(0),
            Ordering::Relaxed,
        )
    }
    let _guard = if !check {
        unsafe {
            let guard = windows_sys::Win32::System::Threading::CreateMutexW(
                null(),
                0,
                w("Local\\Pulse07One").as_ptr(),
            );
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let h = FindWindowW(w("Pulse07Panel").as_ptr(), null());
                if !h.is_null() {
                    ShowWindow(h, SW_RESTORE);
                    SetForegroundWindow(h);
                }
                return;
            }
            guard
        }
    } else {
        null_mut()
    };
    thread::spawn(network);
    thread::spawn(metrics::internet);
    thread::spawn(game::fast);
    let frame = thread::spawn(frames::run);
    if check {
        session::begin(true);
        if TEST_ID.load(Ordering::Relaxed) == 0 {
            *MARK.lock().unwrap() = stamp();
        }
        if let Err(e) = monitor(true) {
            let _ = fs::write(path().with_extension("err"), e.to_string());
        } else {
            let _ = log::archive(&path(), &path().with_file_name("Pulse-IA.zip"));
            unsafe { ui::preview() }
        }
    } else {
        if args.iter().any(|x| x == "--continue-session") {
            let _ = fs::create_dir_all(path().parent().unwrap());
            session::begin(false);
        }
        let worker = thread::spawn(|| {
            if let Err(e) = monitor(false) {
                *NOTE.lock().unwrap() = format!("Registro detenido: {e}");
                FAILED.store(true, Ordering::Relaxed);
            }
        });
        unsafe { ui::run(args.iter().any(|s| s == "--tray")) };
        STOP.store(true, Ordering::Relaxed);
        let _ = worker.join();
    }
    STOP.store(true, Ordering::Relaxed);
    let _ = frame.join();
}
static FAILED: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn pause() {
        assert_eq!(alert(1750, 300.).len(), 2);
        assert!(alert(1000, 16.7).is_empty());
    }
}
