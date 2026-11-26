# sdk-build — build reproducible de firmware JieLi br28/br35 en Linux

Scripts para, desde Linux x86-64, obtener el toolchain pi32v2, clonar un SDK de JieLi y
compilarlo a `sdk.elf` + `app.bin`. Reproduce el camino verificado el 2026-11-23 (SDK
soundbox br28 completo → `app.bin` de 924 KB). **Clean-room**: estos scripts son nuestros y
solo usan descargas/clones públicos del fabricante; no redistribuyen código de JieLi.

## Uso

```bash
cd firmware/sdk-build
./setup-toolchain.sh                 # baja+extrae el toolchain pi32v2 -> ./toolchain, imprime TOOL_DIR
./clone-sdk.sh soundbox-br28         # clona el SDK br28 completo -> ./sdks/ac701n_soundbox_sdk
./build-sdk.sh ./sdks/ac701n_soundbox_sdk   # -> cpu/br28/tools/{sdk.elf, app.bin}
```

Atajos de `clone-sdk.sh`:
- `soundbox-br28` → `ac701n_soundbox_sdk` (**br28/AC701N, completo, compila**; base de pipeline).
- `watch-br35` → `707_lite_lvgl/jieli_sdk_code` (**br35/AC707N, tiene `apps/watch`**; referencia de la capa de reloj — no es br28).

Requisitos: `git`, `curl`, `tar(xz)`, `make`, `ulimit -n` alto (los scripts lo suben a 8192),
~1 GB de disco. Solo Linux x86-64 (el toolchain y el post-build son ELF de Linux).

## Qué hace `build-sdk.sh`
1. Detecta el dir con el `Makefile` (`<repo>/sdk` en el soundbox) y el `cpu/` (br28/br35).
2. **Arregla el casing de las `.a`** (gotcha de Linux): el Makefile, hecho en Windows, pide p.ej.
   `lib_plateReverb_adv.a` cuando el fichero es `lib_platereverb_adv.a`; crea el symlink.
3. `make pre_build` (genera `sdk.ld` con clang) → `make cpu/<cpu>/tools/sdk.elf` con `TOOL_DIR` override.
4. `objcopy` de las secciones → **`app.bin`** vía el `download.sh` del propio SDK (tolera que falle
   en `host-client`/`strip-ini`, propietarios que no usamos).

No usa wine. Para empaquetar `app.bin` en un `.ufw` usa nuestro `jlufw` (swap + CRCs).

## ⚠️ Antes de flashear (lecciones, ver `../EXTERNAL_RESEARCH.md` y `../VENDOR_DOCS.md`)
- **Flujo correcto:** partir siempre de un **`.ufw` OEM del mismo producto** como base, validar el tamaño con `jlufw budget` y hacer *splice* del `app.bin` compilado dentro de ese `.ufw` con `jlufw pack` (con padding `0xFF` al tamaño exacto del slot).
- **Nunca flashees la imagen cruda del `make`** (lleva el **uboot nativo**, que no sabe hacer la reescritura del OTA → **brickea en silencio**).
- **No deshabilites BLE ni RCSP** en `app_config.h` / tus parches: si el nuevo `app.bin` no levanta el servicio BLE/RCSP, pierdes el canal OTA inalámbrico y solo podrás recuperar por cable.
- **Configuración de placa:** compilar con un SDK demo (`CONFIG_BOARD_701N_DEMO`) sin adaptar pines/LCD/PMU de tu reloj (`board_ac701n_coding`) puede dejar la pantalla en negro o sin arranque de BLE.
- **Recuperación probada antes de flashear:** aunque la Boot ROM siempre permite recuperar por cable, valida antes de flashear que tienes operativa la vía oficial por serie (`强制升级工具 4.0` + USB-TTL) o el dongle USB-ISP (`pi-pico-jl-dongle` + `jl-uboot-tool` en `DP`/`DM`/`GND`). Con USB-ISP, saca un **dump completo de 4 MB (`oem-dump.bin`)** antes del primer flasheo custom.
- **Batería ≥ 30 %** durante la transferencia/escritura OTA para evitar *brown-out*.

## Disponibilidad de SDK (búsqueda 2026-11-23)
El GitLab público de JieLi (`gitlab.zh-jieli.com`, API/clone HTTPS anónimos) tiene **74 proyectos**.
Para **br28/AC701N**: `soundbox` (completo), `leaudio`, `wireless mic`, `cat1`, y `ai_test/701n`
(auriculares). **No hay un SDK de *reloj* br28 (`apps/watch`) público.** El SDK de reloj completo
más cercano es **`707_lite_lvgl/jieli_sdk_code`** pero es **br35/AC707N** (chip hermano): vale como
referencia de la capa de reloj+LVGL, no para un `app.bin` br28 intercambiable.

→ Para modificar **este reloj** (Kronos Thunder, br28) hacen falta, por orden de preferencia:
1. El **SDK de reloj br28 íntegro del fabricante** (`board_ac701n_coding`) — canal del usuario; no público.
2. **Parchear el `app.bin` actual** con `jlufw` (cambios pequeños / quitar funciones) — sin SDK.
3. El soundbox br28 como base y portar la capa de reloj (esfuerzo alto).
