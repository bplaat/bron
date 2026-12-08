; A portable native GUI alert program written in assembler
; Written by Bastiaan van der Plaat (https://bplaat.nl/)
;
; Supports:
; - windows x86_64
; - macos x86_64, arm64
; - linux x86_64, arm64 (with zenity, the GTK dialog tool of GNOME desktops)
;
; Build instructions:
; - build: ./build-portable.mjs alert.s
; - windows: ./alert.com
; - unix: sh ./alert.com

%include 'libportable.s'
%include 'libarm64.s'

%define HWND_DESKTOP 0
%define MB_OK 0

%define NSApplicationActivationPolicyRegular 0
%define YES 1

%define macho_libraries_count 3
%macro macho_libraries 0
    macho_library cocoa, '/System/Library/Frameworks/Cocoa.Framework/Versions/A/Cocoa'
    macho_library libsystem, '/usr/lib/libSystem.B.dylib'
    macho_library libobjc, '/usr/lib/libobjc.A.dylib'
%endmacro
%macro macho_bindings 0
    db BIND_OPCODE_SET_DYLIB_ORDINAL_IMM | 3
    db BIND_OPCODE_SET_TYPE_IMM | BIND_TYPE_POINTER

    db BIND_OPCODE_SET_SYMBOL_TRAILING_FLAGS_IMM, '_objc_getClass', 0
    db BIND_OPCODE_SET_SEGMENT_AND_OFFSET_ULEB, 0
    db BIND_OPCODE_DO_BIND

    db BIND_OPCODE_SET_SYMBOL_TRAILING_FLAGS_IMM, '_objc_msgSend', 0
    db BIND_OPCODE_DO_BIND

    db BIND_OPCODE_SET_SYMBOL_TRAILING_FLAGS_IMM, '_sel_registerName', 0
    db BIND_OPCODE_DO_BIND

    db BIND_OPCODE_DONE
%endmacro

header HEADER_X86_64 | HEADER_ARM64

; ########################################################################################

section_text

; Windows code
_windows_start:
    mov ecx, MB_OK
    lea rdx, [message_title]
    lea rsi, [message_text]
    mov edi, HWND_DESKTOP
    call MessageBoxA

    mov edi, 0
    call ExitProcess

ms_abi_stub ExitProcess, 1
ms_abi_stub MessageBoxA, 4

; ########################################################################################

; macOS Code
_macos_start:
    ; rbx = app or alert, r12 = string
    push rbp
    mov rbp, rsp
    push rbx
    push r12

    ; app = objc_msgSend(objc_getClass("NSApplication"), sel_registerName("sharedApplication"));
    lea rdi, [NSApplication]
    call objc_getClass
    mov rbx, rax
    lea rdi, [sharedApplication]
    call sel_registerName
    mov rsi, rax
    mov rdi, rbx
    call objc_msgSend
    mov rbx, rax

    ; objc_msgSend(app, sel_registerName("setActivationPolicy:"), NSApplicationActivationPolicyRegular);
    lea rdi, [setActivationPolicy]
    call sel_registerName
    mov rsi, rax
    mov rdi, rbx
    mov edx, NSApplicationActivationPolicyRegular
    call objc_msgSend

    ; objc_msgSend(app, sel_registerName("activateIgnoringOtherApps:"), YES);
    lea rdi, [activateIgnoringOtherApps]
    call sel_registerName
    mov rsi, rax
    mov rdi, rbx
    mov edx, YES
    call objc_msgSend

    ; alert = objc_msgSend(objc_getClass("NSAlert"), sel_registerName("new"));
    lea rdi, [NSAlert]
    call objc_getClass
    mov rbx, rax
    lea rdi, [new]
    call sel_registerName
    mov rsi, rax
    mov rdi, rbx
    call objc_msgSend
    mov rbx, rax

    ; objc_msgSend(alert, sel_registerName("setMessageText:"), nsstring("Hello World!"));
    lea rdi, [message_title]
    call nsstring
    mov r12, rax
    lea rdi, [setMessageText]
    call sel_registerName
    mov rsi, rax
    mov rdi, rbx
    mov rdx, r12
    call objc_msgSend

    ; objc_msgSend(alert, sel_registerName("setInformativeText:"), nsstring("From a native GUI alert!"));
    lea rdi, [message_text]
    call nsstring
    mov r12, rax
    lea rdi, [setInformativeText]
    call sel_registerName
    mov rsi, rax
    mov rdi, rbx
    mov rdx, r12
    call objc_msgSend

    ; objc_msgSend(alert, sel_registerName("runModal"));
    lea rdi, [runModal]
    call sel_registerName
    mov rsi, rax
    mov rdi, rbx
    call objc_msgSend

    ; return 0;
    xor eax, eax
    pop r12
    pop rbx
    pop rbp
    ret

; NSString *nsstring(const char *utf8)
nsstring:
    push rbp
    mov rbp, rsp
    push rbx
    push r12
    mov r12, rdi

    ; return objc_msgSend(objc_getClass("NSString"), sel_registerName("stringWithUTF8String:"), utf8);
    lea rdi, [stringWithUTF8String]
    call sel_registerName
    mov rbx, rax
    lea rdi, [NSString]
    call objc_getClass
    mov rdi, rax
    mov rsi, rbx
    mov rdx, r12
    call objc_msgSend

    pop r12
    pop rbx
    pop rbp
    ret

objc_getClass: jmp [_objc_getClass]
objc_msgSend: jmp [_objc_msgSend]
sel_registerName: jmp [_sel_registerName]

; ########################################################################################

; Linux code
_linux_start:
    ; Linux has no GUI syscalls, so the alert runs zenity with the environment of this process
    ; execve("/usr/bin/env", { "env", "zenity", "--info", "--title=...", "--text=...", NULL }, envp);
    mov rax, qword [rsp] ; argc
    lea rdx, [rsp + rax * 8 + 16] ; envp, after argv and its NULL

    lea rsi, [zenity_argv]
    lea rax, [env]
    mov qword [rsi], rax
    lea rax, [zenity]
    mov qword [rsi + 8], rax
    lea rax, [zenity_info]
    mov qword [rsi + 16], rax
    lea rax, [zenity_title]
    mov qword [rsi + 24], rax
    lea rax, [zenity_text]
    mov qword [rsi + 32], rax
    lea rdi, [env_path]
    mov eax, 59 ; execve
    syscall

    ; execve only returns when it failed
    mov edi, 1
    mov eax, 60 ; exit
    syscall

; ########################################################################################

align 4, db 0

%macro arm64_call_pointer 1
    arm64_adr x16, %1
    arm64_ldr x16, x16
    arm64_blr x16
%endmacro

; macOS code
_arm64_macos_start:
    ; x19 = app or alert, x20 = string
    arm64_stp_pre fp, lr, sp, -32
    arm64_str_imm x19, sp, 16
    arm64_str_imm x20, sp, 24

    ; app = objc_msgSend(objc_getClass("NSApplication"), sel_registerName("sharedApplication"));
    arm64_adr x0, NSApplication
    arm64_call_pointer _objc_getClass
    arm64_mov x19, x0
    arm64_adr x0, sharedApplication
    arm64_call_pointer _sel_registerName
    arm64_mov x1, x0
    arm64_mov x0, x19
    arm64_call_pointer _objc_msgSend
    arm64_mov x19, x0

    ; objc_msgSend(app, sel_registerName("setActivationPolicy:"), NSApplicationActivationPolicyRegular);
    arm64_adr x0, setActivationPolicy
    arm64_call_pointer _sel_registerName
    arm64_mov x1, x0
    arm64_mov x0, x19
    arm64_mov_imm x2, NSApplicationActivationPolicyRegular
    arm64_call_pointer _objc_msgSend

    ; objc_msgSend(app, sel_registerName("activateIgnoringOtherApps:"), YES);
    arm64_adr x0, activateIgnoringOtherApps
    arm64_call_pointer _sel_registerName
    arm64_mov x1, x0
    arm64_mov x0, x19
    arm64_mov_imm x2, YES
    arm64_call_pointer _objc_msgSend

    ; alert = objc_msgSend(objc_getClass("NSAlert"), sel_registerName("new"));
    arm64_adr x0, NSAlert
    arm64_call_pointer _objc_getClass
    arm64_mov x19, x0
    arm64_adr x0, new
    arm64_call_pointer _sel_registerName
    arm64_mov x1, x0
    arm64_mov x0, x19
    arm64_call_pointer _objc_msgSend
    arm64_mov x19, x0

    ; objc_msgSend(alert, sel_registerName("setMessageText:"), arm64_nsstring("Hello World!"));
    arm64_adr x0, message_title
    arm64_bl arm64_nsstring
    arm64_mov x20, x0
    arm64_adr x0, setMessageText
    arm64_call_pointer _sel_registerName
    arm64_mov x1, x0
    arm64_mov x0, x19
    arm64_mov x2, x20
    arm64_call_pointer _objc_msgSend

    ; objc_msgSend(alert, sel_registerName("setInformativeText:"), arm64_nsstring("From a native GUI alert!"));
    arm64_adr x0, message_text
    arm64_bl arm64_nsstring
    arm64_mov x20, x0
    arm64_adr x0, setInformativeText
    arm64_call_pointer _sel_registerName
    arm64_mov x1, x0
    arm64_mov x0, x19
    arm64_mov x2, x20
    arm64_call_pointer _objc_msgSend

    ; objc_msgSend(alert, sel_registerName("runModal"));
    arm64_adr x0, runModal
    arm64_call_pointer _sel_registerName
    arm64_mov x1, x0
    arm64_mov x0, x19
    arm64_call_pointer _objc_msgSend

    ; return 0;
    arm64_mov_imm x0, 0
    arm64_ldr_imm x20, sp, 24
    arm64_ldr_imm x19, sp, 16
    arm64_ldp_post fp, lr, sp, 32
    arm64_ret

; NSString *arm64_nsstring(const char *utf8)
arm64_nsstring:
    arm64_stp_pre fp, lr, sp, -32
    arm64_str_imm x19, sp, 16
    arm64_mov x19, x0

    ; return objc_msgSend(objc_getClass("NSString"), sel_registerName("stringWithUTF8String:"), utf8);
    arm64_adr x0, stringWithUTF8String
    arm64_call_pointer _sel_registerName
    arm64_str_imm x0, sp, 24
    arm64_adr x0, NSString
    arm64_call_pointer _objc_getClass
    arm64_ldr_imm x1, sp, 24
    arm64_mov x2, x19
    arm64_call_pointer _objc_msgSend

    arm64_ldr_imm x19, sp, 16
    arm64_ldp_post fp, lr, sp, 32
    arm64_ret

; Linux code
_arm64_linux_start:
    ; execve("/usr/bin/env", { "env", "zenity", "--info", "--title=...", "--text=...", NULL }, envp);
    arm64_ldr x2, sp ; argc
    arm64_add_imm x3, sp, 16
    arm64_add_lsl x2, x3, x2, 3 ; envp, after argv and its NULL

    arm64_adr x1, zenity_argv
    arm64_adr x0, env
    arm64_str_imm x0, x1, 0
    arm64_adr x0, zenity
    arm64_str_imm x0, x1, 8
    arm64_adr x0, zenity_info
    arm64_str_imm x0, x1, 16
    arm64_adr x0, zenity_title
    arm64_str_imm x0, x1, 24
    arm64_adr x0, zenity_text
    arm64_str_imm x0, x1, 32
    arm64_adr x0, env_path
    arm64_mov_imm x8, 221 ; execve
    arm64_svc 0x0

    ; execve only returns when it failed
    arm64_mov_imm x0, 1
    arm64_mov_imm x8, 93 ; exit
    arm64_svc 0x0

end_section_text

; ########################################################################################

section_data

_objc_getClass dq 0
_objc_msgSend dq 0
_sel_registerName dq 0

NSApplication db 'NSApplication', 0
sharedApplication db 'sharedApplication', 0
setActivationPolicy db 'setActivationPolicy:', 0
activateIgnoringOtherApps db 'activateIgnoringOtherApps:', 0

NSAlert db 'NSAlert', 0
new db 'new', 0
NSString db 'NSString', 0
stringWithUTF8String db 'stringWithUTF8String:', 0
setMessageText db 'setMessageText:', 0
setInformativeText db 'setInformativeText:', 0
runModal db 'runModal', 0

message_title db 'Hello World!', 0
message_text db 'From a native GUI alert!', 0

env_path db '/usr/bin/env', 0
env db 'env', 0
zenity db 'zenity', 0
zenity_info db '--info', 0
zenity_title db '--title=Hello World!', 0
zenity_text db '--text=From a native GUI alert!', 0
align 8, db 0
zenity_argv times 6 dq 0

pe_import_table
    pe_library kernel32_table, 'KERNEL32.dll', \
        user32_table, 'USER32.dll'

    pe_import kernel32_table, \
        ExitProcess, 'ExitProcess'

    pe_import user32_table, \
        MessageBoxA, 'MessageBoxA'
end_pe_import_table

end_section_data

footer
