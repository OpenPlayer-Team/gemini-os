/* Low-half ELF64 executable loaded by the GEMINI-OS Ring 3 ELF loader.
 * Every PT_LOAD segment starts on a 4 KiB boundary so the loader can map it
 * page by page with user/supervisor and NX flags. */
OUTPUT_FORMAT(elf64-x86-64)
ENTRY(_start)

PHDRS
{
    text PT_LOAD FLAGS(0x05);   /* read, execute */
    rodata PT_LOAD FLAGS(0x04); /* read */
    data PT_LOAD FLAGS(0x06);   /* read, write */
}

SECTIONS
{
    . = 0x0000000000400000;

    .text : {
        *(.text .text.*)
    } :text

    . = ALIGN(CONSTANT(MAXPAGESIZE));

    .rodata : {
        *(.rodata .rodata.*)
    } :rodata

    . = ALIGN(CONSTANT(MAXPAGESIZE));

    .got : {
        *(.got)
    } :data

    .data : {
        *(.data .data.*)
    } :data

    .bss : {
        *(.bss .bss.*)
        *(COMMON)
    } :data

    /DISCARD/ : {
        *(.eh_frame*)
        *(.note .note.*)
        *(.comment)
    }
}
