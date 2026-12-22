// This is an example of how you can call Objective-C Cocoa APIs in assembly
#ifdef __x86_64__
.intel_syntax noprefix
#endif

.text

.global _main
.p2align 2
_main:

#ifdef __x86_64__
    // id alert;
    // id message;
    push rbp
    mov rbp, rsp
    sub rsp, 16
    .set alert, -8
    .set message, -16

    // alert = objc_msgSend(objc_getClass("NSAlert"), sel_registerName("new"));
    lea rdi, [rip + new]
    call _sel_registerName
    mov [rbp + alert], rax
    lea rdi, [rip + NSAlert]
    call _objc_getClass
    mov rdi, rax
    mov rsi, [rbp + alert]
    call _objc_msgSend
    mov [rbp + alert], rax

    // message = objc_msgSend(objc_getClass("NSString"), sel_registerName("stringWithUTF8String:"), hello);
    lea rdi, [rip + stringWithUTF8String]
    call _sel_registerName
    mov [rbp + message], rax
    lea rdi, [rip + NSString]
    call _objc_getClass
    mov rdi, rax
    mov rsi, [rbp + message]
    lea rdx, [rip + hello]
    call _objc_msgSend
    mov [rbp + message], rax

    // objc_msgSend(alert, sel_registerName("setMessageText:"), message);
    lea rdi, [rip + setMessageText]
    call _sel_registerName
    mov rdi, [rbp + alert]
    mov rsi, rax
    mov rdx, [rbp + message]
    call _objc_msgSend

    // objc_msgSend(alert, sel_registerName("runModal"));
    lea rdi, [rip + runModal]
    call _sel_registerName
    mov rdi, [rbp + alert]
    mov rsi, rax
    call _objc_msgSend

    // return 0;
    xor eax, eax
    leave
    ret
#endif

#ifdef __aarch64__
.macro lea reg, symbol
    adrp \reg, \symbol@PAGE
    add \reg, \reg, \symbol@PAGEOFF
.endm

    // id alert = x19;
    // id message = x20;
    stp x29, x30, [sp, -32]!
    mov x29, sp
    stp x19, x20, [sp, 16]

    // alert = objc_msgSend(objc_getClass("NSAlert"), sel_registerName("new"));
    lea x0, new
    bl _sel_registerName
    mov x19, x0
    lea x0, NSAlert
    bl _objc_getClass
    mov x1, x19
    bl _objc_msgSend
    mov x19, x0

    // message = objc_msgSend(objc_getClass("NSString"), sel_registerName("stringWithUTF8String:"), hello);
    lea x0, stringWithUTF8String
    bl _sel_registerName
    mov x20, x0
    lea x0, NSString
    bl _objc_getClass
    mov x1, x20
    lea x2, hello
    bl _objc_msgSend
    mov x20, x0

    // objc_msgSend(alert, sel_registerName("setMessageText:"), message);
    lea x0, setMessageText
    bl _sel_registerName
    mov x1, x0
    mov x0, x19
    mov x2, x20
    bl _objc_msgSend

    // objc_msgSend(alert, sel_registerName("runModal"));
    lea x0, runModal
    bl _sel_registerName
    mov x1, x0
    mov x0, x19
    bl _objc_msgSend

    // return 0;
    mov w0, 0
    ldp x19, x20, [sp, 16]
    ldp x29, x30, [sp], 32
    ret
#endif

.cstring

NSAlert: .asciz "NSAlert"
new: .asciz "new"
NSString: .asciz "NSString"
stringWithUTF8String: .asciz "stringWithUTF8String:"
setMessageText: .asciz "setMessageText:"
runModal: .asciz "runModal"

hello:
#ifdef __x86_64__
    .asciz "Hello Cocoa from x86_64 assembly!"
#endif
#ifdef __aarch64__
    .asciz "Hello Cocoa from ARM64 assembly!"
#endif
