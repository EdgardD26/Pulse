# Cómo investigar un tirón con Pulse

[Volver al proyecto](../README.md)

## Preparar la captura

1. Si usas Core Temp, ábrelo antes de Pulse y deja activa la memoria compartida. Para comprobar los FPS, revisa la ruta de PresentMon indicada en el [README](../README.md#qué-se-puede-medir).
2. Para registrar lecturas de archivos y rutinas del kernel, ejecuta Pulse como administrador. Si ya está abierto en la bandeja, sal de la instancia anterior primero. Cerrar la ventana puede dejar el monitor activo.
3. Pulsa **Registrar**. Pulse selecciona un juego automáticamente. Para fijar el proceso que tiene el foco, pulsa **Ctrl + Alt + F9** con el juego en primer plano. Durante la grabación, las trazas de archivos se activan para League of Legends o para el proceso fijado.
4. Usa **Ctrl + Alt + F8** o **Marcar tirón** al percibir una pausa. Tras el último evento, deja pasar unos segundos y pulsa **Guardar**. Pulse reserva unos tres segundos para recibir los fotogramas tardíos. La primera muestra puede quedar incompleta.
5. Abre el CSV de la sesión desde `%LOCALAPPDATA%\Pulse`. Usa UTF-8, punto y coma como separador de columnas y punto decimal. Cada fila resume aproximadamente un segundo. La duración medida figura en `intervalo_ms`.

## Leer un pico

Empieza por una marca manual en `eventos` y mira también las filas anteriores. Si el juego se detuvo antes de que pulsaras el atajo, el pico puede estar en la fila anterior.

| Pregunta | Campos que conviene comparar |
| --- | --- |
| ¿Cuándo ocurrió? | `fecha_local`, `hora_local_pico_qpc` y `frame_max_ms`. La hora del pico se estima a partir del contador de rendimiento de Windows (QPC). |
| ¿El juego seguía en primer plano? | `foco_pico` y la etiqueta `FOCO_ESTABLE` en `eventos`. El monitor observa el foco cada 100 ms, durante un segundo a cada lado del pico. Un cambio breve puede pasar inadvertido. |
| ¿Qué pasó antes del cuadro lento? | `contexto_frames`, `present_previo_ms`, `render_previo_ms` e `indicios_pico`. La espera de la llamada a Present anterior puede formar parte del intervalo actual. |
| ¿Hubo actividad del sistema? | `hilo_max_pct`, `gpu_3d_pct`, `latencia_disco_ms`, `archivos_cerca_pico` y `detalle_100ms`. Compara varias pausas para ver si el patrón se repite. |
| ¿Hubo un problema de red? | Compara los valores del router (`ping_ms`), de Internet (`internet_ping_ms`) y, si existe, del juego (`lol_rtt_ms`). Son mediciones de destinos diferentes. |

**Ejemplo simulado.** Si la mediana es de 20 ms y el peor fotograma dura 38 ms, verás un pico en `eventos` aunque `tirones` sea cero. Pulse registra el peor intervalo desde 33,33 ms. El contador exige superar tanto 33,33 ms como el doble de la mediana de esa fila, que en este ejemplo es 40 ms.

## Entender los detalles

- **Fotogramas.** Si hay varias cadenas de presentación, Pulse elige la más activa del intervalo. Los FPS miden el ritmo entre presentaciones. Los mínimos del 1 % y del 0,1 % usan hasta 60 segundos de historial y requieren al menos 100 y 1000 muestras, respectivamente.
- **Contexto.** En `contexto_frames`, cada grupo separado por `|` contiene el desplazamiento respecto al pico, el intervalo entre cuadros, la duración de Present, la demora de renderizado y el modo de presentación. Los tiempos se expresan en milisegundos y pueden solaparse.
- **Proceso.** En `detalle_100ms`, cada muestra contiene la hora local, la duración en ms, el tiempo de CPU acumulado por todos los hilos en ms, los bytes leídos y escritos y el PID de la ventana activa. Dos filas pueden compartir parte de ese contexto.
- **Archivos.** `archivos_cerca_pico` enumera hasta ocho nombres por volumen leído durante el cuadro y los 100 ms anteriores. El desplazamiento se mide desde el final del cuadro. El búfer conserva hasta 2048 lecturas. Algunas pueden proceder de caché y ETW puede perder eventos.
- **Kernel.** `dpc_pico_desde_500us` e `isr_pico_desde_500us` recogen las duraciones máximas observadas a partir de 500 µs que coinciden con el cuadro. Abarcan todo el equipo. Un cero significa que no se observó una rutina de esa duración.
- **Sensores.** La frecuencia efectiva por hilo es una estimación ponderada por la actividad. VID representa el voltaje solicitado. El motor 3D más ocupado de Windows y la lectura instantánea de AMD ADL pueden dar porcentajes distintos.

Una coincidencia temporal es una pista. Para comprobarla, repite la captura en condiciones similares y cambia una sola variable.

## Si faltan datos

| Resultado | Qué comprobar |
| --- | --- |
| `Sin datos de captura` | Revisa `captura`, la ruta de PresentMon y el PID. Un intervalo sin muestras no equivale a cero FPS. |
| `ENTREGA_TARDIA` | `frames_tardios` cuenta cuadros recibidos después de cerrar su intervalo. Se excluyen del cálculo de FPS. `retraso_captura_max_ms` mide el retraso de entrega al monitor. |
| `frames_perdidos_buffer` mayor que cero | Se superó la cola de 20 000 cuadros. `descartados` cuenta por separado los fotogramas que PresentMon comunicó como descartados. |
| Faltan datos de Riot | Pulse busca los registros en `C:\Riot Games\League of Legends\Logs\GameLogs`. La ubicación es fija en esta versión. |
| `Sin respuesta` en la red | Un destino puede ignorar los sondeos ICMP. Comprueba las otras mediciones de red antes de atribuirle una pausa. |

## Prueba con DirectX

Desde PowerShell en la raíz del proyecto, compila los dos ejecutables y pasa a Pulse el PID de la ventana de prueba.

```powershell
cargo build --locked --release --bin pulse --example dx
$demo = Start-Process -FilePath .\target\release\examples\dx.exe -PassThru
Start-Process -FilePath .\target\release\pulse.exe -ArgumentList '--test-session', $demo.Id -Wait
```

El ejemplo abre una ventana DirectX 11 durante unos 68 segundos. Introduce cinco pausas de 86 ms tras leer un archivo temporal. Pulse toma 60 muestras y, por defecto, escribe los resultados en `%TEMP%\Pulse-Test-<PID de Pulse>`. Para ver los picos de fotogramas necesitas PresentMon compatible. El sistema y el tiempo de presentación pueden variar la duración observada.

Este modo también recoge datos reales del equipo. Revisa los archivos antes de compartirlos.
