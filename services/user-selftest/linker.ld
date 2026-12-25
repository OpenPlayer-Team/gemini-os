/* GEMINI-OS user program linker script: statically linked at 0x400000. */
ENTRY(_start)

SECTIONS
{
    . = 0x400000;

    .text ALIGN(0x1000) : {
        *(.text._start)
        *(.text .text.*)
    }

    .rodata ALIGN(0x1000) : {
        *(.rodata .rodata.*)
    }

    .data ALIGN(0x1000) : {
        *(.data .data.*)
        *(.got)
    }

    .bss ALIGN(0x1000) : {
        *(.bss .bss.*)
        *(COMMON)
    }

    /DISCARD/ : {
        *(.eh_frame)
        *(.eh_frame_hdr)
        *(.comment)
        *(.note*)
        *(.gnu*)
    }
}
