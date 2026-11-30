/* SPDX-License-Identifier: GPL-2.0-or-later */
/* The Doom blob. build.py passes (--defsym):
 *   CODE_ADDR  CPU address of the blob in the external flash (0x4000000 + flash offset)
 *   CODE_SIZE  room for it there
 *   RAM_ADDR   start of the PSRAM range the blob owns, RAM_SIZE its length
 *   HEAP_SIZE  newlib's heap (Doom mallocs a few KB at start; the zone takes the rest)
 *   WAD_ADDR   CPU address of the WAD image (mkimage.py), WAD_LEN its length */
MEMORY
{
    EXT (rx) : ORIGIN = CODE_ADDR, LENGTH = CODE_SIZE
    RAM (rw) : ORIGIN = RAM_ADDR, LENGTH = RAM_SIZE
}
SECTIONS
{
    .text : { KEEP(*(.text.api)) *(.text*) *(.rodata*) . = ALIGN(4); } > EXT
    .data : { . = ALIGN(4); _data_start = .; *(.data*) *(.sdata*) . = ALIGN(4); _data_end = .; } > RAM AT > EXT
    _data_load = LOADADDR(.data);
    _blob_end = _data_load + SIZEOF(.data);
    .bss (NOLOAD) : { _bss_start = .; *(.bss*) *(.sbss*) *(COMMON) . = ALIGN(16); _bss_end = .; } > RAM
    _heap_start = _bss_end;
    _heap_end = _heap_start + HEAP_SIZE;
    _zone_start = _heap_end;
    _zone_end = RAM_ADDR + RAM_SIZE;
    _ram_start = RAM_ADDR;          /* doom_api.ram_start: the allocator block, before any .data alignment */
    fm1_wad_image = WAD_ADDR;
    /DISCARD/ : { *(.comment) *(.note*) }
}
