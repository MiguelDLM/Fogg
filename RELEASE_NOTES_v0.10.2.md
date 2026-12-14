## Fogg v0.10.2

Se instala encima de la versión anterior y conserva tus datos.
*Installs over the previous version and keeps your data.*

### Novedades / What's new
- **La tienda muestra solo las esferas que tu reloj dibuja bien:** las que necesitan una versión del firmware Fogg más nueva que la del reloj (o el firmware Fogg, si el reloj tiene el de serie) ya no aparecen. Si el reloj no está conectado, se usa la última versión que la app vio en él.
  *The store shows only the faces your watch draws as designed: those needing a newer Fogg firmware than the watch has (or Fogg firmware at all, on a stock watch) no longer appear. When the watch is not connected, the last version the app saw on it is used.*
- **Variantes de una esfera en una sola casilla:** con un selector debajo (por ejemplo, Time Lord: «1 zona | 2 zonas»). Las esferas con dos zonas horarias llevan la marca «Dual».
  *Variants of a face in one tile: with a selector underneath (for example, Time Lord: "1 zone | 2 zones"). Faces with two time zones carry a "Dual" badge.*
- **Esferas con la segunda zona en las manecillas** (firmware Fogg 1.3.0): se descargan y se envían.
  *Faces with the second time zone on the hands (Fogg firmware 1.3.0): they download and send.*

### Correcciones / Fixes
- **Tiendas sin conexión con datos móviles:** algunas redes móviles no llegan a GitHub Pages ("failed to connect to migueldlm.github.io … after 10000ms") y no se podía descargar ninguna esfera. Ahora la tienda de esferas, la de apps y las actualizaciones del firmware Fogg prueban tres copias de los mismos archivos (GitHub Pages, GitHub raw y jsDelivr). Todo va firmado y cada archivo se comprueba con su SHA-256, así que da igual de cuál venga. Una copia que no responde cede el paso a la siguiente en 6 s.
  *Stores on mobile data: some mobile networks cannot reach GitHub Pages and no face could be downloaded. The face store, the app store and Fogg firmware updates now try three copies of the same files (GitHub Pages, GitHub raw and jsDelivr). Everything is signed and every file is checked by its SHA-256, so any copy will do. A copy that does not answer gives way to the next one within 6 s.*

### Requisitos / Requirements
- Android 7.0 o superior.
- Las funciones del reloj marcadas *Fogg* necesitan el firmware Fogg (Dispositivo → Firmware Fogg).
