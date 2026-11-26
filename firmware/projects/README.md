# Proyectos de firmware (`firmware/projects/`)

Cada subcarpeta con un `project.txt` es un proyecto independiente que puede crear o editar un agente de IA y abrirse directamente en `jlufw-gui` (pestaña **Proyectos**) para:
1. Previsualizar y ajustar textos, iconos y opciones.
2. **Guardar proyecto** (actualiza `project.txt` y cada `mod.txt` en disco para que otro agente pueda revisarlo).
3. Compilar y probar en el **Simulador** interactivo (`jlufw-emu`, usando el `ui_pack.bin` y `fonts.bin` reales de tu carpeta `backup`).
4. Ejecutar la **validación automática** (arranque, los 5 estilos de menú, app sustituida y BLE/RCSP vivo).
5. **Enviar al reloj (OTA)** solo cuando todos los tests de validación pasan.

## Formato de `project.txt`
```text
name        Nombre del proyecto
target      thunder_v006
oem         ruta/al/OEM.ufw
backup      ruta/a/tu/carpeta_backup    # opcional: carga ui_pack.bin, fonts.bin y dial.bin en el emulador
keep        EN,ES                       # idiomas conservados (EN obligatorio)
mod         mods/mi-app                 # repetible; relativo al proyecto (o ruta a firmware/mods/…)
```
