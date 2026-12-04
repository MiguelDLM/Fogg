## Fogg v0.9.0

**Importante / Important:** esta es la primera versión firmada con la clave fija del proyecto. Las anteriores (v0.8.x) salieron firmadas cada una con una clave distinta, así que Android no deja instalar esta encima: **exporta tus datos (Ajustes → Exportar), desinstala Fogg e instala esta una sola vez**. Desde aquí, Fogg se actualiza sola (Ajustes → Actualizaciones de Fogg).
*This is the first release signed with the project's fixed key. Earlier ones (v0.8.x) were each signed with a different key, so Android will not install this one over them: **export your data (Settings → Export), uninstall Fogg and install this one once**. From here on Fogg updates itself (Settings → Fogg updates).*

### Novedades / What's new
- **Actualizaciones desde la app:** busca la última versión en GitHub (una vez al día, desactivable), avisa con una notificación, descarga, verifica el SHA-256 y la firma, e instala con el instalador de Android. No se envía ningún dato tuyo.
- **Mascota virtual (Magdymon):** crece con tus pasos. Cumplir la meta la fortalece; quedarse corto la engorda. Tres dificultades (exigente, progresiva, adaptativa). Se ve en la app (pantalla propia y dentro del medidor de pasos) y en el reloj con la app *Mascota* de la tienda. Solo con el firmware Fogg.
- **Sincronización en segundo plano:** los datos de salud se traen al conectar y a las 13:00, 18:00, 21:00 y 00:10, aunque la app esté cerrada.
- **Tienda de apps del reloj** (firmware Fogg): instalar y quitar apps por Bluetooth (Notas, Radar del Dragón, Omnitrix, Mascota), con sus pantallas en el teléfono.
- **Firmware Fogg desde el teléfono:** migración desde el firmware original con parches (sin binarios del fabricante), copia de seguridad del reloj, y el nuevo `app-host` (ABI 4).
- Y además: OTA RCSP, paquetes de UI, AGPS, respuestas rápidas por SMS, editor de imagen del reloj, registro del reloj y correcciones de salud.

### Requisitos / Requirements
- Android 7.0 o superior.
- Las funciones del reloj marcadas *Fogg* necesitan el firmware Fogg (Dispositivo → Firmware Fogg).
