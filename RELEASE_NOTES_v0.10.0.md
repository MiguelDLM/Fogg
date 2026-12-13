## Fogg v0.10.0

Se instala encima de la v0.9.0 y conserva tus datos. Si ya tienes la v0.9.0, Fogg te la ofrecerá sola (Ajustes → Actualizaciones de Fogg).
*Installs over v0.9.0 and keeps your data. If you have v0.9.0, Fogg offers it by itself (Settings → Fogg updates).*

### Novedades / What's new
- **Tienda de esferas:** la sección de esferas tiene ahora tres pestañas: Tienda (la primera), Crear y Desde archivo. La tienda muestra las esferas en cuadrícula, con las animadas en movimiento, y al tocar una se ve en grande. Las esferas están firmadas y se comprueban antes de enviarlas al reloj.
  *Watch face store: the watch faces section has three tabs: Store (first), Create and From file. The store shows the faces in a grid, animated ones moving, and a tap shows one large. Faces are signed and checked before they are sent to the watch.*
- **Abrir y compartir con Fogg:** las esferas y los archivos de Fogg se pueden abrir desde otras apps o compartir hacia Fogg.
  *Open and share with Fogg: faces and Fogg files can be opened from other apps or shared to Fogg.*
- **Firmware Fogg 1.1.0 y 1.2.0:** menú principal con apps de la tienda fijadas, tarjetas junto a la esfera elegidas desde la app, números inclinados en las esferas y segunda zona horaria (la primera ciudad del Reloj mundial). La app avisa si una esfera necesita un firmware más nuevo que el del reloj.
  *Fogg firmware 1.1.0 and 1.2.0: main menu with pinned store apps, cards next to the face chosen from the app, inclined numbers on faces and a second time zone (the first world clock city). The app warns when a face needs newer firmware than the watch has.*

### Correcciones / Fixes
- **Reconexión:** tras actualizar o reiniciar el reloj, la app ya no lo olvida (antes solo volvía con el QR): reintenta limpiando la caché Bluetooth del teléfono y corta las conexiones que se quedan a medias.
  *Reconnection: after the watch is updated or restarts, the app no longer forgets it (it used to come back only with the QR): it retries with the phone's Bluetooth cache cleared and drops half-open connections.*
- **Cambiar de reloj:** al elegir otro reloj, la app ya no vuelve al anterior.
  *Switching watches: picking another watch no longer goes back to the previous one.*
- **Tienda con mala conexión:** muestra al momento la última lista y la actualiza cuando llega; reintenta y dice por qué falla.
  *Store on a poor connection: shows the last list at once and updates it when the new one arrives; retries and says why it fails.*
- **Esferas con segunda zona horaria:** ya se descargan (fallaban con "element 7: type").
  *Faces with a second time zone: they download now (they failed with "element 7: type").*
- **Nuevas versiones del firmware Fogg:** se detectan en minutos, no en horas, y si la comprobación falla la app lo dice.
  *New Fogg firmware versions: found within minutes, not hours; a failed check is reported.*

### Requisitos / Requirements
- Android 7.0 o superior.
- Las funciones del reloj marcadas *Fogg* necesitan el firmware Fogg (Dispositivo → Firmware Fogg).
