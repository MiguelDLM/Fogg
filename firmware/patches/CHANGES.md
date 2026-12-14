# Fogg firmware versions

`release.sh` takes the notes of each version from here: the text under its `## MAJOR.MINOR.PATCH` heading
is shown in the phone app when it offers the update. Newest first.

## 1.4.1
- Cambiar de esfera es casi instantáneo: el reloj ya no copia la esfera entera cada vez, solo su cabecera (menos de 3 KB), y lee las imágenes donde está guardada.

## 1.4.0
- Tus esferas en lugar de las de fábrica: el reloj puede guardar varias esferas tuyas y mostrarlas en su selector y al deslizar en la esfera. Se activa y se gestiona desde la app (Dispositivo → Esferas del reloj, app 0.11.0 o posterior), después de hacer la copia del reloj. Mientras no lo actives, el reloj funciona igual que antes.
- Más espacio para esferas si quitas los caracteres chinos y japoneses de la fuente del reloj (desde la misma sección de la app).

## 1.3.0
- Esferas con doble hora en manecillas: en los diales preparados para ello (Time Lord Dual), la hora digital es la tuya y las manecillas marcan la de la primera ciudad del Reloj mundial.
- Esferas: las manecillas ya pasan por encima de los números inclinados (batería, pasos…), como en el diseño; antes los números quedaban encima de ellas.

## 1.2.0
- Esferas con segunda zona horaria: los diales de la tienda preparados para ello muestran la hora de la primera ciudad del Reloj mundial (la que se añade desde la app, en Reloj mundial), con su nombre, AM/PM y si allí ya es el día siguiente o aún el anterior.

## 1.1.0
- Menú principal: la misma lista en los 5 estilos (Lista, Panal, Burbujas, Cuadrícula, Rodillo). Todos tienen ahora los atajos (Ajustes, brillo, no molestar…), Herramientas (la linterna) y Apps, sin el Altímetro repetido. Fuera Tensión y Estrés, que no miden nada.
- Apps de la tienda en el menú principal: desde la app (Dispositivo → Menú principal) se fijan apps instaladas, que se abren directamente con su icono; también se ordena y se elige qué apps del reloj salen. Fuera también la Bolsa.
- Tarjetas junto a la esfera: desde la app se eligen cuáles se muestran y en qué orden (Dispositivo → Tarjetas).
- Esferas: los números de batería, pasos, pulso y calorías pueden ir inclinados, siguiendo los medidores, como en los diales de la tienda que lo usan.

## 1.0.0
Primera versión numerada. El reloj anuncia la versión Fogg y la app ofrece las actualizaciones.
- Menú de apps: una app por fila, con el nombre completo junto a su icono (la rejilla cortaba los nombres).
- Incluye: lectura de memoria para copias (mem-read), imagen propia (static-image) y tienda de apps (app-host, ABI 4).
