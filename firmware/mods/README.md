# Mods para el firmware OEM

Un mod es una carpeta con `mod.txt` y C. `jlufw` lo compila con pi32v2, lo coloca en el espacio de
los idiomas que descartas y cambia un puntero del firmware para que lo llame.

```bash
../sdk-build/setup-toolchain.sh                 # una vez
jlufw mod list
jlufw mod build OEM.ufw nuevo.ufw second-timezone my-qr \
      --set TZ_OFFSET_MIN=-360 --set 'TZ_LABEL=u"CDMX"' --set QR_DATA="WIFI:T:WPA;S:red;P:clave;;"
```

| Mod | Qué hace | Dónde |
|---|---|---|
| `second-timezone` | Segunda hora sobre cualquier esfera | Esfera (no la siempre activa) |
| `my-qr` | QR propio sin teléfono | Ajustes → App QR code (sustituye al original) |
| `mem-read` | Lee flash externa, flash interna o RAM por Bluetooth (clave `07F0`): copia del pack UI | Lecturas `07xx` (`io_read`; las demás claves siguen igual) |
| `hello-app` | Plantilla de app interactiva propia (contador + batería + vibración) con icono 80×80 y título EN/ES en los 5 estilos de menú | Sustituye a Tensión (`0x152598`, `app_id = 7`) |

## `mod.txt`
```text
name        Título
target      thunder_v006             # targets/<nombre>.txt
source      main.c                   # repetible
define      NOMBRE valor             # opción (editable en la GUI y con --set)
qr          QR_DATA texto            # genera QR_DATA_SIZE y QR_DATA_bits[] en gen.h
image       FOTO foto.png rgb565     # genera `const fw_image_t FOTO` en gen.h (o rgba5658)
menu_icon   bp_icon icon.png rgba5658 # sustituye el icono 80×80 en los 5 estilos de menú (embebido)
menu_title  bp_title EN My App       # sustituye el título en la tabla de 18 idiomas (EN = respaldo)
menu_title  bp_title ES Mi App
hook        slot funcion             # `orig_funcion` es lo que había antes: encadénalo
```

## Reglas
- API en `targets/fogg.h`. Pantalla redonda 466×466.
- **Solo código y `const`**: el mod vive en flash; las variables globales se rechazan al enlazar.
- La función de dibujo se llama en cada repintado: sin bucles largos ni esperas.
- Se parte siempre del `.ufw` OEM (se comprueba longitud y CRC). Para añadir un mod, recompila con todos.
- Los idiomas descartados siguen en la lista del reloj, pero muestran inglés.

## Añadir un slot
Un slot es un puntero a función en `.data`: offset en `app.bin` = dirección RAM + `0x264dc`. Los
callbacks de dibujo están en `widget + 0x14` (widgets de cada ventana en la pestaña *Ventanas*).

> Nada de esto se ha probado en un reloj. No flashees sin una vía de recuperación por cable probada.
