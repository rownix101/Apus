![Icono de Apus](../../icons/apus-128.png)

# Apus

[English](../../README.md) · [简体中文](README.zh-CN.md) · **Español**

Apus es un emulador de terminal para Linux con aceleración por GPU, desarrollado en Rust con wgpu. Admite Wayland y XWayland, pestañas, paneles divididos, texto multilingüe e imágenes en la terminal.

[Instalación](#instalación) · [Pruebas de rendimiento](#pruebas-de-rendimiento) · [Limitaciones actuales](#limitaciones-actuales)

## Instalación

Apus sigue en fase de prototipo. Requiere un entorno gráfico compatible con Vulkan, Fontconfig (`libfontconfig.so.1`) y una fuente monoespaciada. Se recomienda Noto Sans CJK para chino y Noto Color Emoji para emojis en color.

Descarga el paquete de tu distribución desde [GitHub Releases](https://github.com/rownix101/Apus/releases/latest). Ejecuta `uname -m` para ver la arquitectura. A `x86_64` le corresponde `amd64` y a `aarch64`, `arm64`. Ejecuta el comando adecuado en un directorio que solo contenga el paquete elegido.

| Sistema | Comando de instalación |
| --- | --- |
| Debian / Ubuntu | `sudo apt install ./apus_*.deb` |
| Fedora | `sudo dnf install ./apus-*.rpm` |
| Arch Linux / Arch Linux ARM | `sudo pacman -U ./apus-*.pkg.tar.zst` |

Puedes descargar `SHA256SUMS` de la misma versión y comprobar el paquete con `sha256sum --ignore-missing -c SHA256SUMS`. Tras instalarlo, inicia `apus` desde el menú de aplicaciones o la línea de comandos.

## Ejecutar desde el código fuente

Necesitas una versión estable de Rust compatible con la edición 2024.

```sh
cargo run --locked
# O indica un programa y sus argumentos
cargo run --locked -- /bin/bash --noprofile --norc
```

Por defecto se abre tu shell. Usa la rueda o Shift + PageUp / PageDown para recorrer el historial. Al escribir vuelves al final. Se admiten la entrada básica de teclado, la confirmación del IME, los colores ANSI, el color verdadero, los caracteres chinos de ancho doble y la sincronización del tamaño de la ventana.

Amplía el texto con `Ctrl++` o `Ctrl+=`, redúcelo con `Ctrl+-` y restablece el tamaño con `Ctrl+0`. También puedes mantener `Ctrl` al desplazar la rueda o el panel táctil. El zoom del 60% al 240% se comparte entre las pestañas y paneles de la ventana. La barra de pestañas, los títulos y el panel de comandos conservan su tamaño.

Arrastra con el botón izquierdo para seleccionar texto, haz doble clic para seleccionar una palabra o triple clic para seleccionar una línea lógica completa, incluidos los saltos automáticos. Sigue arrastrando para ampliar por palabras o líneas. `Ctrl+Shift+C` copia al portapapeles del sistema y `Ctrl+Shift+V` pega en el panel activo. El modo de pegado delimitado envía varias líneas en una sola operación. Haz clic en el texto para quitar la selección. Si la aplicación captura el ratón, mantén `Shift` al arrastrar o hacer doble o triple clic. `Ctrl+C` sigue llegando al programa.

Al pasar por un enlace HTTP o HTTPS aparece una línea ondulada. Haz clic izquierdo para abrirlo en el navegador predeterminado o arrastra para seleccionar texto. Mantén `Shift` para desactivar temporalmente los enlaces. Se admiten URL partidas entre líneas y enlaces web OSC 8. Instala `xdg-utils` para disponer de `xdg-open`. Los programas que capturan el ratón gestionan los clics.

Las sesiones nuevas definen `TERM_PROGRAM=apus` y `TERM_PROGRAM_VERSION` para que Fastfetch muestre la versión de la compilación en Terminal.

Las TUI con ratón activo, como Neovim con `:set mouse=a`, reciben clics, arrastres y desplazamientos de rueda o panel táctil. Un toque simula un clic izquierdo y deslizar un dedo en vertical simula la rueda. Mantén Shift para recorrer el historial. Sin modo ratón, la pantalla normal desplaza el historial y la alternativa convierte el desplazamiento en flechas arriba y abajo si está activo el desplazamiento alternativo.

Por defecto, la rueda y los cambios de página se suavizan durante 140 ms. El desplazamiento por píxeles sigue al dedo. Durante 100 ms tras escribir, pulsar Retroceso, Supr, Intro o Tab, confirmar el IME o pegar, el cursor sigue el eco de inmediato. Las flechas reactivan la animación al instante. El cursor acelera y frena, recorriendo el 65% de una celda en los primeros 30 ms de un movimiento de 60 ms. Los saltos largos o entre líneas duran hasta 110 ms. Repetir una flecha conserva la velocidad en esa dirección. Si las flechas horizontales, Inicio, Fin o las teclas de página cambian el contenido, las vistas se funden durante 120 ms. Desde el historial, esas teclas vuelven suavemente al final. Escribir vuelve al instante. El redibujado continuo cesa al terminar las animaciones.

## Comandos del shell

En Bash, Zsh o fish interactivos iniciados por Apus, escribe `apus` y un espacio. Pulsa Tab para completar subcomandos, temas o direcciones de división. Por ejemplo, Tab convierte `apus theme pa` en `apus theme paper`. Los scripts temporales de la sesión cargan el autocompletado sin modificar tu configuración.

| Comando | Función |
| --- | --- |
| `apus help` | Mostrar uso y atajos |
| `apus theme list` | Listar temas integrados y personalizados |
| `apus theme paper` | Aplicar paper a todas las ventanas del proceso y guardar la elección |
| `apus split right` | Abrir un shell junto al panel de origen. Direcciones disponibles: `left`, `right`, `top` y `bottom` |
| `apus tab new` | Abrir una pestaña en la ventana de origen |

`apus help` y `apus theme list` también funcionan en terminales externos. Los demás subcomandos se comunican con el proceso actual por un socket Unix privado. Ejecutar `apus` sin argumentos inicia otra instancia. Para ejecutar un programa con el nombre de un subcomando, indica su ruta.

## Temas

![Panel de temas de Apus con vista previa de midnight](../themes.png)

Pulsa `Ctrl+Shift+P` o haz clic en el nombre del tema a la derecha de la barra de pestañas. Usa `↑` / `↓` para previsualizar en la ventana actual. Pulsa `Enter` o haz clic en la fila para aplicar el tema a todas las ventanas del proceso. `Esc` cancela. El panel abierto no envía la entrada al shell.

- `theme list` muestra la lista y las muestras de color.
- `theme paper` aplica el tema claro. También puedes escribir `theme pa`, completar con `Tab` y confirmar con `Enter`.
- `theme midnight` restaura el azul oscuro predeterminado. También se incluyen `iris` en violeta, `pine` en verde oscuro y `ember` en marrón cálido.

El tema controla la barra de pestañas, los títulos de panel, el texto y fondo predeterminados y los primeros 16 colores ANSI. Respeta los colores 16–255 y el color verdadero especificados por las aplicaciones.

### Configuración global y recarga en caliente

Apus vigila `~/.config/apus/config.toml` y `~/.config/apus/themes/`. Si `$XDG_CONFIG_HOME` contiene una ruta absoluta, utiliza `$XDG_CONFIG_HOME/apus/` como directorio de configuración. Guardar actualiza todas las ventanas sin interrumpir el shell ni los programas activos.

Al iniciar, se activa inotify antes de cargar la configuración. En reposo y al redibujar solo se usan temas en memoria. Normalmente se releen los archivos modificados. Si se reemplaza un directorio o se desborda la cola de eventos se repite el análisis. Las listas y el autocompletado dentro de Apus consultan los temas del proceso por un socket local. Las consultas externas y `apus --check-config` leen el disco.

[config.toml](../config.toml) admite tres campos opcionales. Coloca el archivo [dusk.toml](../themes/dusk.toml) del ejemplo en el subdirectorio `themes/`.

```toml
# ~/.config/apus/config.toml
theme = "dusk"
show_tabs = false
language = "auto"
```

- `theme` elige el tema inicial y se aplica al cambiarlo. Si se omite, se usa la última elección guardada desde el panel o por comando y, si no existe, `midnight`. Cambiar de tema manualmente no modifica el TOML.
- `language` controla la interfaz, la ayuda, los errores y el resumen de validación. Se actualiza al guardar sin modificar el idioma del shell. Admite estos valores. `zh-CN` (chino simplificado), `zh-TW` (chino tradicional), `en` (inglés), `ja` (japonés), `ko` (coreano), `es` (español), `fr` (francés), `de` (alemán), `pt-BR` (portugués de Brasil), `ru` (ruso).
  - El valor predeterminado `auto` toma el primer valor no vacío de `LC_ALL`, `LC_MESSAGES` y `LANG` en ese orden. Un idioma del sistema desconocido da lugar al inglés. Elegir explícitamente un idioma no admitido produce un error de configuración.
  - Se admiten variantes regionales como `ja_JP.UTF-8` y `es-419`. `zh-TW`, `zh-HK` y `zh-MO` usan chino tradicional. Las demás regiones chinas usan chino simplificado por defecto. `zh-Hans` o `zh-Hant` explícitos tienen prioridad sobre la región.
- `show_tabs` vale `true` por defecto. Con `false` se oculta toda la fila superior. Siguen disponibles los títulos de panel, los atajos de pestañas y el selector de temas con `Ctrl+Shift+P`.

### Archivos de temas

Los [cinco temas integrados](../../themes/) y los personalizados comparten el formato TOML. Los integrados se incluyen en el ejecutable al compilar y no requieren instalación adicional. Copia uno al directorio de temas con otro nombre o hereda la paleta con `base` y cambia solo los colores deseados.

Guarda cada tema en `themes/<name>.toml`. El nombre admite de 1 a 58 letras ASCII, cifras, guiones o guiones bajos, sin distinguir mayúsculas. Los nombres integrados y `list` están reservados. Usa `apus theme dusk` o previsualiza los colores con `Ctrl+Shift+P` y aplica fuente, tamaño y animaciones con `Enter`.

```toml
# ~/.config/apus/themes/dusk.toml
base = "iris"
font = "monospace"
cell_width = 11

[colors]
background = "#161421"
foreground = "#e9e4f6"
accent = "#eab0ca"

[motion]
enabled = true
cursor_ms = 50
cursor_max_ms = 100
scroll_ms = 100
return_ms = 160
page_ms = 90
tab_ms = 120
```

- `base` indica el tema integrado del que se hereda, por defecto `midnight`. Se heredan los colores omitidos. `[colors]` también admite `bar`, `surface`, `muted` y una matriz `ansi` en orden de índice 0–15. Usa el formato `"#RRGGBB"`.
- `font` vale `monospace` por defecto y admite familias monoespaciadas instaladas. Consúltalas con `fc-list : family`. `cell_width` admite 6–24 píxeles físicos, por defecto 10. La altura es proporcional. `Ctrl+0` restaura el tamaño del tema.
- Los tiempos de `[motion]` están en milisegundos. `enabled = false` desactiva todas las animaciones y conserva el desplazamiento directo del panel táctil. Estos son los valores predeterminados.

| Campo | Predeterminado | Efecto |
| --- | ---: | --- |
| `cursor_ms` | 60 | Movimiento de una celda. Con 0 se desactiva la animación del cursor |
| `cursor_max_ms` | 110 | Duración máxima de desplazamientos largos, como mínimo `cursor_ms` |
| `scroll_ms` | 140 | Rueda y cambio de página |
| `return_ms` | 180 | Regreso al final desde el historial |
| `page_ms` | 120 | Fundido entre páginas al navegar |
| `tab_ms` | 140 | Reordenación de pestañas y movimiento del indicador activo |

### Validar la configuración

`apus --check-config` comprueba la configuración principal y todos los temas sin abrir una ventana. Si falla, indica ruta y motivo, añade el número de línea para errores de análisis y devuelve el código 1. Las ventanas abiertas muestran un aviso superior que se descarta con `Esc`. Los archivos con errores mantienen los últimos ajustes válidos. El aviso desaparece al corregir y guardar.

## Pestañas, paneles y ventanas

Haz clic en `+` o pulsa `Ctrl+Shift+T` para abrir un shell. El programa indicado al iniciar solo se ejecuta en la primera pestaña. `Ctrl+Tab` avanza y `Ctrl+Shift+Tab` retrocede. Desde `Alt+1` hasta `Alt+9` se eligen las pestañas 1–9 desde la izquierda. Si no existe, la selección no cambia. Haz clic en un panel para enfocarlo y pulsa `Ctrl+Shift+W` para cerrarlo.

- **Desplazar la barra** Si hay demasiadas pestañas, desplaza la rueda o el panel táctil horizontal o verticalmente sobre la barra sin cambiar de sesión. Los atajos hacen visible la pestaña seleccionada.
- **Ajustar el tamaño** Arrastra la línea vertical entre paneles contiguos o la horizontal entre paneles apilados. Las divisiones anidadas se ajustan por separado y conservan su proporción al cambiar el tamaño de la ventana.
- **Maximizar temporalmente** `Ctrl+Shift+Z` amplía el panel activo a toda la pestaña. Repite para restaurar la distribución. Las otras sesiones continúan. Cada pestaña recuerda su estado. Añadir o quitar paneles restaura las divisiones.
- **Cerrar una ventana** El botón de cierre o `Alt+F4` comprueba todas las pestañas y paneles. Si hay un programa en primer plano, tareas en segundo plano o dudas sobre la inactividad del shell, aparece una confirmación con Cancelar seleccionado. `Esc` vuelve atrás, `Tab` selecciona Cerrar y `Enter` confirma. El cierre de pestañas o paneles individuales no cambia.
- **Cerrar una pestaña** El botón `×` de la derecha termina todos sus terminales, incluidas las divisiones. Cerrar una pestaña en segundo plano mantiene la activa. Cerrar la última cierra la ventana.
- **Dividir** Arrastra otra pestaña al terminal actual y suéltala cerca de cualquiera de sus cuatro bordes. El color de acento semitransparente muestra la futura división y un marco delimita el nuevo panel o grupo. Arrastra más pestañas a los paneles para anidar divisiones.
- **Restaurar y ordenar** Arrastra el título del panel a la barra para convertirlo en pestaña independiente. Arrastra las pestañas por la barra para reordenarlas. `Esc` cancela el arrastre.
- **Separar y combinar** Al salir de la barra puedes previsualizar divisiones dentro de la ventana. Al sacar una pestaña o un título, una ventana independiente sigue al puntero. Suelta para conservarla. En otra ventana del mismo proceso, suelta sobre la barra para añadir una pestaña o en el contenido para dividirlo. La pestaña mueve el grupo entero y el título solo su terminal. Al mover la última pestaña se cierra la ventana vacía.

El movimiento conserva la PTY, los procesos hijos y el historial. Cerrar una ventana termina todos sus terminales. Se prefiere Wayland nativo. En X11 se usan coordenadas globales. `APUS_BACKEND=x11` fuerza X11 o XWayland.

En Wayland, el arrastre entre ventanas usa coordenadas locales del compositor. El seguimiento en tiempo real requiere `xdg_toplevel_drag_v1`. Sin la extensión, aún puedes soltar en otras ventanas del proceso, aunque el compositor puede cancelar las operaciones sobre el escritorio. `Ctrl+Shift+M` mueve el panel activo a la barra de la otra ventana de Apus usada más recientemente.

## Flujo de datos

1. `main.rs` recoge eventos de ventana con winit. alacritty_terminal procesa la salida en orden en el hilo de la PTY. Se agrupan los avisos de redibujado duplicados de cada fotograma y se reenvían directamente las respuestas del protocolo.
2. `screen.rs` compara caracteres, colores y estilos en las zonas indicadas por el terminal y libera el bloqueo. Al desplazar, rota la cuadrícula circular y valida el contenido para reutilizar filas intactas. La animación del cursor solo marca las posiciones anterior y nueva.
3. `font.rs` comparte fuentes ya analizadas. Hasta 4 hilos Rayon expanden en paralelo grandes lotes de contornos nuevos. Las posiciones del atlas se asignan por orden de aparición y los glifos ausentes de la caché se suben en lotes.
4. La barra y los paneles de una ventana comparten la canalización de cálculo para rasterizar glifos y mantienen atlas separados. `raster.wgsl` filtra las aristas que cruzan cada línea de barrido y calcula el relleno por número de vueltas distinto de cero con muestreo de subpíxeles 4×4. La cobertura reside en un búfer de la GPU con la posición 0 vacía. Al tamaño predeterminado, el atlas crece de 128 a 8192 posiciones de 20×22, a 1 byte por píxel y hasta unos 3.44 MiB. Los mapas de bits en color se asignan aparte.
5. `screen.rs` comprueba celdas repetidas de 8 en 8 en x86-64 con AVX2 o ARM64 con NEON y empaqueta una sola vez los grupos contiguos idénticos. Una caché de glifos de mapeo directo de 512 entradas evita consultas a la tabla hash cuando acierta. Para menos de 32 celdas o CPU sin esas instrucciones se usa código escalar. `gpu.rs` fusiona actualizaciones contiguas. Cada celda de GPU ocupa 8 bytes para el ID de glifo, dos colores verdaderos y bits de estilo. `scatter.wgsl` escribe en paralelo parches dispersos de una misma carga.
6. `display.wgsl` redibuja las zonas modificadas en una textura persistente y la GPU copia las filas visibles a la imagen de la ventana. Los cambios completos y fundidos dibujan el fotograma entero directamente. Para pequeños cambios de texto y movimientos de imágenes en caché, Apus puede reutilizar píxeles mediante copias en XWayland o subsuperficies sincronizadas en Wayland. Puede leer glifos e imágenes de la GPU de forma asíncrona para preparar la caché. `APUS_X11_BLIT=0` y `APUS_WAYLAND_LAYERS=0` desactivan las respectivas rutas.

## Canalización asíncrona de CPU y GPU

Por defecto, `APUS_PIPELINE=auto` delega el envío y la presentación en un hilo dedicado si algún panel sube al menos 128 bytes de cuadrícula o añade 16 glifos o más. El hilo principal puede procesar eventos, capturar el siguiente fotograma y preparar glifos. Envía directamente las actualizaciones pequeñas. `APUS_PIPELINE=0` desactiva el hilo y `APUS_PIPELINE=1` fuerza su uso en cada fotograma Vulkan. Si no se puede crear, se vuelve al envío directo.

Cada ventana espera como máximo un fotograma pendiente de las llamadas de envío y presentación. Se recoge el envío anterior antes de escribir búferes del siguiente fotograma, reconfigurar la cadena de intercambio o cerrar la ventana. El dibujo normal no espera a que la GPU quede libre.

## Reutilización de búferes de carga de GPU

Con `APUS_UPLOAD=ring`, el modo predeterminado, cada renderizador asigna bajo demanda 3 espacios temporales de hasta 2 MiB cada uno. Cuadrícula, parches dispersos, tareas de glifos y contornos comparten el espacio del fotograma. Solo se reutiliza tras la lectura de la GPU y un remapeo correcto. Si están ocupados o falta espacio, se usa la cola directamente. También se reutilizan los búferes de destino y grupos de enlace de tareas y contornos. El espacio de contornos crece según sea necesario.

`APUS_UPLOAD=reuse` solo reutiliza búferes de destino y grupos de enlace de glifos. `APUS_UPLOAD=legacy` recupera la ruta original. Los tres modos son compatibles con `APUS_PIPELINE`. En `APUS_STATS=1`, `staged_bytes` incluye el relleno de alineación temporal.

## Búfer de historial

Cada terminal conserva 10 000 líneas por defecto. Normalmente reserva índices en lotes de 1 000 y asigna celdas bajo demanda. Los terminales comparten un hilo de fondo que se inicia cuando hace falta para preparar filas vacías. Cada lector usa su propia cola circular de un productor y un consumidor, con un objetivo de 96 KiB y entre 2 y 48 filas. El hilo repone filas al ritmo de consumo. Tras agotar y rellenar la cola, comprueba la demanda durante 32 microsegundos para reducir esperas en ráfagas. Si permanece llena unos 4 ms, se detiene hasta la siguiente extracción. Si falta una fila, el hilo actual la asigna. Con el historial lleno se reutilizan las filas circularmente.

## Pruebas de rendimiento

En este equipo, Apus registró la mediana de caudal del PTY más alta en las nueve pruebas. Alcanzó **411.3 MiB/s** en chino continuo y **407.7 MiB/s** en texto multilingüe, un 2,8 % y un 7,1 % más que Ghostty, respectivamente. Cada mediana reúne 24 muestras. Las diferencias pequeñas variaron entre rondas.

Se compararon Apus 0.2.1 (release), Kitty 0.51.1, Alacritty 0.17.0 y Ghostty 1.4.0-arch2.1 en una sesión privada de Mutter a 60 Hz. Se usaron 100 × 30 celdas de 10 × 22 píxeles y un historial configurado en 10 000 líneas. El signo «—» indica que el terminal no respondió a la consulta del protocolo gráfico de Kitty ni mostró la imagen.

| Caudal del PTY en Wayland (P50, MiB/s ↑) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| ASCII | 403.2 | 231.6 | 104.2 | 393.3 |
| Registros en chino e inglés | 397.7 | 138.2 | 121.3 | 303.7 |
| Secuencias de control CSI | 194.7 | 83.0 | 109.2 | 124.2 |
| Chino continuo con ajuste automático de línea | 411.3 | 146.5 | 123.6 | 400.1 |
| Mezcla de idiomas | 407.7 | 141.5 | 129.3 | 380.6 |
| Emojis compuestos | 186.9 | 101.7 | 125.3 | 65.9 |
| Imagen RGB | 412.4 | 305.5 | — | 400.3 |
| Imagen RGBA | 416.8 | 338.4 | — | 403.7 |
| Imagen PNG | 409.0 | 312.1 | — | 401.5 |

La última medición cubrió el caudal. Los datos de inicio, desplazamiento, memoria y latencia corresponden a la versión anterior en el mismo equipo.

<details>
<summary>Inicio, desplazamiento y memoria</summary>

| Tiempo y memoria (P50 ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| Inicio hasta el primer envío de contenido de la ventana principal | 54.13 ms | 130.34 ms | 82.61 ms | 197.38 ms |
| Líneas vacías, ida y vuelta por PTY al desplazar una línea | 14.7 µs | 818.7 µs | 26.3 µs | 23.1 µs |
| Texto corto, ida y vuelta por PTY al desplazar una línea | 14.7 µs | 803.5 µs | 28.9 µs | 23.6 µs |
| Desplazar 50 000 líneas vacías en bloque con historial lleno | 1.52 ms | 14.30 ms | 1.58 ms | 1.75 ms |
| Desplazar 50 000 líneas cortas en bloque con historial lleno | 3.38 ms | 15.66 ms | 14.52 ms | 30.95 ms |
| PSS del terminal (antes del texto corto / tras 10 000 líneas) | 25.3 / 49.7 MiB | 67.2 / 98.7 MiB | 40.6 / 64.0 MiB | 74.1 / 82.7 MiB |

</details>

<details>
<summary>Latencia de teclado e imágenes</summary>

Apus registró la menor mediana de latencia en todas las filas. Kitty obtuvo un P95 ligeramente menor al mover la imagen una columna en XWayland.

Cada prueba compatible tiene 200 muestras por terminal y entorno. En XWayland se mide desde el envío de la tecla sintética a Mutter o la escritura de la orden de imagen en el PTY hasta la lectura de los píxeles de la ventana. Las imágenes originales miden 384 × 256 píxeles.

| Lectura de píxeles en XWayland (P50 / P95, ms ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| Pulsación hasta insertar o borrar una letra | 0.948 / 2.144 | 1.266 / 2.804 | 1.222 / 2.879 | 18.602 / 26.206 |
| Pulsación hasta mover el cursor | 0.923 / 2.037 | 1.218 / 2.858 | 1.217 / 2.386 | 18.760 / 26.151 |
| Pulsación hasta cambiar el fondo | 0.953 / 2.359 | 1.228 / 2.616 | 1.243 / 3.015 | 18.498 / 25.639 |
| Imagen RGB en caché, salto de 50 columnas | 0.484 / 1.771 | 0.824 / 1.813 | — | 0.965 / 2.639 |
| Imagen RGB en caché, paso de una columna | 0.496 / 1.850 | 0.815 / 1.808 | — | 1.021 / 2.859 |
| Retransmisión de RGB | 1.882 / 3.542 | 4.095 / 5.469 | — | 10.950 / 18.461 |
| Retransmisión de RGBA | 2.113 / 3.041 | 4.255 / 4.734 | — | 10.077 / 18.861 |
| Retransmisión de PNG | 1.982 / 2.695 | 4.178 / 5.616 | — | 10.051 / 18.296 |

En Wayland nativo se mide desde la recepción de la tecla por el cliente o el inicio de la escritura en el PTY hasta el siguiente envío de contenido. Se excluyen el dibujo del compositor y el barrido de la pantalla.

| Envío en Wayland nativo (P50 / P95, ms ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| Pulsación hasta insertar o borrar una letra | 0.163 / 0.199 | 0.334 / 0.436 | 0.541 / 0.625 | 17.193 / 24.811 |
| Pulsación hasta mover el cursor | 0.161 / 0.194 | 0.324 / 0.382 | 0.525 / 0.618 | 17.214 / 24.767 |
| Pulsación hasta cambiar el fondo | 0.178 / 0.221 | 0.358 / 0.422 | 0.524 / 0.639 | 16.906 / 24.689 |
| Imagen RGB en caché, salto de 50 columnas | 0.084 / 0.101 | 0.234 / 0.281 | — | 16.902 / 24.773 |
| Imagen RGB en caché, paso de una columna | 0.084 / 0.102 | 0.249 / 0.303 | — | 16.746 / 24.758 |

</details>

[Entorno, método y comandos para reproducir las pruebas](../benchmarks.md) · [Resumen en CSV](../benchmarks.csv)

## Imágenes en la terminal

Apus muestra imágenes estáticas mediante el protocolo gráfico de Kitty y Sixel. Instala la herramienta correspondiente y ejecuta uno de estos comandos.

```sh
kitten icat --transfer-mode stream image.png
magick image.png sixel:-
```

## Verificación

```sh
cargo test --locked
# Incluye lectura de Vulkan y edición interactiva. Requiere fuentes chinas y latinas, Noto Color Emoji, Bash, Zsh y fish 4.x
cargo test --locked -- --include-ignored
cargo clippy --locked --all-targets --all-features -- -D warnings
```

## Texto, entrada y recuperación

- Las celdas miden 10×22 píxeles físicos por defecto. Los caracteres combinados se normalizan a NFC y Rustybuzz coloca las marcas restantes en la celda. Se usa la negrita de Fontconfig si existe y la fuente normal en caso contrario.
- `vendor/alacritty_terminal` se basa en 0.26.0. El terminal almacena los puntos de código posteriores de un emoji en la primera celda y conserva la secuencia original al copiar. Familias comunes, profesiones, tonos de piel, banderas, teclas y corazones rojos con VS16 ocupan dos columnas cada uno. Por ejemplo, `A👨‍👩‍👧‍👦B` ocupa cuatro. Conserva este cambio y repite las pruebas al actualizar la dependencia.
- Para Bash, Zsh y fish se crean scripts temporales de sesión que se cargan mediante `PROMPT_COMMAND`, `ZDOTDIR` y `XDG_DATA_DIRS` sin modificar la configuración. Retroceso y Supr borran por defecto el emoji entero, también con los atajos estándar de autopair de fish. Al editar texto no ASCII, Bash y Zsh usan el ejecutable actual de Apus por una tubería para calcular límites de grafemas. Zsh activa `COMBINING_CHARS`. Bash desactiva `bind-tty-special-chars` de Readline para el retroceso predeterminado y evita que las teclas se reinicien en cada prompt. También desactiva el resaltado de la región activa (`enable-active-region`) para evitar desajustes al mover el resaltado durante pegados rápidos. El pegado delimitado sigue activo.
- En la pantalla normal, al activar el pegado delimitado, Apus identifica el shell por el grupo de procesos en primer plano y adapta el cursor a su cálculo de anchura. Al editar conserva las líneas lógicas. Al mostrar y copiar redistribuye las secuencias partidas según el ancho disponible y sitúa el cursor tras el carácter combinado. Un fish anidado también puede cargar los atajos de borrado. Teclas personalizadas, variables de inicio sobrescritas, scripts omitidos o un entorno vacío pueden impedir la integración. La pantalla alternativa conserva el comportamiento del cursor.
- Se admiten los modificadores habituales de xterm para F1–F12, flechas, Inicio, Fin, Insertar, Supr y teclas de página. Los atajos de Apus tienen prioridad.
- Ante una pérdida inesperada del dispositivo o de la superficie de renderizado, la ventana intenta reconstruir los recursos de GPU conservando PTY, procesos hijos e historial. Si falla la inicialización, vuelve a intentarlo tras una pausa.

## Limitaciones actuales

- Se muestran hasta 32 puntos de código adicionales por celda. Cada proceso registra hasta 16384 combinaciones y después usa solo el primer punto de las nuevas. No hay composición tipográfica compleja entre celdas. Los emojis dependen de los mapas PNG de la fuente y pueden aparecer en blanco y negro. Si faltan se usan contornos, caracteres base o símbolos de sustitución. Algunos shells y TUI calculan su propia anchura y pueden desincronizarse al editar. Si un comando excede la parte visible del editor, solo se redistribuye lo que devuelve el shell. El historial conserva las líneas originales.
- Cada renderizador almacena hasta 8191 glifos no vacíos, contando por separado normales y negritas. Si falta capacidad o se agota el búfer de contornos por lote del dispositivo, los glifos sin asignar aparecen como cuadrados huecos.
- La compatibilidad con el protocolo de teclado Kitty es parcial. La recuperación de GPU se ha probado con pérdidas simuladas. Faltan reinicios reales del controlador. Las pruebas de entrada no miden la latencia total desde la pulsación física hasta la emisión de luz.

## Publicación

GitHub Actions compila, prueba y empaqueta en ejecutores nativos x86_64 y ARM64 con Ubuntu 26.04. Los artefactos se descargan del flujo tras envíos a main, solicitudes de incorporación o ejecuciones manuales. Una etiqueta que coincida con Cargo.toml, como `v0.2.2`, publica una versión en GitHub Releases solo si ambas arquitecturas tienen éxito.

El desarrollo y las pruebas usan Rust estable. El perfil `dist` optimiza Apus, alacritty_terminal y vte para velocidad y el resto de dependencias y la biblioteca estándar para tamaño. Activa LTO completo, elimina símbolos y trazas de la biblioteca estándar y aborta en caso de panic. Con glibc 2.36 o posterior, el empaquetado comprime las reubicaciones relativas con RELR y requiere un cargador dinámico compatible. Para depurar fallos se recomienda la compilación de desarrollo.

El empaquetado local requiere Python 3.11+ y nFPM 2.49.2. Estos comandos guardan los paquetes de la arquitectura actual en `dist/`.

```sh
rustup toolchain install nightly-2026-12-26 --profile minimal --component rust-src
packaging/build.sh
```

## Licencia

Apus se distribuye únicamente bajo la [Licencia Pública General de GNU versión 3](../../LICENSE) (`GPL-3.0-only`). Los componentes de terceros en `vendor/` conservan sus propias licencias.
