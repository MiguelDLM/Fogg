# `pi32v2` Toolchain & SDK Setup (`firmware/sdk-build/`)

Helper scripts for installing the JieLi `pi32v2` LLVM cross-compiler toolchain on Linux.

## Scripts

| Script | Purpose |
|---|---|
| `setup-toolchain.sh` | Downloads and installs the `pi32v2` toolchain (`clang`, `ld.lld`, `objcopy`) into `firmware/sdk-build/toolchain/` (gitignored) |
| `clone-sdk.sh` | Clones the public JieLi `br28` reference SDK |
| `build-sdk.sh` | Builds the reference SDK into `sdk.elf` and `app.bin` |

## Usage

For compiling C mods with `jlufw-mods`, only the toolchain is required:

```bash
./firmware/sdk-build/setup-toolchain.sh
```
