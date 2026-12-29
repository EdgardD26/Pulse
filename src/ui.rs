use super::*;
use windows_sys::Win32::{
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Registry::*},
    UI::{Input::KeyboardAndMouse::*, Shell::*},
};
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VSB: &str = r"Software\HWiNFO64\VSB";
fn reg(key: &str, name: &str) -> Option<String> {
    unsafe {
        let mut b = [0u16; 512];
        let mut n = 1024;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            w(key).as_ptr(),
            w(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            b.as_mut_ptr().cast(),
            &mut n,
        ) == 0
            && n >= 2
        {
            Some(String::from_utf16_lossy(&b[..n as usize / 2 - 1]))
        } else {
            None
        }
    }
}
pub fn extra() -> [String; 2] {
    let mut data: [String; 2] = Default::default();
    for i in 0..128 {
        let Some(label) = reg(VSB, &format!("Label{i}")) else {
            if i > 1 {
                break;
            }
            continue;
        };
        let l = label.to_lowercase();
        let key = if l.contains("tctl/tdie") || l == "cpu die (average)" {
            0
        } else if l.contains("cpu core voltage") || l.contains("cpu vcore") {
            1
        } else {
            continue;
        };
        if let Some(value) = reg(VSB, &format!("Value{i}")) {
            if let Ok(v) = value
                .replace(',', ".")
                .trim()
                .split(|c: char| !c.is_ascii_digit() && c != '.')
                .next()
                .unwrap_or("")
                .parse::<f64>()
            {
                if (key == 0 && (1.0..=125.0).contains(&v))
                    || (key == 1 && (0.1..=2.0).contains(&v))
                {
                    data[key] = v.to_string()
                }
            }
        }
    }
    data
}
pub fn startup(enable: bool) -> bool {
    unsafe {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let command = w(&format!("\"{}\" --tray", exe.display()));
        if enable {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                w(RUN).as_ptr(),
                w("Pulse07").as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            ) == 0
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, w(RUN).as_ptr(), w("Pulse07").as_ptr()) == 0
        }
    }
}
static AUTO: AtomicBool = AtomicBool::new(false);
static EXPORTING: AtomicBool = AtomicBool::new(false);
static TAB: AtomicU32 = AtomicU32::new(0);
const BG: u32 = 0x15110e;
const CARD: u32 = 0x221c18;
const PANEL: u32 = 0x342e28;
const MINT: u32 = 0xc4ed62;
const TXT: u32 = 0xf9f7f2;
const DIM: u32 = 0xc1afa0;
const GOLD: u32 = 0x72caff;
const PURPLE: u32 = 0xffa9bf;
struct Paint(HDC);
impl Paint {
    unsafe fn rect(&self, x: i32, y: i32, width: i32, height: i32, color: u32, r: i32) {
        let brush = CreateSolidBrush(color);
        let prev = SelectObject(self.0, brush);
        let pen = SelectObject(self.0, GetStockObject(NULL_PEN));
        RoundRect(self.0, x, y, x + width, y + height, r, r);
        SelectObject(self.0, prev);
        SelectObject(self.0, pen);
        DeleteObject(brush);
    }
    unsafe fn text(&self, x: i32, y: i32, width: i32, size: i32, color: u32, s: &str, bold: bool) {
        let font = CreateFontW(
            -size,
            0,
            0,
            0,
            if bold { 600 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            w("Segoe UI").as_ptr(),
        );
        let old = SelectObject(self.0, font);
        SetTextColor(self.0, color);
        SetBkMode(self.0, 1);
        let mut r = RECT {
            left: x,
            top: y,
            right: x + width,
            bottom: y + size + 10,
        };
        DrawTextW(
            self.0,
            w(s).as_ptr(),
            -1,
            &mut r,
            DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(self.0, old);
        DeleteObject(font);
    }
    unsafe fn line(&self, x: i32, y: i32, u: i32, v: i32, c: u32, width: i32) {
        let pen = CreatePen(0, width, c);
        let old = SelectObject(self.0, pen);
        MoveToEx(self.0, x, y, null_mut());
        LineTo(self.0, u, v);
        SelectObject(self.0, old);
        DeleteObject(pen);
    }
    unsafe fn render(&self) {
        self.rect(0, 0, 1080, 702, BG, 0);
        for pair in [
            (25, 34, 36, 34),
            (36, 34, 43, 18),
            (43, 18, 50, 45),
            (50, 45, 58, 29),
            (58, 29, 64, 34),
            (64, 34, 74, 34),
        ] {
            self.line(pair.0, pair.1, pair.2, pair.3, MINT, 3)
        }
        self.text(85, 17, 124, 21, TXT, "P U L S E", true);
        self.text(192, 23, 140, 14, DIM, "0.9.0   /   RUST", true);
        let enabled = AUTO.load(Ordering::Relaxed);
        self.rect(674, 13, 178, 38, PANEL, 14);
        self.text(
            686,
            22,
            155,
            14,
            if enabled { MINT } else { DIM },
            if enabled {
                "Autoinicio: Sí"
            } else {
                "Autoinicio: No"
            },
            true,
        );
        self.rect(864, 13, 190, 38, PANEL, 14);
        self.text(881, 22, 166, 14, TXT, "Abrir carpeta del CSV", true);
        let (active, saving, label, elapsed) = {
            let state = session::ACTIVE.lock().unwrap();
            match state.as_ref() {
                Some(s) => {
                    let t = s.since.elapsed().as_secs();
                    (
                        true,
                        s.saving,
                        format!("Registrando desde las {}", &s.start[11..19]),
                        format!(
                            "{:02}:{:02}:{:02}    ·    {} muestras",
                            t / 3600,
                            (t / 60) % 60,
                            t % 60,
                            s.rows
                        ),
                    )
                }
                None => (
                    false,
                    false,
                    "Vista en vivo   ·   Sin registrar".to_string(),
                    String::new(),
                ),
            }
        };
        let note = NOTE.lock().unwrap().clone();
        let guard = STATE.lock().unwrap();
        let Some(view) = guard.as_ref() else {
            self.text(
                33,
                99,
                1000,
                20,
                MINT,
                if note.is_empty() {
                    "Leyendo sensores…"
                } else {
                    &note
                },
                true,
            );
            return;
        };
        let a = &view.v;
        let val = |i: usize, unit: &str| {
            if a[i].is_empty() {
                "N/D".into()
            } else {
                format!("{}{}", a[i], unit)
            }
        };
        let failed = FAILED.load(Ordering::Relaxed);
        let color = if failed {
            GOLD
        } else if active {
            MINT
        } else {
            DIM
        };
        self.rect(343, 27, 10, 10, color, 10);
        self.text(
            361,
            19,
            306,
            16,
            color,
            if failed {
                "Registro detenido"
            } else if saving {
                "Guardando…"
            } else {
                &label
            },
            true,
        );
        let tab = TAB.load(Ordering::Relaxed) as usize;
        let colors = [MINT, PURPLE, GOLD];
        let col = colors[tab];
        self.rect(25, 69, 1030, 230, CARD, 32);
        let k = [3, 4, 6][tab];
        let v = num(&a[k]);
        for i in 0..73 {
            let angle = (135. + i as f64 * 3.75).to_radians();
            let (s, c) = angle.sin_cos();
            let rad = if i % 9 == 0 { 73. } else { 80. };
            self.line(
                156 + (rad * c) as i32,
                187 + (rad * s) as i32,
                156 + (91. * c) as i32,
                187 + (91. * s) as i32,
                if (i as f64) < v * 0.73 { col } else { PANEL },
                3,
            );
        }
        let pct = if v < 0. {
            "—".into()
        } else {
            format!("{v:.0}%")
        };
        self.text(156 - 13 * pct.len() as i32, 152, 159, 45, TXT, &pct, true);
        self.text(124, 212, 130, 14, col, ["CPU", "RAM", "GPU 3D"][tab], true);
        self.line(284, 89, 284, 279, PANEL, 1);
        for i in 0..3 {
            let x = 313 + 133 * i as i32;
            self.rect(x, 86, 121, 35, if tab == i { PANEL } else { CARD }, 12);
            let n = num(&a[[3, 4, 6][i]]);
            self.text(
                x + 11,
                93,
                110,
                15,
                colors[i],
                &format!(
                    "{}    {}",
                    ["CPU", "RAM", "GPU"][i],
                    if n < 0. {
                        "—".into()
                    } else {
                        format!("{n:.0}%")
                    }
                ),
                true,
            );
        }
        let mx = view.plot.iter().map(|r| r[tab]).fold(-1f32, f32::max);
        self.text(
            770,
            94,
            267,
            14,
            DIM,
            &format!(
                "{} muestras     /     Pico  {}",
                view.plot.len(),
                if mx < 0. {
                    "—".into()
                } else {
                    format!("{mx:.1} %")
                }
            ),
            false,
        );
        for i in 0..5 {
            let y = 141 + i * 31;
            self.line(354, y, 1020, y, PANEL, 1);
            self.text(312, y - 9, 41, 13, DIM, &(100 - i * 25).to_string(), false);
        }
        let mut prev = None;
        for (i, p) in view.plot.iter().enumerate() {
            let x = 354 + (i * 666 / (view.plot.len().max(2) - 1)) as i32;
            if p[tab] < 0. {
                prev = None;
                continue;
            }
            let y = 265 - (p[tab] * 1.24) as i32;
            if let Some((u, v)) = prev {
                self.line(u, v, x, y, col, 2)
            }
            prev = Some((x, y));
        }
        if let Some((x, y)) = prev {
            self.rect(x - 4, y - 4, 9, 9, col, 9)
        }
        let tiles = [
            (
                "CPU",
                val(49, " °C"),
                format!("{}  ·  {}", val(52, " W"), val(23, " MHz")),
            ),
            (
                "Radeon",
                val(7, " °C"),
                format!("{}  ·  {}", val(87, " W"), val(66, " MB")),
            ),
            (
                "SSD NVMe",
                val(12, " °C"),
                format!("Desgaste {}", val(15, " %")),
            ),
            (
                "Internet",
                val(70, " ms"),
                format!("Router {}", val(27, " ms")),
            ),
            (
                "Juego",
                if a[31].is_empty() {
                    "Sin juego".into()
                } else if a[32].is_empty() {
                    "Sin FPS".into()
                } else {
                    val(32, " FPS")
                },
                if !a[73].is_empty() {
                    format!("LoL  ·  {}", val(73, " ms"))
                } else {
                    a[31].clone()
                },
            ),
        ];
        for (i, (title, value, detail)) in tiles.iter().enumerate() {
            let x = 25 + i as i32 * 208;
            self.rect(x, 312, 198, 106, CARD, 24);
            self.text(x + 15, 322, 170, 14, DIM, title, true);
            self.text(x + 15, 344, 170, 26, TXT, value, true);
            self.text(x + 15, 385, 172, 13, DIM, detail, false);
        }
        self.rect(25, 431, 541, 184, CARD, 26);
        self.text(43, 444, 242, 18, TXT, "Procesos por CPU", true);
        for (i, t) in ["CPU", "RAM", "GPU"].iter().enumerate() {
            self.text(280 + i as i32 * 93, 448, 85, 13, DIM, t, true)
        }
        for (i, (name, cpu, mem, gpu)) in view.top.iter().enumerate() {
            let y = 478 + i as i32 * 25;
            self.text(42, y, 220, 14, TXT, name, false);
            self.text(279, y, 85, 14, MINT, &format!("{cpu:.1}%"), false);
            self.text(372, y, 89, 14, PURPLE, &format!("{mem} MB"), false);
            self.text(
                466,
                y,
                84,
                14,
                GOLD,
                if a[6].is_empty() {
                    "—".into()
                } else {
                    format!("{gpu:.1}%")
                }
                .as_str(),
                false,
            );
        }
        self.rect(578, 431, 477, 184, CARD, 26);
        self.text(597, 444, 437, 18, TXT, "Últimos eventos", true);
        for (i, s) in view.alerts.iter().take(4).enumerate() {
            self.text(
                597,
                479 + i as i32 * 25,
                440,
                14,
                if i == 0 { MINT } else { DIM },
                s,
                false,
            );
        }
        self.text(
            597,
            583,
            432,
            13,
            DIM,
            &format!(
                "ETW {}   ·   DPC {}   ·   ISR {}",
                a[78],
                val(81, " µs"),
                val(82, " µs")
            ),
            false,
        );
        let can_start = !active && !failed;
        let can_save = active && !saving && !failed;
        for (x, width, title, enabled) in [
            (25, 155, "Registrar", can_start),
            (190, 155, "Guardar", can_save),
            (355, 155, "Marcar tirón", can_save),
        ] {
            let main = enabled && x != 355;
            self.rect(x, 630, width, 48, if main { MINT } else { PANEL }, 16);
            self.text(
                x + if x == 355 { 23 } else { 37 },
                642,
                width - 22,
                16,
                if main {
                    BG
                } else if enabled {
                    TXT
                } else {
                    DIM
                },
                title,
                true,
            );
        }
        let hint = if failed || !note.is_empty() {
            note.as_str()
        } else if active {
            "FPS con 3 s de margen. Ctrl + Alt + F8 marca un tirón."
        } else {
            "Pulsa Registrar para iniciar un nuevo CSV."
        };
        self.text(
            532,
            631,
            520,
            15,
            if active { MINT } else { TXT },
            if active {
                &elapsed
            } else if note.starts_with("Guardado") {
                "Registro finalizado"
            } else {
                "Solo monitorización en vivo"
            },
            true,
        );
        self.text(
            532,
            656,
            525,
            14,
            if failed { GOLD } else { DIM },
            hint,
            false,
        );
    }
}

fn mark() {
    if session::ACTIVE.lock().unwrap().is_none() {
        *NOTE.lock().unwrap() = "Pulsa Registrar antes de marcar un tirón.".into();
        return;
    }
    let ts = stamp();
    *NOTE.lock().unwrap() = format!("Marca solicitada a las {}", &ts[11..]);
    *MARK.lock().unwrap() = ts;
}
fn export() {
    if EXPORTING.swap(true, Ordering::SeqCst) {
        return;
    }
    *NOTE.lock().unwrap() = "Preparando ZIP…".into();
    thread::spawn(|| {
        let p = session::SAVED.lock().unwrap().clone().unwrap_or_else(path);
        let file = p.with_file_name("Pulse-IA.zip");
        let r = log::archive(&p, &file);
        *NOTE.lock().unwrap() = match r {
            Ok(()) => "Pulse-IA.zip guardado junto al CSV.".into(),
            Err(e) => format!("Error de exportación: {e}"),
        };
        EXPORTING.store(false, Ordering::SeqCst);
    });
}
unsafe fn open() {
    let dir = path();
    ShellExecuteW(
        null_mut(),
        w("open").as_ptr(),
        w(&dir.parent().unwrap().to_string_lossy()).as_ptr(),
        null(),
        null(),
        SW_SHOW,
    );
}
unsafe fn toggle() {
    let b = !AUTO.load(Ordering::Relaxed);
    if startup(b) {
        AUTO.store(b, Ordering::Relaxed);
    } else {
        *NOTE.lock().unwrap() = "No se pudo cambiar el inicio con Windows.".into()
    }
}
unsafe fn popup(h: HWND) {
    let menu = CreatePopupMenu();
    for (i, s) in [
        "Abrir Pulse",
        "Marcar tirón",
        "Abrir carpeta del CSV",
        "Exportar Pulse-IA.zip",
        "Cambiar inicio con Windows",
        "Salir y guardar si hay un registro activo",
        "Registrar",
        "Guardar",
    ]
    .iter()
    .enumerate()
    {
        AppendMenuW(menu, 0, i + 1, w(s).as_ptr());
    }
    let mut p = zeroed();
    GetCursorPos(&mut p);
    SetForegroundWindow(h);
    let id = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        p.x,
        p.y,
        0,
        h,
        null(),
    );
    DestroyMenu(menu);
    match id {
        1 => {
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
        }
        2 => mark(),
        3 => open(),
        4 => export(),
        5 => toggle(),
        7 => session::begin(false),
        8 => session::save(),
        6 => {
            if !EXPORTING.load(Ordering::SeqCst) {
                DestroyWindow(h);
            }
        }
        _ => {}
    }
}
unsafe fn tray(h: HWND, op: u32) -> bool {
    let mut n: NOTIFYICONDATAW = zeroed();
    n.cbSize = size_of::<NOTIFYICONDATAW>() as _;
    n.hWnd = h;
    n.uID = 7;
    n.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    n.uCallbackMessage = WM_APP + 7;
    n.hIcon = GetClassLongPtrW(h, GCLP_HICON) as HICON;
    let s = w("Pulse 0.9.0   |   Clic derecho para opciones");
    n.szTip[..s.len()].copy_from_slice(&s);
    Shell_NotifyIconW(op, &n) != 0
}
static RESTART: AtomicU32 = AtomicU32::new(0);
static TRAY: AtomicBool = AtomicBool::new(false);
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    if m != 0 && m == RESTART.load(Ordering::Relaxed) {
        TRAY.store(tray(h, NIM_ADD), Ordering::Relaxed);
        return 0;
    }
    match m {
        WM_CLOSE => {
            if TRAY.load(Ordering::Relaxed) {
                ShowWindow(h, SW_HIDE);
            } else {
                DestroyWindow(h);
            }
            0
        }
        WM_DESTROY => {
            tray(h, NIM_DELETE);
            UnregisterHotKey(h, 7);
            UnregisterHotKey(h, 8);
            PostQuitMessage(0);
            0
        }
        WM_HOTKEY => {
            if a == 8 {
                let mut pid = 0;
                GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
                if PIN.load(Ordering::Relaxed) != 0 {
                    PIN.store(0, Ordering::Relaxed);
                    *NOTE.lock().unwrap() = "Detección automática activa".into()
                } else if pid != 0 && pid != std::process::id() {
                    PIN.store(pid, Ordering::Relaxed);
                    *NOTE.lock().unwrap() =
                        format!("Captura fijada al PID {pid}. Ctrl + Alt + F9 para liberar.")
                }
            } else {
                mark()
            }
            0
        }
        x if x == WM_APP + 7 => {
            if b == WM_RBUTTONUP as isize {
                popup(h)
            } else if b == WM_LBUTTONUP as isize {
                ShowWindow(h, SW_RESTORE);
                SetForegroundWindow(h);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_TIMER => {
            if IsWindowVisible(h) != 0 && IsIconic(h) == 0 {
                InvalidateRect(h, null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            let mut r = zeroed();
            GetClientRect(h, &mut r);
            let x = (b as i32 & 65535) * 1080 / r.right.max(1);
            let y = ((b as i32 >> 16) & 65535) * 702 / r.bottom.max(1);
            match (x, y) {
                (674..=852, 13..=51) => toggle(),
                (864..=1055, 13..=51) => open(),
                (25..=180, 630..=678) => session::begin(false),
                (190..=345, 630..=678) => session::save(),
                (355..=510, 630..=678) => mark(),
                (313..=710, 86..=121) => TAB.store(((x - 313) / 133) as u32, Ordering::Relaxed),
                _ => {}
            }
            InvalidateRect(h, null(), 0);
            0
        }
        WM_PAINT => {
            let mut ps = zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r = zeroed();
            GetClientRect(h, &mut r);
            let mem = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, 1080, 702);
            let old = SelectObject(mem, bmp);
            Paint(mem).render();
            SetStretchBltMode(dc, HALFTONE);
            StretchBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, 1080, 702, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, m, a, b),
    }
}
pub unsafe fn run(hidden: bool) {
    AUTO.store(reg(RUN, "Pulse07").is_some(), Ordering::Relaxed);
    let module = GetModuleHandleW(null());
    let class = w("Pulse07Panel");
    let mut wc: WNDCLASSW = zeroed();
    wc.hInstance = module;
    wc.lpszClassName = class.as_ptr();
    wc.lpfnWndProc = Some(proc);
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    let mut rgba = [0xff151a20u32; 1024];
    for x in 2..30 {
        let y = match x {
            8..=12 => 16 - (x - 8) * 2,
            13..=19 => 8 + (x - 12) * 2,
            20..=23 => 22 - (x - 19) * 2,
            _ => 16,
        };
        for off in 0..3 {
            rgba[(31 - y - off) * 32 + x] = 0xff62edc4;
        }
    }
    wc.hIcon = CreateIcon(
        module,
        32,
        32,
        1,
        32,
        [0u8; 128].as_ptr(),
        rgba.as_ptr().cast(),
    );
    RegisterClassW(&wc);
    RESTART.store(
        RegisterWindowMessageW(w("TaskbarCreated").as_ptr()),
        Ordering::Relaxed,
    );
    let mut desktop: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut desktop as *mut RECT).cast(), 0);
    let scale = 1f32
        .min((desktop.right - desktop.left - 20) as f32 / 1080.)
        .min((desktop.bottom - desktop.top - 52) as f32 / 702.)
        .max(0.5);
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let mut r = RECT {
        left: 0,
        top: 0,
        right: (1080. * scale) as i32,
        bottom: (702. * scale) as i32,
    };
    AdjustWindowRect(&mut r, style, 0);
    let h = CreateWindowExW(
        0,
        class.as_ptr(),
        w("Pulse 0.9.0  •  Monitor de rendimiento").as_ptr(),
        style,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        r.right - r.left,
        r.bottom - r.top,
        null_mut(),
        null_mut(),
        module,
        null(),
    );
    if h.is_null() {
        return;
    }
    TRAY.store(tray(h, NIM_ADD), Ordering::Relaxed);
    if RegisterHotKey(h, 7, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x77) == 0 {
        *NOTE.lock().unwrap() = "Atajo ocupado. Usa Marcar tirón.".into()
    }
    RegisterHotKey(h, 8, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x78);
    SetTimer(h, 1, 1000, None);
    if !hidden || !TRAY.load(Ordering::Relaxed) {
        ShowWindow(h, SW_SHOWNORMAL);
    }
    let mut msg = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

pub unsafe fn preview() {
    let dc = CreateCompatibleDC(null_mut());
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = 40;
    info.bmiHeader.biWidth = 1080;
    info.bmiHeader.biHeight = 702;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut pixels = null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
    if pixels.is_null() {
        return;
    }
    let old = SelectObject(dc, bmp);
    Paint(dc).render();
    GdiFlush();
    let mut raw = b"BM".to_vec();
    raw.extend_from_slice(&(1080u32 * 702 * 4 + 54).to_le_bytes());
    raw.extend_from_slice(&[0, 0, 0, 0, 54, 0, 0, 0]);
    raw.extend_from_slice(std::slice::from_raw_parts(
        (&info as *const BITMAPINFO).cast::<u8>(),
        40,
    ));
    raw.extend_from_slice(std::slice::from_raw_parts(
        pixels.cast::<u8>(),
        1080 * 702 * 4,
    ));
    let _ = fs::write(path().with_file_name("panel.bmp"), raw);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
}
