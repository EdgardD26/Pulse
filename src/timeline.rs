use super::*;
use frames::{hz, millis, Frame};
pub struct Row {
    pub v: Vec<String>,
    pub pid: u32,
    pub begin: i64,
    pub end: i64,
    pub at: Instant,
    pub burst: String,
}
#[derive(Default)]
pub struct Timeline {
    pub queue: VecDeque<Row>,
    prev: Option<Frame>,
    window: VecDeque<(Instant, Vec<f64>)>,
    after: u8,
}
fn focus(samples: &VecDeque<(i64, u32)>, pid: u32, q: i64) -> &'static str {
    let mut last = q - hz();
    let mut n = 0;
    let mut gaps = false;
    for &(t, p) in samples.iter().filter(|(t, _)| (*t - q).abs() <= hz()) {
        if p != 0 && p != pid {
            return "Cambio o segundo plano";
        }
        if p == 0 || t - last > hz() / 4 {
            gaps = true
        }
        last = t;
        n += 1
    }
    if gaps || n < 15 || last < q + hz() * 3 / 4 {
        "Incierto"
    } else {
        "Estable"
    }
}
fn take(buf: &mut VecDeque<Frame>, pid: u32, begin: i64, end: i64) -> (Vec<Frame>, usize) {
    let mut out = Vec::new();
    let mut late = 0;
    buf.retain(|f| {
        if f.q > end {
            return true;
        }
        if f.pid == pid {
            if f.q > begin {
                out.push(*f)
            } else {
                late += 1
            }
        }
        false
    });
    if !out.is_empty() {
        let mut counts = HashMap::new();
        for f in &out {
            *counts.entry(f.chain).or_insert(0usize) += 1
        }
        let chain = counts.into_iter().max_by_key(|&(k, n)| (n, k)).unwrap().0;
        out.retain(|f| f.chain == chain);
        out.sort_unstable_by_key(|f| f.q);
    }
    (out, late)
}
fn metric(x: f64) -> String {
    if x >= 0. && x.is_finite() {
        format!("{x:.2}")
    } else {
        String::new()
    }
}
fn tag(v: &mut [String], s: &str) {
    if !v[2].is_empty() {
        v[2].push('|')
    }
    v[2].push_str(s)
}
impl Timeline {
    pub fn finish(&mut self, mut row: Row) -> Vec<String> {
        let v = &mut row.v;
        let pid = row.pid;
        v.resize(112, String::new());
        v[109] = hz().to_string();
        let (fs, late) = take(&mut frames::FRAMES.lock().unwrap(), pid, row.begin, row.end);
        if pid == 0 {
            self.prev = None;
            self.window.clear();
            self.after = 0;
            return row.v;
        }
        v[89] = pid.to_string();
        v[95] = late.to_string();
        v[96] = frames::LOST.swap(0, Ordering::Relaxed).to_string();
        if late > 0 {
            tag(v, "ENTREGA_TARDIA")
        }
        if self
            .prev
            .is_some_and(|p| p.pid != pid || fs.first().is_some_and(|f| p.chain != f.chain))
        {
            self.prev = None;
            self.window.clear();
            self.after = 0;
        }
        let mut vals: Vec<_> = fs.iter().map(|f| f.ms).collect();
        let mut summary = frames::summarize(&mut vals);
        while self
            .window
            .front()
            .is_some_and(|x| row.at.duration_since(x.0).as_secs() >= 60)
        {
            self.window.pop_front();
        }
        if !vals.is_empty() {
            self.window.push_back((row.at, vals));
            let mut all = self
                .window
                .iter()
                .flat_map(|x| x.1.iter().copied())
                .collect::<Vec<_>>();
            let low = frames::lows(&mut all);
            summary[1].clone_from(&low[0]);
            summary[2].clone_from(&low[1]);
            v[48] = "Capturando QPC".into();
        } else if v[48].is_empty() || v[48].starts_with("Esperando") {
            v[48] = "Sin muestras QPC en intervalo".into();
            if self.prev.is_some() {
                tag(v, "HUECO_CAPTURA")
            }
        }
        v[32..38].clone_from_slice(&summary);
        if let Some(x) = v[56]
            .split('|')
            .filter_map(|s| s.parse::<f64>().ok())
            .max_by(f64::total_cmp)
        {
            v[108] = format!("{x:.1}")
        }
        if let Some((i, f)) = fs
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.ms.total_cmp(&b.1.ms))
        {
            v[90] = f.mode.into();
            v[91] = f.sync.to_string();
            v[92] = f.tear.to_string();
            v[93] = fs.iter().filter(|f| f.dropped).count().to_string();
            v[94] = metric(millis(fs.iter().map(|f| f.receive - f.q).max().unwrap()));
            if f.ms >= 33.33 {
                self.after = 3;
                let prev = if i > 0 { Some(fs[i - 1]) } else { self.prev }
                    .filter(|p| (millis(f.q - p.q) - f.ms).abs() < 2.);
                let start = f.q - (f.ms * hz() as f64 / 1000.) as i64;
                let t = &v[0];
                let ms = t[11..13].parse::<i64>().unwrap_or(0) * 3600000
                    + t[14..16].parse::<i64>().unwrap_or(0) * 60000
                    + t[17..19].parse::<i64>().unwrap_or(0) * 1000
                    + t[20..23].parse::<i64>().unwrap_or(0);
                let tm = (ms - millis(row.end - f.q).round() as i64).rem_euclid(86400000);
                v[38] = format!(
                    "{:02}:{:02}:{:02}.{:03}",
                    tm / 3600000,
                    tm / 60000 % 60,
                    tm / 1000 % 60,
                    tm % 1000
                );
                v[97] = f.q.to_string();
                v[98] = metric(millis(row.end - f.q));
                let state = focus(&game::FOCUS.lock().unwrap(), pid, f.q);
                v[99] = state.into();
                v[103] = metric(f.api);
                v[104] = metric(f.render);
                let mut why = Vec::new();
                if state == "Estable" {
                    why.push("Foco estable")
                } else {
                    why.push(state)
                }
                if let Some(p) = prev {
                    v[100] = metric(p.api);
                    v[101] = metric(p.render);
                    v[102] = metric(p.display);
                    if p.api >= f.ms * 0.5 {
                        why.push("Espera en Present anterior")
                    }
                    if p.render >= f.ms * 0.75 {
                        why.push("Render previo prolongado")
                    }
                    if p.mode != f.mode {
                        why.push("Cambio de modo")
                    }
                }
                if v[78] == "ETW + DPC" {
                    let slow = trace::slow(start, f.q);
                    v[110] = slow[0].to_string();
                    v[111] = slow[1].to_string();
                    if slow[0] > 0 || slow[1] > 0 {
                        why.push("DPC/ISR durante el cuadro")
                    }
                }
                if v[78] == "ETW" || v[78] == "ETW + DPC" {
                    v[105] = trace::nearby(pid, start - hz() / 10, f.q);
                    if !v[105].is_empty() {
                        why.push("Lecturas cercanas")
                    } else {
                        v[105] = "Sin lecturas observadas".into()
                    }
                }
                if num(&v[108]) >= 95. {
                    why.push("Hilo logico >=95%")
                }
                if num(&v[6]) >= 95. {
                    why.push("Motor 3D >=95%")
                }
                if num(&v[20]) >= 10. {
                    why.push("Latencia de disco >=10ms")
                }
                if num(&v[81]) >= 1000. || num(&v[82]) >= 1000. {
                    why.push("DPC o ISR >=1ms")
                }
                if why.len() == 1 {
                    why.push("Sin indicio adicional")
                }
                v[106] = why.join("|");
                v[107] = fs[i.saturating_sub(5)..(i + 4).min(fs.len())]
                    .iter()
                    .map(|x| {
                        format!(
                            "{:+.2},{:.2},{:.2},{:.2},{}",
                            millis(x.q - f.q),
                            x.ms,
                            x.api,
                            x.render,
                            x.mode
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("|");
                let label = if f.ms >= 250. { "PAUSA_FRAME" } else { "TIRON" };
                tag(
                    v,
                    &format!(
                        "{label}_{:.1}ms_{}",
                        f.ms,
                        match state {
                            "Estable" => "FOCO_ESTABLE",
                            "Incierto" => "FOCO_INCIERTO",
                            _ => "CAMBIO_O_FONDO",
                        }
                    ),
                );
            }
            self.prev = fs.last().copied();
        }
        if self.after > 0 {
            if v[86].is_empty() {
                v[86] = row.burst
            }
            self.after -= 1;
        }
        row.v
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn frame(q: i64) -> Frame {
        Frame {
            pid: 7,
            q,
            receive: 4000,
            ms: 5.,
            ..Default::default()
        }
    }
    #[test]
    fn delayed_batch() {
        let mut q = VecDeque::from([
            frame(2001),
            frame(999),
            frame(1000),
            frame(1001),
            frame(2000),
        ]);
        let (a, n) = take(&mut q, 7, 0, 1000);
        assert_eq!((a.len(), n, a[1].q), (2, 0, 1000));
        assert_eq!(take(&mut q, 7, 1000, 2000).0.len(), 2);
        assert_eq!(q.len(), 1)
    }
    #[test]
    fn late_not_moved() {
        let mut q = VecDeque::from([frame(1), frame(1002)]);
        let (a, n) = take(&mut q, 7, 1000, 2000);
        assert_eq!((a.len(), n), (1, 1))
    }
    #[test]
    fn primary_chain() {
        let mut f = frame(12);
        f.chain = 2;
        let mut q = VecDeque::from([f, frame(13), frame(14)]);
        assert_eq!(take(&mut q, 7, 0, 20).0.len(), 2)
    }
    #[test]
    fn stable_peak() {
        let h = hz();
        let q = h * 10;
        let mut previous = frame(q - h / 10);
        previous.api = 84.;
        let mut peak = frame(q);
        peak.ms = 100.;
        peak.receive = q + h * 2;
        frames::FRAMES.lock().unwrap().extend([previous, peak]);
        game::FOCUS
            .lock()
            .unwrap()
            .extend((0..21).map(|i| (q - h + i * h / 10, 7)));
        let mut v = vec![String::new(); 89];
        v[0] = "2026-12-25 17:00:01.000".into();
        let out = Timeline::default().finish(Row {
            v,
            pid: 7,
            begin: q - h / 2,
            end: q + h / 2,
            at: Instant::now(),
            burst: "test".into(),
        });
        assert_eq!(out.len(), log::HEADER.split(';').count());
        assert_eq!(out[38], "17:00:00.500");
        assert_eq!(out[99], "Estable");
        assert!(out[106].contains("Present anterior"));
        assert_eq!(out[86], "test");
    }
    #[test]
    fn focus_gap() {
        let mut q = (0..21).map(|i| (i * hz() / 10, 7)).collect::<VecDeque<_>>();
        assert_eq!(focus(&q, 7, hz()), "Estable");
        q[8].1 = 8;
        assert_eq!(focus(&q, 7, hz()), "Cambio o segundo plano");
        q.truncate(4);
        assert_eq!(focus(&q, 7, hz()), "Incierto")
    }
}
