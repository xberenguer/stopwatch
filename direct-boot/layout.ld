/* Direct load from the ESP32-S3 ROM, matching the Blood image. */
ENTRY(rust_entry)
EXTERN(step dirty_tiles paint_window inflate_masks)
MEMORY {
    dram (r)  : ORIGIN = 0x3fc98000, LENGTH = 0x8000
    iram (rx) : ORIGIN = 0x40380000, LENGTH = 0x8000
}
PHDRS {
    data PT_LOAD FLAGS(4);
    code PT_LOAD FLAGS(5);
}
SECTIONS {
    .dram : {
        KEEP(*(.masks))
        _masks_end = .;
        *(.rodata .rodata.*)
        . = ALIGN(4);
    } > dram :data
    .iram : {
        *(.literal .literal.*)
        __literal_end = .;
        *(.text .text.*)
        . = ALIGN(4);
    } > iram :code
    /DISCARD/ : { *(.comment .note* .eh_frame*) }
}
ASSERT(_masks_end - ADDR(.dram) == 824, "Expected rounded font")
ASSERT(ADDR(.iram) - 0x6f0000 + SIZEOF(.iram) <= ADDR(.dram), "Physical SRAM alias")
ASSERT(ADDR(.dram) + SIZEOF(.dram) <= 0x3fca0000, "Overlaps decoded masks")
