/* GEMINI-OS x86_64 kernel linker script (Limine boot protocol, base revision 6).
 *
 * The executable is linked in the top 2 GiB of the address space, as required
 * by the Limine protocol. `.limine_requests` lives in its own read/write
 * segment together with the start/end markers so the bootloader can find the
 * requests and patch their response pointers.
 */

OUTPUT_FORMAT(elf64-x86-64)
ENTRY(_start)

PHDRS
{
    limine_requests PT_LOAD FLAGS(0x06); /* read, write */
    text PT_LOAD FLAGS(0x05);            /* read, execute */
    rodata PT_LOAD FLAGS(0x04);          /* read */
    data PT_LOAD FLAGS(0x06);            /* read, write */
}

SECTIONS
{
    . = 0xffffffff80000000;

    .limine_requests : {
        KEEP(*(.limine_requests_start))
        KEEP(*(.limine_requests))
        KEEP(*(.limine_requests_end))
    } :limine_requests

    . = ALIGN(CONSTANT(MAXPAGESIZE));

    .text : {
        *(.text .text.*)
    } :text

    . = ALIGN(CONSTANT(MAXPAGESIZE));

    .rodata : {
        *(.rodata .rodata.*)
    } :rodata

    .note.gnu.build-id : {
        *(.note.gnu.build-id)
    } :rodata

    . = ALIGN(CONSTANT(MAXPAGESIZE));

    .got : {
        *(.got)
    } :data

    .got.plt : {
        *(.got.plt)
    } :data

    .data : {
        *(.data .data.*)
    } :data

    /* .bss is deliberately the last thing mapped to the data segment so the
     * ELF file does not have to store its zero bytes. */
    .bss : {
        *(.bss .bss.*)
        *(COMMON)
    } :data

    /DISCARD/ : {
        *(.eh_frame*)
        *(.note .note.*)
    }
}
