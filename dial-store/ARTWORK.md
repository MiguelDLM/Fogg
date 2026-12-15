# Arte para una esfera: cómo pedirlo a un modelo de imágenes

Esta guía sirve para pedir a un modelo de imágenes (IA) el arte de una esfera nueva, en una forma que
un agente pueda convertir en esfera sin retocar ni limpiar nada. Parte de lo aprendido al hacer
`dials/time-lord/`: un fondo limpio y una hoja de piezas separadas. Cómo se construye después la
esfera está en [`GUIDE.md`](GUIDE.md).

## 1. La idea

Del modelo de imágenes se saca **solo lo que no cambia y lo que se mueve**:

| Lo genera el modelo | Lo dibuja el agente con código (`build.py`) |
|---|---|
| El fondo, vacío | Hora, fecha, números y textos con valores (fuentes de `fonts/`) |
| Manecillas, tapa central | Barras y arcos de progreso, con su relleno |
| Iconos y piezas sueltas (corazón, logotipos, lámparas) | Rótulos curvos, números inclinados |
| Una vista final, solo como referencia | Fotogramas de animación (latido, destello, giro) |
| | Variantes (una zona / dos zonas) |

El fondo **no** debe traer datos pintados. Borrarlos de un diseño terminado deja manchas o zonas
borrosas (regla de `GUIDE.md` §10: nada borroso). Si el modelo los pinta igualmente, se regenera la
imagen en lugar de limpiarla.

## 2. Lo aprendido (por qué la instrucción pide lo que pide)

| Problema con Time Lord | Qué se pide |
|---|---|
| Limpiar un diseño terminado deja manchas | El fondo sin hora, números, manecillas ni barras rellenas |
| Barras e iconos tapados por adornos del fondo; hora y fecha mal colocadas | Zonas lisas y oscuras, sin nada detrás, donde irán los datos |
| Piezas recortadas sobre blanco: las doradas salen bien, las claras no | Piezas sobre un color plano que no exista en el diseño (verde `#00FF00`), en PNG, no JPG |
| El centro de giro de las manecillas había que medirlo a ojo | Manecillas verticales, apuntando arriba, con el centro de giro marcado como un círculo |
| El hueco interior de las manecillas ("línea transparente por dentro") | El hueco pintado con el mismo verde del fondo de la hoja |
| El firmware gira las manecillas sin suavizado | Trazos firmes, sin filigrana fina, con contraste contra el fondo |
| La pantalla tiene 16 bits de color (RGB565) | Evitar degradados muy suaves en zonas grandes |
| La vista final fue la mejor guía de posiciones y colores | Pedirla también, aunque no se use como fondo |

## 3. La instrucción

Copia el bloque y rellena solo **THEME**. Está en inglés porque los modelos de imágenes suelen
seguirlo mejor; THEME puede ir en español. El resto fija la forma de la entrega y no se cambia.

```text
THEME:
[Temática, estilo, paleta y ambientación.
 Qué datos muestra la esfera y dónde. Ejemplo: hora digital grande al centro,
 fecha debajo, batería en un arco arriba a la izquierda, pasos arriba a la
 derecha, pulso en un círculo abajo.
 Si lleva manecillas: cuáles (hora, minuto, segundo) y su estilo.
 Iconos: corazón, batería, pasos, otros.
 Piezas decorativas especiales (lámparas, logotipos) que deban ir aparte.]

DELIVERABLES - produce exactly three separate images:

IMAGE 1 - "mockup": the finished smartwatch face as it would look on a round
AMOLED screen, showing the time 10:08:36, date THU 12 DEC 2026, battery 76 %,
6420 steps, 72 BPM. Square 1:1, the round face filling the frame. This is only
a reference for layout and colors.

IMAGE 2 - "background": exactly the same face as IMAGE 1, same framing and
scale, but EMPTY: no digits, no time, no date, no text that shows a value, no
hands, no progress bar fills, no icons that will be placed separately.
Keep fixed decoration, frames, bezel, static labels and empty gauge tracks.
Where each value will appear, leave a plain, dark, low-detail area (a clean
panel or an empty track) with nothing behind it. Square 1:1, at least
1400 x 1400 px, the circular face centered and touching the edges, nothing
important in the outer 2 % of the circle. No vignette outside the circle,
no watermark.

IMAGE 3 - "parts sheet": every separate part, on a perfectly flat pure green
background (#00FF00, no gradient, no shadow, no texture). Green must not appear
in any part. Parts laid out in a grid, at least 60 px of empty green between
parts, no part touching another or the edge, no labels or text on the sheet.
Same art style and lighting as IMAGE 1, drawn at the same scale as IMAGE 2.
Include:
- hour hand, minute hand, second hand: each drawn vertically, pointing
  straight UP, with its pivot as a small clear circle; any hollow or
  see-through area inside a hand filled with the same flat green; solid
  shapes, strokes at least 1 % of the face width thick, no fine filigree,
  no drop shadow;
- the center cap (the disc that covers the pivot), on its own;
- each icon on its own: [heart, battery, steps, ...], flat front view, no glow
  spilling onto the green;
- [other parts: lamp, logos, ...].

STYLE RULES for all images: crisp edges, high contrast between the value
areas and their background, avoid large smooth subtle gradients (the screen
has 16-bit color), no lens blur, no noise, no photographic depth of field.
Output PNG.
```

Para una esfera solo digital, en IMAGE 3 basta con los iconos: quita la línea de las manecillas y la
de la tapa central.

## 4. La entrega

Crea una carpeta `dials/<id>/src/` (el `<id>` en minúsculas, con guiones: `time-lord`) con:

| Archivo | Contenido |
|---|---|
| `mockup.png` | IMAGE 1, la vista final |
| `background.png` | IMAGE 2, el fondo vacío |
| `parts.png` | IMAGE 3, la hoja de piezas sobre verde |
| `brief.txt` | Lo de abajo |

`brief.txt`, en texto libre:

- nombre de la esfera (en español y en inglés si quieres los dos);
- tipo:
  - digital;
  - analógica;
  - híbrida (manecillas y hora digital con la misma hora);
  - dual (la hora digital es la local y las manecillas marcan la segunda zona horaria);
- qué datos muestra y dónde, si no se ve claro en el mockup;
- animaciones: qué pieza y cómo (destello, latido, giro);
- si quieres varias versiones (por ejemplo una zona y dos zonas, como `time-lord` y `time-lord-dual`).

## 5. Comprobación antes de entregar

- [ ] `background.png` no tiene ningún número, hora, fecha, manecilla ni barra rellena.
- [ ] Encuadre y escala de `background.png` iguales a los de `mockup.png`: el círculo toca los cuatro bordes.
- [ ] Las zonas donde irán los datos son lisas, sin adornos detrás.
- [ ] `parts.png` tiene un fondo verde plano, sin sombras ni degradados, y ninguna pieza tiene verde propio.
- [ ] Las manecillas apuntan hacia arriba, con el centro de giro visible, y no se tocan entre sí.
- [ ] Todo en PNG.

Si una imagen no cumple, se regenera esa imagen; no hace falta repetir las otras.

## 6. Para el agente que la procesa

- El fondo se usa tal cual: se recorta al círculo (como `DISC` en `dials/time-lord/build.py`) y se
  escala a 466 × 466. Si trae datos pintados, se pide otra imagen; no se borran (`GUIDE.md` §10).
- Las piezas se recortan del verde por color (alfa según la distancia al verde, y color sin la mezcla
  con el verde en los bordes). Se escalan con el factor del fondo: `466 / diámetro del círculo`.
- El centro de giro de cada manecilla es el centro del círculo marcado. En el elemento,
  `cty` = x desde el borde izquierdo y `ctx` = alto − 1 − y (`GUIDE.md` §3).
- Posiciones, colores y tamaños de letra se miden sobre `mockup.png` (`GUIDE.md` §4, paso 5). Los
  números, la fecha, las barras y los rótulos se dibujan con `dialkit` y las fuentes de `fonts/`.
- Si una pieza del mockup no está en `parts.png`, se pide; no se recorta del mockup.
