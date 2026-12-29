use super::*;
pub struct Session {
    pub file: PathBuf,
    pub start: String,
    pub since: Instant,
    pub rows: u64,
    pub saving: bool,
    pub end: String,
}
pub static ACTIVE: Mutex<Option<Session>> = Mutex::new(None);
pub static SAVED: Mutex<Option<PathBuf>> = Mutex::new(None);
pub fn begin(test: bool) {
    let mut state = ACTIVE.lock().unwrap();
    if state.is_some() || FAILED.load(Ordering::Relaxed) {
        return;
    }
    let start = stamp();
    let file = if test {
        path()
    } else {
        path().with_file_name(format!("Pulse-{}.csv", start.replace([':', ' ', '.'], "-")))
    };
    if !test {
        if let Err(e) = File::create_new(&file) {
            *NOTE.lock().unwrap() = format!("No se pudo iniciar: {e}");
            return;
        }
    }
    *state = Some(Session {
        file,
        start,
        since: Instant::now(),
        rows: 0,
        saving: false,
        end: String::new(),
    });
    NOTE.lock().unwrap().clear();
}
pub fn save() {
    let mut state = ACTIVE.lock().unwrap();
    if let Some(s) = state.as_mut() {
        if !s.saving {
            s.saving = true;
            s.end = stamp()
        }
    }
}
pub fn normalize(v: &mut [String]) {
    let no_game = v[31].is_empty();
    let no_fps = v[32].is_empty();
    for (i, field) in v.iter_mut().enumerate() {
        if field.is_empty() {
            *field = match i {
                2 => "Sin eventos",
                31 => "Sin juego",
                32..=38 | 48 if no_game => "No aplica",
                32..=37 if no_fps => "Sin datos de captura",
                33 | 34 => "Muestras insuficientes",
                38 => "Sin pico",
                44 => "Sin líder",
                45 => "Sin cambios",
                46 => "Sin actividad",
                47 => "Sin avisos",
                68 | 73..=77 | 83 | 84 if no_game => "No aplica",
                77 => "Sin avisos",
                86 => "Sin ráfaga",
                49 | 50 => "Sin sensor",
                48 => "Iniciando",
                _ => "N/D",
            }
            .into()
        }
    }
}
pub fn record(v: &[String], stop: bool, test: bool, last: bool) -> io::Result<u64> {
    let mut guard = ACTIVE.lock().unwrap();
    let Some(s) = guard.as_mut() else {
        return Ok(0);
    };
    if v[0] < s.start {
        return Ok(0);
    }
    let mut data = v.to_vec();
    let finish = last && (s.saving || stop);
    let mut tags = vec![];
    if s.rows == 0 {
        tags.push(format!("INICIO_{}", s.start));
    }
    if !data[2].is_empty() {
        tags.push(data[2].clone())
    }
    if finish {
        tags.push(format!(
            "GUARDADO_{}",
            if s.end.is_empty() {
                stamp()
            } else {
                s.end.clone()
            }
        ));
    }
    data[2] = tags.join("|");
    normalize(&mut data);
    log::line(
        &s.file,
        &data,
        if test && TEST_ID.load(Ordering::Relaxed) == 0 {
            15000
        } else {
            u64::MAX
        },
    )?;
    s.rows += 1;
    let len = fs::metadata(&s.file)?.len();
    if finish {
        OpenOptions::new().write(true).open(&s.file)?.sync_all()?;
        *SAVED.lock().unwrap() = Some(s.file.clone());
        *NOTE.lock().unwrap() = format!(
            "Guardado   ·   {}   ·   {} muestras",
            s.file.file_name().unwrap().to_string_lossy(),
            s.rows
        );
        *guard = None;
    }
    Ok(len)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing() {
        let mut v = vec![String::new(); log::HEADER.split(';').count()];
        v[11] = "0".into();
        normalize(&mut v);
        assert!(v.iter().all(|x| !x.is_empty()));
        assert_eq!(v[11], "0");
        assert_eq!(v[49], "Sin sensor");
        assert_eq!(v[32], "No aplica");
    }
    #[test]
    fn session() {
        let file = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!("test-{}.csv", log::tag()));
        let mut v = vec![String::new(); log::HEADER.split(';').count()];
        v[0] = stamp();
        assert_eq!(record(&v, false, false, true).unwrap(), 0);
        *ACTIVE.lock().unwrap() = Some(Session {
            file: file.clone(),
            start: v[0].clone(),
            since: Instant::now(),
            rows: 0,
            saving: false,
            end: String::new(),
        });
        record(&v, false, false, true).unwrap();
        save();
        record(&v, false, false, true).unwrap();
        assert_eq!(record(&v, false, false, true).unwrap(), 0);
        let data = fs::read_to_string(&file).unwrap();
        assert_eq!(data.lines().count(), 3);
        assert!(data.contains("INICIO_") && data.contains("GUARDADO_"));
        fs::remove_file(file).unwrap();
    }
}
