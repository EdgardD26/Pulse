# Pulse

**Monitor de rendimiento para juegos en Windows x64 · Rust · v0.9.0**

Pulse registra el rendimiento del equipo mientras juegas. Si notas un tirón durante la grabación, pulsa **Ctrl + Alt + F8**. Después puedes comparar el tiempo de fotograma con la carga de CPU y GPU, la actividad del disco y la latencia de red.

[Cómo empezar](#cómo-empezar) · [Pruebas y pendientes](#pruebas-y-pendientes) · [Guía de diagnóstico](docs/diagnostico.md)

![Panel de Pulse con las curvas de rendimiento, los sensores y tres eventos de ejemplo](docs/panel.png)

*Panel de Pulse 0.9.0 con datos simulados.*

## Pruebas y pendientes

La versión 0.9.0 está en desarrollo. Las pruebas locales se hicieron en **Windows 11 x64 con una GPU AMD Radeon**.

- **Compilación.** Pasaron las 14 pruebas automáticas con Rust 1.101.0. También se compilaron el ejecutable y el ejemplo de DirectX 11, y se generó el instalador MSI.
- **Registro.** Una sesión sin permisos de administrador guardó 11 muestras, incluida una marca y una pausa de muestreo. El CSV exportado al ZIP coincidió con el original.
- **Fotogramas.** En una prueba de un minuto con DirectX 11, Pulse registró los cinco picos provocados por el ejemplo. Los intervalos medidos fueron de 94,6 a 95,2 ms. Los cinco quedaron clasificados como `Cambio o segundo plano`.

**Queda por probar** el comportamiento en más juegos en primer plano, en equipos con GPU NVIDIA e Intel y al instalar el MSI en un Windows limpio. También falta permitir que se configure la ruta de PresentMon. Si el archivo no está en la ruta indicada abajo, el panel puede mostrar datos del sistema sin FPS.

## Cómo empezar

Instala Rust estable con Cargo y las herramientas de compilación para Windows x64. Abre PowerShell en la raíz del proyecto y ejecuta estos comandos.

```powershell
cargo build --locked --release
.\target\release\pulse.exe
```

1. Pulsa **Registrar** antes de jugar. La vista en vivo se puede usar sin guardar una sesión.
2. Si Pulse no detecta el juego, deja su ventana en primer plano y pulsa **Ctrl + Alt + F9**. Repite el atajo para volver a la detección automática.
3. Pulsa **Ctrl + Alt + F8** cuando notes un tirón. Puedes marcar varios durante la misma sesión.
4. Espera unos segundos y pulsa **Guardar**. En **Abrir carpeta del CSV** encontrarás el registro en `%LOCALAPPDATA%\Pulse`.

En el CSV, busca `MARCA_` en la columna `eventos`. Compara `frame_max_ms` y `foco_pico` en las filas cercanas. La [guía de diagnóstico](docs/diagnostico.md) explica cómo interpretar los picos, las muestras tardías y los datos que faltan.

## Qué se puede medir

| Medición | Fuente y requisitos |
| --- | --- |
| CPU, RAM, procesos, GPU 3D y disco | Contadores y API de Windows. La disponibilidad depende del hardware y del controlador. |
| FPS, mínimos del 1 % y 0,1 %, y tiempos de fotograma | Pulse busca PresentMon en `C:\Program Files\AMD\CNext\CNext\PresentMon-x64.exe`. La versión 0.9.0 usa esa ruta fija. |
| Temperatura y consumo | Core Temp con memoria compartida para CPU. Algunos valores también se leen de HWiNFO. Las métricas específicas de Radeon usan AMD ADL. |
| Red | Sondeos ICMP al router y a `1.1.1.1`. Para League of Legends, Pulse también lee registros locales de Riot. |
| Lecturas de archivos y actividad del kernel | Las trazas ETW requieren permisos de administrador. Para otros juegos, fija el proceso con **Ctrl + Alt + F9** durante la grabación. |

El monitor puede funcionar con datos parciales. PresentMon y las utilidades de sensores se instalan por separado. Si falta una fuente, comprueba las columnas `captura`, `estado_sensor` y `estado_etw`.

## Privacidad de las sesiones

Los registros se guardan en el equipo. En el menú de la bandeja, **Exportar Pulse-IA.zip** comprime el CSV localmente. El archivo puede contener nombres de procesos, identificadores, rutas, horas y la dirección del router. Revisa esos campos antes de compartir un informe o abrir una incidencia.

## Desarrollo

```powershell
cargo fmt --all -- --check
cargo test --locked --bin pulse
cargo build --locked --release --example dx
```

Para crear `Pulse-0.9.0-x64.msi`, ejecuta `.\Build.ps1` en PowerShell desde la raíz. El script usa Cargo, `makecab.exe` y Windows Installer. Al **instalar** el MSI se crean accesos directos y se activa el inicio con Windows en la bandeja. Puedes desactivarlo desde **Autoinicio**.

El proyecto incluye una [prueba manual con DirectX](docs/diagnostico.md#prueba-con-directx) y un [flujo de GitHub Actions](.github/workflows/windows.yml) para comprobar el formato, ejecutar las pruebas y compilar en Windows.
