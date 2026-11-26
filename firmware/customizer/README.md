# Fogg Firmware Customizer (`jlufw`)

Herramienta multiplataforma (Windows/Linux/macOS), en Rust, para **inspeccionar y editar
firmwares** de relojes JieLi JL701N / AC701N / br28, como **reimplementación libre
(clean-room)**: los formatos se dedujeron observando ficheros y el comportamiento de las
herramientas oficiales, **sin usar código de JieLi**.

Contexto y análisis de viabilidad: `../README.md` y `../CUSTOMIZER_FEASIBILITY.md`.

## Estado

- **Fase 0 — Core + CLI (`jlufw`): hecho.** Descifra, verifica todos los CRC, lista el sistema de
  ficheros, calcula el presupuesto de código (`jlufw budget`), compara dos firmwares (`jlufw diff`),
  extrae y **reempaqueta byte-idéntico** (validado contra 2 firmwares reales y a paridad bit a bit
  con el prototipo en Python).
- **Fase 1 — Diff y parches in situ: hecho** (`jlufw diff`, `patch_string_inplace`, `patch_utf16le_inplace`,
  reordenación/reasignación de tablas de menús y recodificación de sprites internos RU21/RGB565).
- **Fase 2 — GUI egui (**Fogg Watch Studio**, `jlufw-gui`): hecha.** Incluye:
  - **Simulador interactivo del reloj** en el panel central (con bisel circular AMOLED / cuadrado,
    3 botones físicos laterales con corona giratoria mediante rueda del ratón, selector de los 5 estilos
    de menú y los 18 idiomas extraídos del firmware).
  - **Extractor y editor de tablas UI reales de `app.bin` (`jlufw::fw_ui`):** edita y reordena in situ
    las 26 entradas de `0x0fbc20`, las 4 herramientas de `0x0ace88` (Linterna, Calculadora + teclado
    `"789/456*123-.0=+"` en `0x0ef764`, Calendario, Reloj mundial), las 9 tarjetas rápidas Swipe
    (`0x0f4100`), las 10 pantallas de Ajustes (`0x0ace60` / `0x0f4d98`), las 217 tablas de textos
    UTF-16LE en 18 idiomas y las 133 ventanas `CdGuiWindow`.
  - **Editor de sprites internos y recursos gráficos (`dial.rs`, `fw_ui.rs`, `view.rs`, `res.rs`):**
    renderiza esferas `.bin` con alineación horizontal (`alnx`: izquierda `9`, centro `10`, derecha `12`),
    bloques multi-dígito, arcos de progreso y manecillas analógicas (`piv_x = cty`, `piv_y = h - ctx`);
    permite visualizar, recolorear, invertir, exportar y reemplazar los **20 sprites embebidos en `app.bin`**
    (19 glifos/iconos RU21 RLE en `0x099bb4` + 1 ilustración RGB565 `112×157` en `0x0ae0bc`), e inspecciona
    los **2.037 descriptores de 16 bytes de la flash externa (`res.bin`)**.
  - **Diseñador visual de pantallas y editor de código C del SDK (`apps/watch/ui/`):** compositor de
    widgets arrastrables sobre el reloj con generación y edición directa de archivos `ui_action_*.c` y
    orquestación de compilación del SDK `br28`.
- **Fase 3 — Packs UI de la flash externa (`jlufw::uipack`): hecho.** Decodifica, extrae, reemplaza y
  reconstruye los packs `UI\0`, y los empareja con los 2.039 descriptores del firmware (1.728 exactos).
- **Fase 6 — Emulación del firmware (`jlufw-emu`): hecho.** Arranca con la inicialización real de la GUI y recorre las 133 ventanas.
- **Fase 5 — Mods en C sobre el firmware OEM (`jlufw-mods`): hecho, sin probar en reloj.** Compila con
  pi32v2, enlaza en el hueco liberado por los idiomas descartados y engancha punteros de `.data`.
- **Fase 4 — Compilación de SDK de reloj `br28`: hecho y probado.** Completado el trasplante de cabeceras
  al SDK de reloj `br28`, compilado y enlazado `cpu/br28/tools/sdk.elf` (7,46 MB) → `app.bin` (802 KB,
  cabe en el slot de 1,61 MB con 810 KB libres).

## Compilar

```bash
cd firmware/customizer
cargo build --release --workspace   # produce target/release/{jlufw, jlufw-gui}
cargo test --workspace              # unitarios + integración con el firmware, los packs y el toolchain si están presentes
```

## Uso (CLI)

```bash
jlufw info       <fw.ufw> [--key 0xB165]               # tabla + verificación de CRC
jlufw unpack     <fw.ufw> <out_dir> [--key ...]        # extrae a out_dir/{ufw,flash,app}/
jlufw pack       <orig.ufw> <edited_dir> <new.ufw>     # reempaqueta recalculando todos los CRC
jlufw budget     <fw.ufw> [new_app.bin] [--key ...]    # presupuesto del slot app.bin y margen libre
jlufw diff       <a.ufw> <b.ufw>                       # compara miembros UFW y ficheros app
jlufw detect-key <fw.ufw>                              # fuerza bruta de la chipkey

jlufw uipack info|extract|replace|map|build …          # packs UI (ver `jlufw help`)
jlufw mod list
jlufw mod build  <oem.ufw> <nuevo.ufw> <mod>… [--set NOMBRE=VALOR] [--keep EN,ES]
```

- Si se omite `--key`, la **chipkey se detecta sola** (fallback `0xB165`).
- `pack` solo admite cambios **in situ** (mismo tamaño); recalcula todos los CRC y copia
  `tail.bin`/`blimit.bin` sin tocar (no son integridad de contenido; ver `../README.md §3`).

Ejemplo de ida y vuelta:
```bash
jlufw unpack reloj.ufw out/
# editar out/app/app.bin, out/ufw/isd_config.ini, etc. (manteniendo el tamaño)
jlufw pack reloj.ufw out/ reloj_mod.ufw
```

## GUI (**Fogg Watch Studio**, `jlufw-gui`)

```bash
cargo build --release -p jlufw-gui     # target/release/jlufw-gui
./target/release/jlufw-gui             # auto-abre el .ufw OEM del repo, o usa File -> Abrir .ufw
```
- **Panel izquierdo (`Pantallas Reales` / `Árbol .ufw`):** navega por los menús reales extraídos de `app.bin` (Menú Principal, Herramientas, Tarjetas Swipe, Ajustes, Estilos de Menú, 24 apps ANCS, 108 Deportes y pantallas C del SDK) o inspecciona el árbol completo del contenedor `.ufw`.
- **Escenario central: el firmware, ejecutándose.** `jlufw-emu` interpreta el código pi32v2 de `app.bin` (incluidas tus ediciones y mods); la GUI solo aporta hora, táctil, teclas, corona y valores de sensores. Nada de lo que se ve está dibujado a mano. Lo que falta en los ficheros sale con tramado magenta.
- **Panel derecho (9 herramientas integradas):**
  1. `Menús & Textos`: reordena o reemplaza entradas en las tablas reales de menús/tarjetas, edita el teclado 4×4 de la calculadora (`0x0ef764`), edita cualquiera de las 217 cadenas en 18 idiomas UTF-16LE in situ e inspecciona las 133 ventanas `CdGuiWindow`.
  2. `Sprites & Recursos`: imágenes internas de `app.bin`; carga de `.bin` / `.view` / `.res`.
  - `Pack UI`: galería, exportación y reemplazo de las imágenes de los packs; pone los iconos reales en el simulador.
  - `Mods`: elige mods, opciones e idiomas, compila e inyecta en el `.ufw` OEM.
  3. `Diseñador & Código C`: compositor visual de widgets arrastrables en pantalla + editor de código fuente C (`apps/watch/ui/`) sincronizado con el SDK `br28`.
  4. `Simular`: entradas del reloj (hora, sensor óptico, pasos, batería, esfera, fuente) y qué es exacto / qué falta.
  5. `SDK & Budget`: verificador de presupuesto de `app.bin` y compilador del SDK `br28` en 1 clic.
  6. `Diff`: comparador visual entre dos firmwares `.ufw`.
  7. `Hex`: inspector hexadecimal/strings y exportación/importación de miembros (con auto-padding `0xFF` para `app.bin`).

## Arquitectura

```
customizer/
├─ crates/jlufw/        # core (librería, sin deps externas):
│  └─ src/
│     ├─ lib.rs         # contenedor .ufw, FS flash.bin, budget, diff, parches ASCII
│     ├─ cipher.rs      # cifrado JieLi ENC (LFSR CRC16 fijo y por dirección)
│     ├─ crc.rs         # CRC-16/XMODEM
│     ├─ dial.rs        # decodificador y compositor pixel-faithful de esferas (.bin)
│     ├─ fw_ui.rs       # extractor y editor in situ de menús, UTF-16LE (18 idiomas), CdGuiWindow e imágenes de app.bin
│     ├─ view.rs        # decodificador de pantallas RU21 (.view)
│     ├─ res.rs         # decodificador de paquetes de recursos RU30 (.res)
│     └─ uipack.rs      # packs UI: códec de imagen, contenedor, emparejado y reconstrucción
├─ crates/jlufw-emu/    # intérprete pi32v2 + sustitutos de ROM, RTOS, GPU, flash y sensor óptico
├─ crates/jlufw-mods/   # mods en C: idiomas→huecos (lang.rs), ELF, compilación, enganche
├─ crates/jlufw-cli/    # binario CLI (info, unpack, pack, budget, diff, detect-key)
└─ crates/jlufw-gui/    # Fogg Watch Studio (egui/eframe): main.rs, simulator.rs, sdk_build.rs, diff_view.rs
```

## Flujo recomendado y precauciones de seguridad

### Flujo de trabajo recomendado
1. **Partir siempre de un `.ufw` original (OEM)** del mismo modelo de reloj como base/contenedor.
2. **Personalizar:**
   - *Cambios superficiales / quitar funciones:* `jlufw unpack` → parchear `app.bin` / `cfg_tool.bin` in situ → `jlufw pack`.
   - *Funcionalidades nuevas en C:* compilar `app.bin` con el toolchain pi32v2 + SDK `br28`, validar que cabe con `jlufw budget <orig.ufw> <app.bin>`, hacer padding con `0xFF` al tamaño del slot y empaquetar dentro del `.ufw` OEM con `jlufw pack`.
3. **Nunca flashear la imagen cruda generada por `make` del SDK** (lleva el `uboot` nativo, que no sabe hacer la reescritura OTA y brickea en silencio). `jlufw pack` conserva el `uboot.boot` OEM intacto.

### Precauciones obligatorias antes de flashear
- **La herramienta solo produce ficheros; no flashea el reloj.**
- **Recuperación preparada y probada de antemano:** el modo recuperación vive en la Boot ROM (no se borra aunque `app.bin` falle), pero si `app.bin` no arranca BLE/OTA necesitarás **conexión física por cable**:
  - *Oficial por puerto serie:* adaptador USB-TTL + herramienta `强制升级工具 4.0` + driver `serdrv`.
  - *USB-ISP:* dongle Pi Pico (`pi-pico-jl-dongle`) + `jl-uboot-tool` conectado a los pads `DP`/`DM`/`GND`.
  - **Recomendado:** si usas USB-ISP, haz un **volcado completo de la flash (`oem-dump.bin`, 4 MB)** *antes* del primer flasheo custom para preservar los datos únicos de tu unidad (`key_mac`, `VM`).
- **No deshabilitar BLE ni RCSP** en los parches de `app.bin` (`RCSP_MODE_EN` / `RCSP_USE_BLE`), o perderás el canal de actualización OTA inalámbrica.
- **Vigilar el presupuesto de flash (`jlufw budget`):** `app.bin` debe caber en el slot sin invadir `VM`; si el SDK es genérico/demo y no coincide con la placa del reloj (`board_ac701n_coding`), puede arrancar sin pantalla o sin BLE.
- **Batería ≥ 30 %** (o alimentación estable) durante todo el proceso OTA para evitar *brown-out* a mitad de escritura.
