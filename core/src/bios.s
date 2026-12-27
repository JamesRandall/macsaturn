! Our own BIOS for a Saturn: enough setting up, the calls the programmers'
! manuals describe, a screen for when there's no disc, a CD player, and
! starting a disc. None of it is Sega's. Discs carry a piece of code of
! Sega's that the real one checks: ours goes straight past it.
!
! What it keeps in memory, where programs expect it:
!   0x06000000  the first processor's vectors, and 0x06000400 the second's
!   0x06000200  where the calls are
!   0x06000A00  programs' own functions for the SCU's interrupts
!   0x06000A80  what each lets interrupt it: a level, and the SCU's mask
!   0x06000B00  semaphores
!   0x06000C00  what's below in "ours"

        .equ    TABLE,    0x06000200
        .equ    HANDLERS, 0x06000900        ! + 4 x the vector
        .equ    LEVELS,   0x06000980        ! + 4 x the vector
        .equ    SEMAPHORES, 0x06000B00
        .equ    SCUMASK,  0x06000348
        .equ    ours,     0x06000C00
        .equ    result,   ours              ! four words: what the CD block said
        .equ    frame,    ours+8
        .equ    known,    ours+12           ! what sort of disc it is, once that's been found out
        .equ    old_pad,  ours+16
        .equ    track,    ours+20
        .equ    playing,  ours+24
        .equ    waited,   ours+28
        .equ    line,     ours+32           ! a line of letters being made up
        .equ    IP,       0x06002000
        .equ    LETTERS,  0x25E00000        ! VDP2: the letters, and the page they go on
        .equ    PAGE,     0x25E10000
        .equ    SCSP_RAM, 0x25A00000
        .equ    PLANET,   0x25C10000        ! VDP1: the planet's picture

        .macro  push regs:vararg
        .irp    r, \regs
        .ifc    \r, pr
        sts.l   pr,@-r15
        .else
        mov.l   \r,@-r15
        .endif
        .endr
        .endm
        .macro  pop regs:vararg
        .irp    r, \regs
        .ifc    \r, pr
        lds.l   @r15+,pr
        .else
        mov.l   @r15+,\r
        .endif
        .endr
        .endm
        .macro  call f
        mov.l   =\f,r0
        jsr     @r0
        nop
        .endm
        .macro  poke address, value
        mov.l   =\address,r1
        mov.l   =\value,r0
        mov.w   r0,@r1
        .endm

        .text
        .long   start, IP, start, IP
        .rept   124
        .long   crash
        .endr

! ---------------------------------------------------------------- Starting up

start:  mov     #0xF0-256,r0
        extu.b  r0,r0
        ldc     r0,sr
        mov.l   =BCR1,r1
        mov.l   @r1,r0
        mov.l   =0x8000,r2
        tst     r2,r0
        bt      first

! The second processor. It goes wherever the first has said it should.
second: mov.l   =0x06000400,r0
        ldc     r0,vbr
        mov     #0x10,r0
        mov.l   =CCR,r1
        mov.b   r0,@r1
        mov     #1,r0
        mov.b   r0,@r1
        mov.l   =0x26000250,r1
        mov.l   =0x260002AC,r2
        mov.l   @r2,r15
        mov.l   @r1,r0
        jmp     @r0
        nop
idle:   bra     idle
        sleep
        .pool

first:  mov.l   =IP,r15
        mov.l   =0x06000000,r0
        ldc     r0,vbr
        mov     #0x10,r0
        mov.l   =CCR,r1
        mov.b   r0,@r1
        mov     #1,r0
        mov.b   r0,@r1
        mov.l   =ICR,r1                 ! the SCU says which vector
        mov.w   r0,@r1
        call    fill_tables
        call    quiet
        mov.l   =0xF010,r0
        .word   0xF010                  ! is there a program to start without a disc?
        tst     r0,r0
        bt      1f
        push    r0
        mov     #1,r4
        call    sndoff
        pop     r0
        mov.l   =IP,r15
        mov     #0,r1
        ldc     r1,sr
        jmp     @r0
        nop
1:      mov.l   =welcome,r0
        jmp     @r0
        nop
        .pool

crash:  bra     crash
        nop
ignore: rte
        nop
nothing: rts
        mov     #0,r0

! Everything programs expect to find in memory.
fill_tables:
        push    pr
        ! The processors' own vectors: things that shouldn't happen, and the rest.
        mov.l   =0x06000000,r1
        mov.l   =0x06000400,r2
        mov.l   =crash,r3
        mov.l   =ignore,r4
        mov     #0,r5
1:      mov     #11,r0
        cmp/ge  r0,r5
        mov     r3,r0
        bf      2f
        mov     r4,r0
2:      mov.l   r0,@r1
        mov.l   r0,@r2
        add     #4,r1
        add     #4,r2
        add     #1,r5
        mov.l   =128,r0
        cmp/eq  r0,r5
        bf      1b
        ! The SCU's.
        mov.l   =0x06000100,r1
        mov.l   =scu_0x40,r2
        mov.l   =HANDLERS+0x100,r3
        mov.l   =LEVELS+0x100,r4
        mov.l   =levels,r5
        mov.l   =nothing,r6
        mov     #32,r7
3:      mov.l   r2,@r1
        mov.l   r6,@r3
        mov.l   @r5+,r0
        mov.l   r0,@r4
        add     #4,r1
        add     #8,r2
        add     #4,r3
        add     #4,r4
        dt      r7
        bf      3b
        ! The calls: "nothing" for each, and then those there are.
        mov.l   =TABLE,r1
        mov     #64,r7
        extu.b  r7,r7
        mov     #0,r0
4:      mov.l   r0,@r1
        add     #4,r1
        mov.l   r0,@r1
        add     #4,r1
        dt      r7
        bf      4b
        mov.l   =calls,r2
        mov.l   =TABLE,r3
5:      mov.l   @r2+,r1
        mov.l   @r2+,r0
        tst     r1,r1
        bt      6f
        add     r3,r1
        bra     5b
        mov.l   r0,@r1
6:      mov.l   =SEMAPHORES,r1
        mov     #0,r0
        mov     #64,r7
7:      mov.l   r0,@r1
        add     #4,r1
        dt      r7
        bf      7b
        mov.l   =IMS,r1
        mov.l   =0xBFFF,r0
        mov.l   r0,@r1
        pop     pr
        rts
        nop
        .pool

calls:  .long   0x10, nothing, 0x34, nothing, 0x38, nothing, 0x3C, nothing
        .long   0x50, idle, 0x60, ours+0x100, 0x68, nothing, 0x6C, start, 0x70, nothing, 0x74, nothing
        .long   0x78, nothing, 0x7C, nothing, 0x80, setpri, 0x84, nothing, 0x88, nothing, 0x98, nothing
        .long   0x9C, nothing, 0xAC, 0x06001000, 0xDC, nothing
        .long   0x100, setuint, 0x104, getuint, 0x110, setsint, 0x114, getsint
        .long   0x120, chgsysck, 0x130, tassem, 0x134, clrsem
        .long   0x140, setscuim, 0x144, chgscuim, 0x148, 0xBFFF, 0x158, bup_init
        .long   0, 0

! What each of the SCU's interrupts lets interrupt it.
levels: .long   0x00F0FFFF, 0x00E0FFFE, 0x00D0FFFC, 0x00C0FFF8, 0x00B0FFF0, 0x00A0FFE0, 0x0090FFC0, 0x0080FF80
        .long   0x0080FF80, 0x0070FE00, 0x0070FE00, 0x0070FE00, 0x0070FE00, 0x0070FE00, 0x0070FE00, 0x0070FE00
        .rept   16
        .long   0x0070FE00
        .endr

! ---------------------------------------------------------------- The SCU's interrupts

        .irp    n, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F, 0x50, 0x51, 0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x5B, 0x5C, 0x5D, 0x5E, 0x5F
scu_\n: mov.l   r0,@-r15
        bra     dispatch
        mov     #\n,r0
        nop
        .endr

dispatch:
        push    r1, r2, r3, r4, r5, r6, r7, pr
        sts.l   mach,@-r15
        sts.l   macl,@-r15
        stc.l   gbr,@-r15
        shll2   r0
        mov.l   =HANDLERS,r1
        mov.l   @(r0,r1),r2
        mov.l   =LEVELS,r1
        mov.l   @(r0,r1),r3
        mov.l   =SCUMASK,r1
        mov.l   @r1,r4
        mov.l   r4,@-r15
        extu.w  r3,r5
        or      r5,r4
        mov.l   r4,@r1
        mov.l   =IMS,r1
        mov.l   r4,@r1
        shlr16  r3
        ldc     r3,sr
        jsr     @r2
        nop
        mov     #0xF0-256,r0
        extu.b  r0,r0
        ldc     r0,sr
        mov.l   @r15+,r4
        mov.l   =SCUMASK,r1
        mov.l   r4,@r1
        mov.l   =IMS,r1
        mov.l   r4,@r1
        ldc.l   @r15+,gbr
        lds.l   @r15+,macl
        lds.l   @r15+,mach
        pop     pr, r7, r6, r5, r4, r3, r2, r1, r0
        rte
        nop
        .pool

! ---------------------------------------------------------------- The calls

! A function for one of the SCU's interrupts; or none.
setuint: tst    r5,r5
        bf      1f
        mov.l   =nothing,r5
1:      mov.l   =HANDLERS,r1
        mov     r4,r0
        shll2   r0
        rts
        mov.l   r5,@(r0,r1)
getuint: mov.l  =HANDLERS,r1
        mov     r4,r0
        shll2   r0
        rts
        mov.l   @(r0,r1),r0
        .pool

! And for a processor's own vector. (From 0x100 they're the second's.)
setsint: tst    r5,r5
        bf      2f
        mov.l   =ignore,r5
        mov     #0x40,r0
        cmp/hs  r0,r4
        bf      2f
        mov     #0x60,r0
        cmp/hs  r0,r4
        bt      2f
        mov     r4,r5
        add     #-0x40,r5
        shll2   r5
        shll    r5
        mov.l   =scu_0x40,r0
        add     r0,r5
2:      mov.l   =0x06000000,r1
        mov     r4,r0
        shll2   r0
        rts
        mov.l   r5,@(r0,r1)
getsint: mov.l  =0x06000000,r1
        mov     r4,r0
        shll2   r0
        rts
        mov.l   @(r0,r1),r0

setscuim: mov.l =SCUMASK,r1
        mov.l   r4,@r1
        mov.l   =IMS,r1
        rts
        mov.l   r4,@r1
chgscuim: mov.l =SCUMASK,r1
        mov.l   @r1,r0
        and     r4,r0
        or      r5,r0
        mov.l   r0,@r1
        mov.l   =IMS,r1
        rts
        mov.l   r0,@r1
        .pool

setpri: mov.l   =LEVELS+0x100,r1
        mov     #32,r2
1:      mov.l   @r4+,r0
        mov.l   r0,@r1
        dt      r2
        bf/s    1b
        add     #4,r1
        rts
        nop

tassem: mov.l   =SEMAPHORES+0x20000000,r1
        extu.b  r4,r0
        add     r0,r1
        tas.b   @r1
        rts
        movt    r0
clrsem: mov.l   =SEMAPHORES+0x20000000,r1
        extu.b  r4,r0
        mov     #0,r2
        rts
        mov.b   r2,@(r0,r1)
        .pool

! The clock: 0 for lines of 320 dots, 1 for 352. Everything else on the board starts again.
chgsysck:
        push    r8, r9, pr
        stc     sr,r8
        mov     r4,r9
        mov     #0xF0-256,r0
        extu.b  r0,r0
        ldc     r0,sr
        mov.l   =0x0600002C,r1          ! it ends with an NMI
        mov.l   @r1,r2
        push    r1, r2
        mov.l   =ignore,r0
        mov.l   r0,@r1
        mov     #3,r4                   ! the second processor's off
        call    smpc
        mov     #0x0F,r4
        tst     r9,r9
        bt      1f
        mov     #0x0E,r4
1:      mov.l   =SMPC_SF,r1
        mov     #1,r0
        mov.b   r0,@r1
        mov.l   =COMREG,r1
        mov.b   r4,@r1
        sleep
        mov.l   =0x06000324,r1
        mov.l   r9,@r1
        mov.l   =SCUMASK,r1
        mov.l   @r1,r0
        mov.l   =IMS,r1
        mov.l   r0,@r1
        pop     r2, r1
        mov.l   r2,@r1
        ldc     r8,sr
        pop     pr, r9, r8
        rts
        nop
        .pool

! A command for the SMPC, once it's done with the last.
smpc:   mov.l   =SMPC_SF,r1
1:      mov.b   @r1,r0
        tst     #1,r0
        bf      1b
        mov     #1,r0
        mov.b   r0,@r1
        mov.l   =COMREG,r2
        mov.b   r4,@r2
2:      mov.b   @r1,r0
        tst     #1,r0
        bf      2b
        rts
        nop
        .pool

! ---------------------------------------------------------------- Backup memory

! The library: where it is, what it says there is, and its functions, whose work's done outside.
bup_init:
        mov.l   =BUP_VECTOR,r1
        mov.l   r5,@r1
        mov.l   =bup_calls,r2
        mov     #11,r3
1:      mov.l   @r2+,r0
        mov.l   r0,@r5
        dt      r3
        bf/s    1b
        add     #4,r5
        mov     #1,r0                   ! (it can be on any even address)
        mov.w   r0,@r6
        mov.w   r0,@(2,r6)
        mov     #0,r0
        mov.w   r0,@(4,r6)
        mov.w   r0,@(6,r6)
        mov.w   r0,@(8,r6)
        mov.w   r0,@(10,r6)
        mov.l   =0x24FFFFFF,r1          ! a cartridge?
        mov.b   @r1,r0
        extu.b  r0,r0
        mov     #0x21,r1
        cmp/eq  r1,r0
        bf      2f
        mov     #2,r0
        mov.w   r0,@(4,r6)
        mov     #1,r0
        mov.w   r0,@(6,r6)
2:      rts
        nop
        .pool
bup_calls:
        .long   bup_init, nothing, bup_format, bup_stat, bup_write, bup_read, bup_delete, bup_dir, bup_verify, bup_get_date, bup_set_date

bup_format:     .word 0xF001
        rts
        nop
bup_stat:       .word 0xF002
        rts
        nop
bup_write:      .word 0xF003
        rts
        nop
bup_read:       .word 0xF004
        rts
        nop
bup_delete:     .word 0xF005
        rts
        nop
bup_dir:        .word 0xF006
        rts
        nop
bup_verify:     .word 0xF007
        rts
        nop
bup_get_date:   .word 0xF009
        rts
        nop
bup_set_date:   .word 0xF00A
        rts
        nop

! ---------------------------------------------------------------- The CD block

! A command: its four words in r4 to r7. What it says goes in "result", and the first word in r0.
cd:     mov.l   =HIRQ,r1
        mov.l   =0xFFFE,r0
        mov.w   r0,@r1
        mov.l   =CR1,r2
        mov.w   r4,@r2
        add     #4,r2
        mov.w   r5,@r2
        add     #4,r2
        mov.w   r6,@r2
        add     #4,r2
        mov.w   r7,@r2
1:      mov.w   @r1,r0
        tst     #1,r0
        bt      1b
        mov.l   =CR1,r2
        mov.l   =result,r3
        mov.w   @r2,r0
        mov.w   r0,@r3
        mov.w   @(4,r2),r0
        mov.w   r0,@(2,r3)
        mov.w   @(8,r2),r0
        mov.w   r0,@(4,r3)
        mov.w   @(12,r2),r0
        mov.w   r0,@(6,r3)
        mov.w   @r2,r0
        rts
        extu.w  r0,r0
! One with nothing but its first word.
cd1:    mov     #0,r5
        mov     #0,r6
        bra     cd
        mov     #0,r7
! Waits for any of the bits in r4.
cd_wait: mov.l  =HIRQ,r1
1:      mov.w   @r1,r0
        tst     r4,r0
        bt      1b
        rts
        nop
        .pool

! Loads something from a disc: from the sector r4, to r5, r6 bytes.
load:   push    r8, r9, r10, r11, r12, pr
        mov     r5,r8
        mov     r6,r9
        mov     r4,r10
        mov.l   =0x4800,r4              ! partition 0's emptied, and everything's to go to it
        call    cd1
        mov.l   =0x4400,r4
        call    cd1
        mov.l   =0x3000,r4
        call    cd1
        mov.l   =0x6000,r4              ! 2048 bytes from each
        mov.l   =0,r5
        mov     #0,r6
        mov     #0,r7
        call    cd
        mov     r10,r4                  ! play: so many sectors from there
        shlr16  r4
        mov.l   =0x1080,r0
        or      r0,r4
        extu.w  r10,r5
        mov.l   =2047,r7
        add     r9,r7
        shlr8   r7
        shlr2   r7
        shlr    r7
        mov     r7,r11
        mov.l   =0x0080,r6
        call    cd
1:      mov.l   =0x5100,r4              ! has one come?
        call    cd1
        mov.l   =result+6,r1
        mov.w   @r1,r0
        tst     r0,r0
        bt      1b
        mov.l   =0x6300,r4              ! fetch it, and be rid of it
        mov     #0,r5
        mov     #0,r6
        mov     #1,r7
        call    cd
        mov     #2,r4
        call    cd_wait
        mov.l   =2048,r3
        cmp/hs  r3,r9
        bt      2f
        mov     r9,r3
2:      sub     r3,r9
        mov.l   =0x25818000,r1
3:      mov     #4,r0                   ! by longs, and the last few by bytes
        cmp/hs  r0,r3
        bf      4f
        mov.l   @r1,r0
        mov.l   r0,@r8
        add     #4,r8
        bra     3b
        add     #-4,r3
4:      tst     r3,r3
        bt      6f
        mov.l   @r1,r0
5:      rotl    r0
        rotl    r0
        rotl    r0
        rotl    r0
        rotl    r0
        rotl    r0
        rotl    r0
        rotl    r0
        mov.b   r0,@r8
        dt      r3
        bf/s    5b
        add     #1,r8
6:      mov.l   =0x0600,r4
        call    cd1
        dt      r11
        bf      1b
        mov     #0x11,r0                ! what's in the cache is out of date
        mov.l   =CCR,r1
        mov.b   r0,@r1
        pop     pr, r12, r11, r10, r9, r8
        rts
        nop
        .pool

! Finds the disc's first file. Its sector in r0, and its size in r1.
first_file:
        push    pr
        mov.l   =HIRQ,r1
        mov.l   =0xFDFF,r0
        mov.w   r0,@r1
        mov.l   =0x7000,r4
        mov     #0,r5
        mov.l   =0x00FF,r6
        mov.l   =0xFFFF,r7
        call    cd
        mov.l   =0x200,r4
        call    cd_wait
        mov.l   =0x7300,r4
        mov     #0,r5
        mov     #0,r6
        mov     #2,r7
        call    cd
        mov     #2,r4
        call    cd_wait
        mov.l   =0x25818000,r1
        mov.l   @r1,r2
        mov.l   @r1,r3
        mov.l   @r1,r0
        push    r2, r3
        mov.l   =0x0600,r4
        call    cd1
        pop     r1, r0, pr
        rts
        nop
        .pool

! ---------------------------------------------------------------- Starting a disc

! It's a Saturn's: load its first 16 sectors, and then its first file; then off it goes.
boot:   mov.l   =150,r4
        mov.l   =IP,r5
        mov.l   =0x8000,r6
        call    load
        mov.l   =IP,r2
        mov.l   =sega,r3
        mov     #4,r4
1:      mov.l   @r2+,r0
        mov.l   @r3+,r1
        cmp/eq  r0,r1
        bf      no_good
        dt      r4
        bf      1b
        mov.l   =IP+0xE8,r2             ! the stacks: 0's the usual place
        mov.l   @(4,r2),r0
        tst     r0,r0
        bt      2f
        mov.l   =0x060002AC,r1
        mov.l   r0,@r1
2:      mov.l   @r2,r8
        tst     r8,r8
        bf      3f
        mov.l   =IP,r8
3:      mov.l   @(8,r2),r9              ! where the first file goes, and how much of it
        mov.l   @(12,r2),r10
        call    first_file
        tst     r1,r1
        bt      no_good
        tst     r10,r10
        bt      4f
        cmp/hi  r1,r10
        bf      5f
4:      mov     r1,r10
5:      mov     r0,r4
        mov     r9,r5
        mov     r10,r6
        call    load
        call    goodbye
        mov     r8,r15
        mov.l   =IP+0xE00,r0            ! past the code of Sega's: the names of its regions, and its own start
        mov     #0,r1
        ldc     r1,sr
        jmp     @r0
        nop
no_good: mov    #2,r0
        mov.l   =known,r1
        mov.l   r0,@r1
        mov.l   =welcome_loop,r0
        jmp     @r0
        nop
        .pool
sega:   .ascii  "SEGA SEGASATURN "

! Everything of ours off the screen, and silent.
goodbye: push   pr
        call    quiet
        poke    BKTAU, 3                ! black behind, from the very end of the memory
        poke    BKTAL, 0xFFFF
        call    sndoff
        pop     pr
        rts
        nop
sndoff: push    pr
        mov     #7,r4
        call    smpc
        pop     pr
        rts
        nop
        .pool

! All the pictures off, their memory cleared, and every sound stopped.
quiet:  push    pr
        mov.l   =TVMD,r1
        mov     #0,r0
        mov     #72,r2
        extu.b  r2,r2
1:      mov.l   r0,@r1
        dt      r2
        bf/s    1b
        add     #4,r1
        mov.l   =VDP2_VRAM,r1
        mov.l   =0x10000,r2
        call    clear
        mov.l   =CRAM,r1
        mov.l   =0x200,r2
        call    clear
        poke    PTMR, 0
        poke    TVMR, 0
        poke    FBCR, 0
        poke    EWDR, 0
        poke    EWLR, 0
        poke    EWRR, 0x50FF
        poke    VDP1_VRAM, 0x8000
        mov.l   =SCSP_RAM+0x100000,r1   ! each slot let go of
        mov     #0,r0
        mov     #32,r2
2:      mov.w   r0,@r1
        dt      r2
        bf/s    2b
        add     #32,r1
        poke    SCSP_RAM+0x100000, 0x1000
        pop     pr
        rts
        nop
clear:  mov     #0,r0                   ! r2 pairs of longs at r1
1:      mov.l   r0,@r1
        mov.l   r0,@(4,r1)
        dt      r2
        bf/s    1b
        add     #8,r1
        rts
        nop
        .pool

! ---------------------------------------------------------------- The screen when there's no disc

welcome:
        call    draw_planet
        call    draw_ring
        ! The letters, and the page all blank.
        mov.l   =font,r2
        mov.l   =LETTERS,r1
        mov.l   =59*8,r3
1:      mov.l   @r2+,r0
        mov.l   r0,@r1
        dt      r3
        bf/s    1b
        add     #4,r1
        mov.l   =screen,r2
        mov.l   =TVMD,r3
2:      mov.w   @r2+,r1
        mov.w   @r2+,r0
        tst     r1,r1
        bt      3f
        add     r3,r1
        bra     2b
        mov.w   r0,@r1
3:      mov.l   =CRAM,r1
        mov.l   =colours,r2
        mov.l   @r2+,r0
        mov.l   r0,@r1
        mov.l   @r2+,r0
        mov.l   r0,@(4,r1)
        ! Behind everything, a sky that's a little lighter lower down.
        mov.l   =VDP2_VRAM+0x20000,r1
        mov.l   =sky,r2
        mov.l   =256,r3
4:      mov.w   @r2+,r0
        mov.w   r0,@r1
        dt      r3
        bf/s    4b
        add     #2,r1
        call    chime
        poke    TVMD, 0x8000
        mov     #0,r0
        mov.l   =known,r1
        mov.l   r0,@r1
        mov.l   =waited,r1
        mov.l   r0,@r1

welcome_loop:
        mov.l   =IP,r15
        call    next_frame
        call    moon
        mov.l   =waited,r1
        mov.l   @r1,r0
        add     #1,r0
        mov.l   r0,@r1
        mov.l   =0x0000,r4
        call    cd1
        shlr8   r0
        and     #15,r0
        tst     r0,r0                   ! busy
        bt      welcome_loop
        cmp/eq  #6,r0
        bt      empty
        cmp/eq  #7,r0
        bt      empty
        mov.l   =known,r1
        mov.l   @r1,r2
        tst     r2,r2
        bf      settled
        ! There's one in: what sort is it?
        mov.l   =0x0400,r4
        call    cd1
        mov.l   =0xE000,r4
        call    cd1
        mov.l   =0xE100,r4
        call    cd1
        mov.l   =result+2,r1
        mov.w   @r1,r0
        cmp/eq  #4,r0
        bt      1f
        cmp/eq  #1,r0
        mov     #3,r0
        bt      2f
        mov     #2,r0
        bra     2f
        nop
1:      mov     #1,r0
2:      mov.l   =known,r1
        mov.l   r0,@r1
        cmp/eq  #1,r0
        bt      4f
        cmp/eq  #3,r0
        bt      player
        mov.l   =not_ours,r4
        bra     3f
        nop
empty:  mov     #0,r0
        mov.l   =known,r1
        mov.l   r0,@r1
        mov.l   =no_disc,r4
3:      call    say
        mov.l   =nothing_more,r4
        call    say
4:      bra     welcome_loop
        nop
        .pool
settled:
        mov     r2,r0
        cmp/eq  #3,r0
        bt      player_frame
        cmp/eq  #1,r0
        bt      1f
        mov.l   =not_ours,r4
        call    say
        bra     back
        nop
1:      mov.l   =loading,r4
        call    say
        mov.l   =waited,r1              ! long enough to be seen; unless there's a hurry
        mov.l   @r1,r2
        .word   0xF011
        cmp/hs  r0,r2
        bf      back
        mov.l   =boot,r0
        jmp     @r0
        nop
back:   mov.l   =welcome_loop,r0
        jmp     @r0
        nop
        .pool

! ---------------------------------------------------------------- The CD player

player: mov     #1,r0
        mov.l   =track,r1
        mov.l   r0,@r1
        mov     #0,r0
        mov.l   =playing,r1
        mov.l   r0,@r1
        mov.l   =player_title,r4
        call    say
        mov.l   =player_keys,r4
        call    say
        ! The disc's two sides come in through the last of the slots' mixers.
        poke    0x25B00216, 0x00FF
        poke    0x25B00236, 0x00EF
        bra     back
        nop
player_frame:
        call    pad
        mov.l   =old_pad,r1
        mov.l   @r1,r2
        mov.l   r0,@r1
        not     r2,r2
        and     r2,r0
        mov     r0,r8                   ! what's just been pressed
        mov.l   =track,r9
        mov.l   =0x8000,r1              ! right
        tst     r1,r8
        bt      1f
        mov.l   @r9,r0
        add     #1,r0
        mov.l   r0,@r9
        bra     play
        nop
1:      mov.l   =0x4000,r1              ! left
        tst     r1,r8
        bt      2f
        mov.l   @r9,r0
        add     #-1,r0
        tst     r0,r0
        bf      3f
        mov     #1,r0
3:      mov.l   r0,@r9
        bra     play
        nop
2:      mov.l   =0x0C00,r1              ! A or start
        tst     r1,r8
        bt      show
        mov.l   =playing,r1
        mov.l   @r1,r0
        tst     r0,r0
        bt      resume
        mov     #0,r0
        mov.l   r0,@r1
        mov.l   =0x11FF,r4
        mov.l   =0xFFFF,r5
        mov     #0,r6
        mov     #0,r7
        call    cd
        bra     show
        nop
resume: mov     #1,r0
        mov.l   r0,@r1
        mov.l   =0x10FF,r4              ! from where it is
        mov.l   =0xFFFF,r5
        mov.l   =0x0000,r6
        mov.l   =0x6363,r7
        call    cd
        bra     show
        nop
        .pool
play:   mov.l   @r9,r5
        shll8   r5
        add     #1,r5
        mov.l   =0x1000,r4
        mov.l   =0x0000,r6
        mov.l   =0x6363,r7
        call    cd
        mov     #1,r0
        mov.l   =playing,r1
        mov.l   r0,@r1
show:   mov.l   =0x2000,r4              ! where it's got to
        call    cd1
        mov     #2,r4
        call    cd_wait
        mov.l   =CD_DATA,r1
        mov.w   @r1,r2                  ! kind, and track (this and the time are in BCD)
        mov.w   @r1,r3                  ! index, and minutes since it began; then seconds and frames
        mov.w   @r1,r10
        mov.w   @r1,r0
        mov.w   @r1,r0
        extu.b  r2,r8
        extu.b  r3,r3
        shll8   r3
        extu.w  r10,r10
        shlr8   r10
        or      r3,r10
        mov.l   =0x0600,r4
        call    cd1
        mov.l   =playing,r1
        mov.l   @r1,r0
        tst     r0,r0
        bt      1f
        mov.l   =0xAA,r0                ! (the end)
        cmp/eq  r0,r8
        bt      1f
        mov     r8,r4
        call    from_bcd
        mov.l   r0,@r9
1:      mov.l   =line,r8                ! "TRACK 01   00:00"
        mov.l   =track_line,r2
        mov     #5,r3
2:      mov.l   @r2+,r0
        mov.l   r0,@r8
        dt      r3
        bf/s    2b
        add     #4,r8
        mov.l   =line,r8
        mov.l   @r9,r4
        mov     #8,r5
        call    two
        extu.b  r10,r4
        call    from_bcd
        mov     r0,r4
        mov     #15,r5
        call    two
        mov     r10,r4
        shlr8   r4
        call    from_bcd
        mov     r0,r4
        mov     #12,r5
        call    two
        mov     r8,r4
        call    say
        bra     back
        nop
        .pool
! r4 as two digits, r5 along the line at r8.
two:    push    pr
        push    r5
        mov     #10,r5
        call    divide
        pop     r5
        add     r8,r5
        add     #48,r0
        mov.b   r0,@r5
        add     #48,r1
        mov     r1,r0
        mov.b   r0,@(1,r5)
        pop     pr
        rts
        nop
! r4 from BCD, in r0.
from_bcd:
        mov     r4,r0
        shlr2   r0
        shlr2   r0
        mov     r0,r1                   ! six too many for every ten
        shll2   r0
        add     r1,r0
        add     r1,r0
        neg     r0,r0
        rts
        add     r4,r0
! r4 by r5: the answer in r0, and what's left in r1.
divide: mov.l   =DVSR,r2
        mov.l   r5,@r2
        mov.l   r4,@(4,r2)
        mov.l   @(20,r2),r0
        rts
        mov.l   @(16,r2),r1
        .pool

! ---------------------------------------------------------------- Bits and pieces

! What's held on the first controller, a bit for each.
pad:    push    pr
        mov.l   =IREG0,r1
        mov     #0,r0
        mov.b   r0,@r1
        mov     #8,r0
        mov.b   r0,@(2,r1)
        mov     #0xF0-256,r0
        mov.b   r0,@(4,r1)
        mov     #0x10,r4
        call    smpc
        mov.l   =OREG0,r1
        mov.b   @r1,r0
        extu.b  r0,r0
        mov.l   =0xF1,r2
        cmp/eq  r2,r0
        bf      1f
        mov.b   @(4,r1),r0
        extu.b  r0,r2
        shll8   r2
        mov.b   @(6,r1),r0
        extu.b  r0,r0
        or      r2,r0
        not     r0,r0
        extu.w  r0,r0
        pop     pr
        rts
        nop
1:      mov     #0,r0
        pop     pr
        rts
        nop

! Waits for the next picture.
next_frame:
        mov.l   =TVSTAT,r1
1:      mov.w   @r1,r0
        tst     #8,r0
        bf      1b
2:      mov.w   @r1,r0
        tst     #8,r0
        bt      2b
        mov.l   =frame,r1
        mov.l   @r1,r0
        add     #1,r0
        rts
        mov.l   r0,@r1

! Something to say: how far down and across, then its letters, as many as there are up to a 0.
say:    mov.w   @r4+,r1
        mov.l   =PAGE,r2
        extu.w  r1,r1
        add     r1,r2
1:      mov.b   @r4+,r0
        tst     r0,r0
        bt      2f
        add     #-32,r0
        mov.l   r0,@r2
        bra     1b
        add     #4,r2
2:      rts
        nop
        .pool

        .macro  message y, x, text
        .word   (\y*64+\x)*4
        .asciz  \text
        .align  2
        .endm
no_disc: message 23, 8, "      NO DISC IS IN      "
not_ours: message 23, 8, "THIS ISN'T A SATURN DISC."
loading: message 23, 8, "         LOADING          "
nothing_more: message 25, 8, "                          "
player_title: message 23, 8, "        CD PLAYER         "
player_keys: message 25, 2, "A: PLAY, PAUSE   LEFT, RIGHT: TRACK"
track_line: message 21, 12, "TRACK 01  00:00 "
        .align  4

! VDP2's registers: each one's place, and what goes in it.
screen: .word   0x0E, 0x1000            ! 2,048 colours of 15 bits
        .word   0x10, 0x04EE, 0x12, 0xEEEE, 0x14, 0xEEEE, 0x16, 0xEEEE, 0x18, 0xEEEE, 0x1A, 0xEEEE, 0x1C, 0xEEEE, 0x1E, 0xEEEE
        .word   0x20, 0x0001            ! only the first layer
        .word   0x40, 0x0404, 0x42, 0x0404
        .word   0x78, 0x0001, 0x7C, 0x0001
        .word   0xAC, 0x8001, 0xAE, 0x0000 ! the colours behind, a line each
        .word   0xE0, 0x0020            ! sprites have colours of their own
        .word   0xF0, 0x0505, 0xF2, 0x0505, 0xF4, 0x0505, 0xF6, 0x0505
        .word   0xF8, 0x0007
        .word   0, 0
colours: .rgb   0x000000, 0xD8DCE8, 0x303848, 0x000000
sky:    .tabw   256, 0x8000 | (1 + i/64) | (1 + i/60) << 5 | (2 + i/36) << 10

! The planet: a ball lit from the top left, with bands.
draw_planet:
        push    r8, r9, r10, r11, r12, r13
        mov.l   =PLANET,r1
        mov     #-48,r2                 ! down
1:      mov     #-48,r3                 ! across
        muls.w  r2,r2
        sts     macl,r8
        mov     r2,r4
        add     #18,r4
        muls.w  r4,r4
        sts     macl,r9
2:      muls.w  r3,r3
        sts     macl,r5
        add     r8,r5
        mov.l   =47*47,r0
        cmp/gt  r0,r5
        mov     #0,r0
        bt      3f
        mov     r3,r4
        add     #16,r4
        muls.w  r4,r4
        sts     macl,r5
        add     r9,r5
        shlr2   r5
        shlr2   r5
        shlr2   r5
        shlr    r5
        mov     #31,r6
        sub     r5,r6
        mov     r3,r0                   ! which band
        shar    r0
        shar    r0
        shar    r0
        add     r2,r0
        add     #64,r0
        shlr    r0
        and     #63,r0
        mov.l   =bands,r5
        mov.b   @(r0,r5),r0
        add     r0,r6
        mov     #3,r0
        cmp/ge  r0,r6
        bt      4f
        mov     r0,r6
4:      mov     #31,r0
        cmp/ge  r0,r6
        bf      5f
        mov     r0,r6
5:      mov     r6,r0
        shll    r0
        mov.l   =shades,r5
        mov.w   @(r0,r5),r0
3:      mov.w   r0,@r1
        add     #2,r1
        add     #1,r3
        mov     #48,r0
        cmp/eq  r0,r3
        bf      2b
        add     #1,r2
        cmp/eq  r0,r2
        bf      1b
        pop     r13, r12, r11, r10, r9, r8
        rts
        nop
        .pool
shades: .tabw   32, 0x8000 | i | (i*13/16) << 5 | (3 + i*9/16) << 10
bands:  .byte   0, 0, 0, -1, -2, -2, -1, 0, 1, 1, 2, 1, 0, 0, -2, -3, -4, -3, -2, 0, 0, 1, 1, 0, -1, -1, 0, 2, 3, 3, 2, 0
        .byte   -1, -3, -4, -4, -3, -1, 0, 0, 1, 2, 2, 1, 0, -1, -2, -2, 0, 0, 1, 1, 0, -1, -2, -1, 0, 0, 0, 0, 0, 0, 0, 0

! The rings, as VDP1's commands: the far half, the planet, and the near half.
draw_ring:
        push    r8, r9, r10, r11, r12, r13, r14, pr
        mov.l   =VDP1_VRAM+0x20,r14     ! (the first's only the end, until this is done)
        mov.l   =header,r2
        call    copy_command
        mov.l   =header+32,r2
        call    copy_command
        mov     #32,r8                  ! from half way round, which is behind
        mov     #0x40,r13
        call    half_ring
        mov.l   =planet_command,r2
        call    copy_command
        mov     #0,r8
        mov     #0x20,r13
        call    half_ring
        mov.l   =moon_command,r2
        call    copy_command
        mov.l   =moon_command,r2
        call    copy_command
        mov.l   =0x80000000,r0
        mov.l   r0,@r14
        poke    TVMR, 0
        poke    FBCR, 0
        poke    EWDR, 0
        poke    EWLR, 0
        poke    EWRR, 0x50FF
        poke    VDP1_VRAM, 0x4000       ! nothing, and on to the next
        poke    PTMR, 2
        pop     pr, r14, r13, r12, r11, r10, r9, r8
        rts
        nop
        .pool
copy_command:
        mov     #8,r3
1:      mov.l   @r2+,r0
        mov.l   r0,@r14
        dt      r3
        bf/s    1b
        add     #4,r14
        rts
        nop
! 32 pieces from r8 to r13, each of the two rings.
half_ring:
        push    pr
1:      mov     #58,r10
        mov     #80,r11
        mov.l   =ring_shades,r4
        call    piece
        mov     #84,r10
        mov     #94,r11
        mov.l   =ring_shades+128,r4
        call    piece
        add     #1,r8
        cmp/eq  r13,r8
        bf      1b
        pop     pr
        rts
        nop
! One piece, between r10 and r11 from the middle.
piece:  push    pr
        mov     r8,r0
        shll    r0
        mov.w   @(r0,r4),r5
        mov.l   =0x00040000,r0          ! a polygon, of one colour, and lit half as much where it's thin
        mov.l   r0,@r14
        mov.l   =0x000000C0,r0
        mov.l   r0,@(4,r14)
        mov     r14,r1
        add     #6,r1
        mov.w   r5,@r1
        add     #6,r1
        mov     r8,r5
        mov     r10,r6
        bsr     point
        nop
        mov     r8,r5
        mov     r11,r6
        bsr     point
        nop
        mov     r8,r5
        add     #1,r5
        mov     r11,r6
        bsr     point
        nop
        mov     r8,r5
        add     #1,r5
        bsr     point
        mov     r10,r6
        add     #32,r14
        pop     pr
        rts
        nop
! Where's r5 sixty-fourths of the way round, r6 from the middle? It's put at r1.
point:  mov     r5,r0
        add     #16,r0
        and     #63,r0
        shll    r0
        mov.l   =sines,r7
        mov.w   @(r0,r7),r2
        muls.w  r6,r2
        sts     macl,r2
        shlr8   r2
        exts.w  r2,r2                   ! across
        mov     r5,r0
        and     #63,r0
        shll    r0
        mov.w   @(r0,r7),r3
        muls.w  r6,r3
        sts     macl,r3
        mov     r3,r0
        shar    r0
        shar    r0
        add     r3,r0
        shar    r0
        shar    r0
        shlr8   r0
        exts.w  r0,r0                   ! down: seen from a little above
        mov     r2,r7
        shar    r7
        shar    r7
        sub     r7,r0                   ! and leaning over
        mov.w   r2,@r1
        add     #2,r1
        mov.w   r0,@r1
        rts
        add     #2,r1
        .pool

! A moon goes round it.
moon:   push    pr
        mov.l   =frame,r2
        mov.l   @r2,r5
        shlr2   r5
        shlr    r5
        mov     #63,r0
        and     r0,r5
        mov.l   =ours+0x60,r1
        mov     #112,r6
        call    point
        mov.l   =VDP1_VRAM+0x20*(3+128+1),r3
        add     #12,r3
        mov.l   =ours+0x60,r1
        mov.w   @r1+,r2
        mov.w   @r1+,r0
        mov     r0,r5
        mov.l   =moon_shape,r4
        mov     #2,r6                   ! two oblongs, one across the other: round enough
2:      mov     #4,r7
1:      mov.w   @r4+,r0
        add     r2,r0
        mov.w   r0,@r3
        add     #2,r3
        mov.w   @r4+,r0
        add     r5,r0
        mov.w   r0,@r3
        dt      r7
        bf/s    1b
        add     #2,r3
        dt      r6
        bf/s    2b
        add     #16,r3
        pop     pr
        rts
        nop
        .pool
moon_shape: .word -3, -1, 3, -1, 3, 1, -3, 1, -1, -3, 1, -3, 1, 3, -1, 3
sines:  .sine   64, 256
ring_shades:
        .tabw   64, 0x8000 | (15 + ((i+20&31)*((i+20>>4&1)==0) + (31-(i+20&31))*((i+20>>4&1)!=0))/2) | (13 + ((i+20&31)*((i+20>>4&1)==0) + (31-(i+20&31))*((i+20>>4&1)!=0))/2) << 5 | (17 + ((i+20&31)*((i+20>>4&1)==0) + (31-(i+20&31))*((i+20>>4&1)!=0))*3/4) << 10
        .tabw   64, 0x8000 | (9 + ((i+20&31)*((i+20>>4&1)==0) + (31-(i+20&31))*((i+20>>4&1)!=0))/3) | (9 + ((i+20&31)*((i+20>>4&1)==0) + (31-(i+20&31))*((i+20>>4&1)!=0))/3) << 5 | (13 + ((i+20&31)*((i+20>>4&1)==0) + (31-(i+20&31))*((i+20>>4&1)!=0))/2) << 10

        .align  4
header: .word   9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 319, 223, 0, 0, 0, 0
        .word   10, 0, 0, 0, 0, 0, 160, 92, 0, 0, 0, 0, 0, 0, 0, 0
planet_command:
        .word   0, 0, 0x00A8, 0, (PLANET & 0xFFFFF) / 8, 12 << 8 | 96, -48, -48, 0, 0, 0, 0, 0, 0, 0, 0
moon_command:
        .word   4, 0, 0x00C0, 0xE318, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0

! Three soft notes, one after another.
chime:  push    pr
        mov.l   =SCSP_RAM+0x1000,r1
        mov.l   =wave,r2
        mov     #64,r3
1:      mov.w   @r2+,r0
        mov.w   r0,@r1
        dt      r3
        bf/s    1b
        add     #2,r1
        poke    0x25B00400, 0x020D
        mov.l   =0x25B00000,r1
        mov.l   =notes,r2
        mov     #4,r3
2:      mov     #12,r4
3:      mov.w   @r2+,r0
        mov.w   r0,@r1
        dt      r4
        bf/s    3b
        add     #2,r1
        dt      r3
        bf/s    2b
        add     #8,r1
        poke    0x25B00000, 0x1820
        pop     pr
        rts
        nop
        .pool
wave:   .sine   64, 20000
        .macro  note pitch, side, attack
        .word   0x0820, 0x1000, 0, 63, 6 << 6 | 1 << 11 | \attack, 8 << 5 | 6, 0x0028, 0, \pitch, 0, 0, 0xA000 | \side << 8
        .endm
notes:  note    0x7000, 0x00, 14
        note    0x7100, 0x14, 11
        note    0x7200, 0x04, 9
        note    0x0100, 0x00, 7

        .align  4
