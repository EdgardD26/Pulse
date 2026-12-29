use super::*;
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub pid: u32,
    pub chain: u64,
    pub q: i64,
    pub receive: i64,
    pub ms: f64,
    pub api: f64,
    pub render: f64,
    pub display: f64,
    pub dropped: bool,
    pub sync: i8,
    pub tear: i8,
    pub mode: &'static str,
}
pub fn now() -> i64 {
    let mut x = 0;
    unsafe {
        windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut x);
    }
    x
}
pub fn hz() -> i64 {
    static H: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *H.get_or_init(|| {
        let mut x = 0;
        unsafe {
            windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut x);
        }
        x.max(1)
    })
}
pub fn millis(t: i64) -> f64 {
    t as f64 * 1000. / hz() as f64
}
pub static TARGET: AtomicU32 = AtomicU32::new(0);
pub static FRAMES: Mutex<VecDeque<Frame>> = Mutex::new(VecDeque::new());
pub static LOST: AtomicU32 = AtomicU32::new(0);
pub static STATUS: Mutex<String> = Mutex::new(String::new());
pub fn game(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "league of legends.exe"
            | "valorant-win64-shipping.exe"
            | "cs2.exe"
            | "dota2.exe"
            | "fortniteclient-win64-shipping.exe"
            | "r5apex.exe"
            | "gta5.exe"
            | "gta5_enhanced.exe"
            | "overwatch.exe"
            | "rocketleague.exe"
            | "eldenring.exe"
            | "cod.exe"
            | "tslgame.exe"
            | "marvel-win64-shipping.exe"
            | "marvelrivals.exe"
            | "robloxplayerbeta.exe"
            | "cyberpunk2077.exe"
            | "helldivers2.exe"
            | "destiny2.exe"
            | "starrail.exe"
            | "genshinimpact.exe"
            | "fivem.exe"
            | "minecraft.windows.exe"
            | "bf6.exe"
    )
}
pub fn parse(line: &str) -> Option<Frame> {
    let mut a = line.trim_end().rsplitn(16, ',').map(str::trim);
    let q = a.next()?.parse::<i64>().ok()?;
    let _ = a.next()?;
    let display = a.next()?.parse().unwrap_or(-1.);
    let render = a.next()?.parse().unwrap_or(-1.);
    let mode = match a.next()? {
        "Hardware: Independent Flip" => "Directa",
        "Hardware: Legacy Flip" => "Exclusiva",
        "Composed: Flip" => "Compuesta",
        "Hardware Composed: Independent Flip" => "MPO",
        "Composed: Copy with GPU GDI" => "Copia GPU",
        "Composed: Copy with CPU GDI" => "Copia CPU",
        "Hardware: Legacy Copy to front buffer" => "Copia directa",
        _ => "Otro",
    };
    let tear = a.next()?.parse().unwrap_or(-1);
    let ms = a.next()?.parse::<f64>().ok()?;
    let api = a.next()?.parse().unwrap_or(-1.);
    let _ = a.next()?;
    let dropped = a.next()? == "1";
    let _ = a.next()?;
    let sync = a.next()?.parse().unwrap_or(-1);
    let _ = a.next()?;
    let chain = u64::from_str_radix(a.next()?.trim_start_matches("0x"), 16).ok()?;
    let pid = a.next()?.parse().ok()?;
    let receive = now();
    if !(ms > 0. && ms < 120000. && q > 0 && q <= receive + hz() / 10) {
        return None;
    }
    Some(Frame {
        pid,
        chain,
        q,
        receive,
        ms,
        api,
        render,
        display,
        dropped,
        sync,
        tear,
        mode,
    })
}
pub fn lows(v: &mut [f64]) -> [String; 2] {
    let n = v.len();
    [100, 1000].map(|d| {
        if n < d {
            return String::new();
        }
        let k = n.div_ceil(d);
        v.select_nth_unstable_by(k - 1, |a, b| b.total_cmp(a));
        format!("{:.1}", 1000. * k as f64 / v[..k].iter().sum::<f64>())
    })
}
pub fn summarize(v: &mut [f64]) -> [String; 6] {
    let mut r: [String; 6] = Default::default();
    let n = v.len();
    if n == 0 {
        return r;
    }
    v.sort_unstable_by(|a, b| b.total_cmp(a));
    let fps = |k: usize| format!("{:.1}", 1000. * k as f64 / v[..k].iter().sum::<f64>());
    r[0] = fps(n);
    if n >= 100 {
        r[1] = fps(n.div_ceil(100))
    }
    if n >= 1000 {
        r[2] = fps(n.div_ceil(1000))
    }
    r[3] = format!("{:.1}", v[0]);
    r[4] = v
        .iter()
        .take_while(|x| **x > (2. * v[n / 2]).max(33.33))
        .count()
        .to_string();
    r[5] = n.to_string();
    r
}
pub fn run() {
    let exe = PathBuf::from(r"C:\Program Files\AMD\CNext\CNext\PresentMon-x64.exe");
    let session = format!("Pulse09_{}", std::process::id());
    while !STOP.load(Ordering::Relaxed) {
        let id = TARGET.load(Ordering::Relaxed);
        if id == 0 {
            thread::sleep(Duration::from_millis(450));
            continue;
        }
        let proc = Command::new(&exe)
            .args([
                "-session_name",
                &session,
                "-process_id",
                &id.to_string(),
                "-no_top",
                "-output_stdout",
                "-qpc_time",
                "-terminate_on_proc_exit",
                "-timed",
                "3600",
                "-terminate_after_timed",
            ])
            .creation_flags(0x08000000)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = proc else {
            *STATUS.lock().unwrap() = "PresentMon no disponible".into();
            thread::sleep(Duration::from_secs(3));
            continue;
        };
        let out = child.stdout.take().unwrap();
        let started = Instant::now();
        *STATUS.lock().unwrap() = "Esperando fotogramas".into();

        let t = thread::spawn(move || {
            let mut reader = io::BufReader::new(out);
            let mut line = String::with_capacity(350);
            loop {
                line.clear();
                if !matches!(reader.read_line(&mut line),Ok(n) if n>0) {
                    break;
                }
                if let Some(f) = parse(&line) {
                    if f.pid != id {
                        continue;
                    }
                    let mut buf = FRAMES.lock().unwrap();
                    if buf.len() >= 20000 {
                        buf.pop_front();
                        LOST.fetch_add(1, Ordering::Relaxed);
                    }
                    buf.push_back(f);
                }
            }
        });
        while matches!(child.try_wait(), Ok(None)) {
            if STOP.load(Ordering::Relaxed) || TARGET.load(Ordering::Relaxed) != id {
                let _ = Command::new(&exe)
                    .args(["-session_name", &session, "-terminate_existing"])
                    .creation_flags(0x08000000)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                for _ in 0..10 {
                    if !matches!(child.try_wait(), Ok(None)) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(80));
                }
                let _ = child.kill();
                break;
            }
            thread::sleep(Duration::from_millis(350));
        }
        let _ = child.wait();
        let _ = t.join();
        if started.elapsed().as_secs() < 4 && TARGET.load(Ordering::Relaxed) == id {
            *STATUS.lock().unwrap() = "Sin acceso a fotogramas".into();
            for _ in 0..20 {
                if STOP.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(Duration::from_millis(200));
            }
        } else {
            *STATUS.lock().unwrap() = String::new();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interval() {
        let f = parse(
            "game.exe,42,0x1,DXGI,0,0,0,0.2,0.3,16.7,1,Hardware: Independent Flip,2,3,4,12345",
        )
        .unwrap();
        assert_eq!((f.q, f.pid, f.ms, f.mode), (12345, 42, 16.7, "Directa"));
        assert!(parse("header").is_none())
    }
    #[test]
    fn low_equivalence() {
        let mut v: Vec<f64> = (0..13001).map(|i| ((i * 53) % 235 + 1) as f64).collect();
        let low = lows(&mut v);
        let real = summarize(&mut v);
        assert_eq!(low, real[1..3]);
    }
    #[test]
    fn freeze() {
        let mut v = vec![10.; 1000];
        v[10] = 400.;
        let r = summarize(&mut v);
        assert_eq!(r[3], "400.0");
        assert_eq!(r[4], "1");
        assert_eq!(r[2], "2.5");
    }
    #[test]
    fn match_game() {
        assert!(game("League of Legends.exe"));
        assert!(!game("LeagueClient.exe"));
    }
}
