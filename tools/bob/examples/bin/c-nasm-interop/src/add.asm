default rel

; The names of C functions start with an underscore on macOS
%ifidn __?OUTPUT_FORMAT?__, macho64
    %define add_function _add
    build_version macos, 11, 0
%else
    %define add_function add
%endif

section .text

global add_function
add_function:
%ifidn __?OUTPUT_FORMAT?__, win64
    lea eax, [rcx + rdx]
%else
    lea eax, [rdi + rsi]
%endif
    ret

%ifidn __?OUTPUT_FORMAT?__, elf64
section .note.GNU-stack noalloc noexec nowrite progbits
%endif
