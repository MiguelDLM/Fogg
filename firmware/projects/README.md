# Firmware Projects (`firmware/projects/`)

A project is a self-contained folder opened by `jlufw-gui` (**File → Open project…** or **Projects** tab) that groups:
- `project.txt` — paths to the OEM `.ufw`, dumped `ui_pack.bin` / `fonts.bin`, active languages, and mods
- `mods/` — local C mods belonging to the project
- `build/` — compiled `.ufw` outputs (gitignored for user projects)

## Included Template
- [`ejemplo-contador/`](ejemplo-contador/) — starter project template demonstrating `project.txt` and a custom app mod (`hello-app`).

User-created projects (e.g. base projects created from watch dumps) are automatically excluded by `.gitignore` so proprietary firmwares and dumps are never committed.
