use super::*;
pub const HEADER:&str="fecha_local;intervalo_ms;eventos;cpu_pct;ram_pct;ram_libre_gib;gpu_3d_pct;gpu_c;gpu_mhz;vram_mhz;gpu_mv;gpu_adl_instantanea_pct;ssd_c;nvme_alerta;reserva_pct;vida_consumida_pct;errores_integridad;apagados_inseguros;disco_lectura_Bps;disco_escritura_Bps;latencia_disco_ms;cola_disco;paginas_entrada_s;cpu_mhz_activa_media;rx_bytes;tx_bytes;puerta_enlace;ping_ms;jitter_ms;perdida_pct;primer_plano;juego;fps;low_1;low_01;frame_max_ms;tirones;frames;hora_local_pico_qpc;procesos;cpu_pulse_pct;ram_pulse_mib;top_cpu;top_ram;top_gpu;procesos_cambios;actividad_pid_cpu_ramMiB_lecturaB_escrituraB_gpu;errores_windows;captura;cpu_c;cpu_v;estado_sensor;cpu_potencia_w;cpu_vid_v;cpu_reloj_sensor_mhz;cpu_base_mhz;cpu_carga_hilos_pct;cpu_activa_hilos_mhz;cpu_efectiva_estimada_hilos_mhz;dpc_pct;isr_pct;interrupciones_s;memoria_comprometida_mib;limite_compromiso_mib;lecturas_paginas_s;escrituras_paginas_s;vram_dedicada_mib;gpu_compartida_mib;vram_juego_mib;archivo_paginacion_pct;internet_ping_ms;internet_jitter_ms;internet_perdida_pct;lol_rtt_ms;lol_jitter_ms;lol_paquetes_perdidos;lol_tiempo_s;lol_frames_largos;estado_etw;archivos_leidos;lecturas_sin_ruta;dpc_max_us;isr_max_us;juego_fallos_pagina;juego_privada_mib;procesos_pid_privada_mib_fallos;detalle_100ms;gpu_chip_w;estado_red_lol;pid_juego;modo_presentacion;sync_interval;permite_tearing;descartados;retraso_captura_max_ms;frames_tardios;frames_perdidos_buffer;pico_qpc;pico_ms_antes_muestra;foco_pico;present_previo_ms;render_previo_ms;pantalla_previo_ms;present_pico_ms;render_pico_ms;archivos_cerca_pico;indicios_pico;contexto_frames;hilo_max_pct;frecuencia_qpc_hz;dpc_pico_desde_500us;isr_pico_desde_500us";
pub fn clean(s: &str) -> String {
    let mut s = s.replace([';', '\r', '\n', '"', '|'], " ");
    if s.trim_start().starts_with(['=', '+', '-', '@']) {
        s.insert(0, '\'')
    }
    s
}
pub fn archive(path: &PathBuf, out: &PathBuf) -> io::Result<()> {
    let f = File::open(path)?;
    let len = f.metadata()?.len();
    let tmp = out.with_extension("parcial");
    let mut zip = zip::ZipWriter::new(File::create(&tmp)?);
    zip.start_file(
        "Pulse.csv",
        zip::write::FileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(2)),
    )?;
    let mut input = f.take(len);
    if io::copy(&mut input, &mut zip)? != len {
        return Err(io::Error::other("lectura incompleta"));
    }
    zip.finish()?.sync_all()?;
    drop(zip);
    fs::rename(tmp, out)
}
pub fn tag() -> String {
    stamp().replace([':', ' ', '.'], "-")
}
pub fn line(path: &PathBuf, fields: &[String], limit: u64) -> io::Result<()> {
    if fields.len() != HEADER.split(';').count() {
        return Err(io::Error::other(format!("{} columnas", fields.len())));
    }
    let mut f = OpenOptions::new().append(true).create(true).open(path)?;
    if f.metadata()?.len() >= limit {
        drop(f);
        let old = path.with_file_name(format!("Pulse-{}.csv", tag()));
        fs::rename(path, &old)?;
        thread::spawn(move || {
            if archive(&old, &old.with_extension("zip")).is_ok() {
                let _ = fs::remove_file(old);
            }
        });
        f = OpenOptions::new().append(true).create(true).open(path)?;
    }
    if f.metadata()?.len() == 0 {
        write!(f, "\u{feff}{}\r\n", HEADER)?;
    }
    let mut data = fields.join(";");
    data.push_str("\r\n");
    f.write_all(data.as_bytes())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_roundtrip() {
        let dir = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!("PulseCheck-{}", tag()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Pulse.csv");
        let mut f = vec!["".to_owned(); HEADER.split(';').count()];
        f[0] = "test".into();
        line(&p, &f, 10000).unwrap();
        line(&p, &f, 10000).unwrap();
        let dest = dir.join("Pulse-IA.zip");
        archive(&p, &dest).unwrap();
        let mut z = zip::ZipArchive::new(File::open(dest).unwrap()).unwrap();
        let mut s = String::new();
        z.by_index(0).unwrap().read_to_string(&mut s).unwrap();
        assert_eq!(s.lines().count(), 3);
        assert_eq!(s, fs::read_to_string(&p).unwrap());
        drop(z);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn safe_name() {
        assert_eq!(clean("=x;y"), "'=x y")
    }
}
