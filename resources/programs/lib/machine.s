! What each of these programs starts with: the console set up, a picture's
! turn done sixty times a second, the controllers, letters on NBG3, and lists of
! commands for VDP1. A program has a `main`, and goes round once a picture,
! calling `next`.
!
! Functions are given things in r4 to r7, answer in r0, and leave r8 to r14 as they were.

        .equ    THROUGH,  0x20000000        ! added to an address, it's past the cache
        .equ    LETTERS,  0x25E00000        ! VDP2: the letters, as cells 0 to 90
        .equ    PAGE,     0x25E0E000        ! and the page they go on
        .equ    LIST_MAX, 400               ! VDP1 commands
        .ifndef LIST_EXTRA                  ! and room for something after them
        .equ    LIST_EXTRA, 0
        .endif

        .equ    UP, 0x1000
        .equ    DOWN, 0x2000
        .equ    LEFT, 0x4000
        .equ    RIGHT, 0x8000
        .equ    START, 0x0800
        .equ    BUTTON_A, 0x0400
        .equ    BUTTON_C, 0x0200
        .equ    BUTTON_B, 0x0100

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
        .macro  call_bios f
        mov.l   =\f,r0
        mov.l   @r0,r0
        jsr     @r0
        nop
        .endm
        .macro  poke address, value
        mov.l   =\address,r1
        mov.l   =\value,r0
        mov.w   r0,@r1
        .endm
        .macro  poke_byte address, value
        mov.l   =\address,r1
        mov     #\value,r0
        mov.b   r0,@r1
        .endm
        .macro  poke_long address, value
        mov.l   =\address,r1
        mov.l   =\value,r0
        mov.l   r0,@r1
        .endm
        ! From memory and to it, by way of r1 (which is left with where it was).
        .macro  load address, reg
        mov.l   =\address,r1
        mov.l   @r1,\reg
        .endm
        .macro  store reg, address
        mov.l   =\address,r1
        mov.l   \reg,@r1
        .endm
        ! \a x \b, both with sixteen bits after the point: in r0. It uses r1.
        .macro  times a, b
        dmuls.l \a,\b
        sts     mach,r1
        sts     macl,r0
        xtrct   r1,r0
        .endm
        ! Something to say: which letters it's in, how far down and across, and what.
        .macro  message colour, y, x, text
        .align  2
        .word   (\y*64+\x)*2, \colour<<12
        .asciz  \text
        .align  2
        .endm

_start: mov.l   =0x06003FF0,r15
        mov.l   =0xF0,r0                ! nothing's to interrupt until it's ready
        ldc     r0,sr
        mov     #3,r4                   ! the other processor off, and the sound's
        call    smpc
        mov     #7,r4
        call    smpc
        poke    TVMD, 0
        mov.l   =__bss_start,r1           ! our own memory
        mov.l   =__bss_end,r2
        mov     #0,r0
1:      cmp/hs  r2,r1
        bt      2f
        mov.l   r0,@r1
        bra     1b
        add     #4,r1
2:      mov.l   =VDP2_VRAM,r1
        mov.l   =0x20000,r2
        call    clear
        mov.l   =CRAM,r1
        mov.l   =0x400,r2
        call    clear
        mov.l   =RAMCTL,r1              ! VDP2's registers
        mov.l   =0x112/2,r2
        mov     #0,r0
3:      mov.w   r0,@r1
        dt      r2
        bf/s    3b
        add     #2,r1
        mov.l   =VDP1_VRAM,r1
        mov.l   =0x80000000,r0
        mov.l   r0,@r1
        poke    TVMR, 0
        poke    FBCR, 0                 ! a new picture every time
        poke    EWDR, 0
        poke    EWLR, 0
        poke    EWRR, 0x50DF
        poke    PTMR, 2
        mov.l   =font,r2
        mov.l   =LETTERS,r1
        mov.l   =59*8,r3
4:      mov.l   @r2+,r0
        mov.l   r0,@r1
        dt      r3
        bf/s    4b
        add     #4,r1
        poke    MPABN3, 0x0707
        poke    MPCDN3, 0x0707
        poke    PNCN3, 0x8000
        call    sound_on
        mov     #0x40,r4                ! ours for when the picture's been shown
        mov.l   =shown,r5
        call_bios BIOS_SETUINT
        mov     #-2,r4
        mov     #0,r5
        call_bios BIOS_CHGSCUIM
        mov     #0,r0
        ldc     r0,sr
        mov.l   =main,r0
        jmp     @r0
        nop
        .pool

! r2 longs of nothing at r1.
clear:  mov     #0,r0
1:      mov.l   r0,@r1
        dt      r2
        bf/s    1b
        add     #4,r1
        rts
        nop

! Asks something of the SMPC, and waits until it's done.
smpc:   mov.l   =SMPC_SF,r1
        mov     #1,r0
        mov.b   r0,@r1
        mov.l   =COMREG,r2
        mov.b   r4,@r2
1:      mov.b   @r1,r0
        tst     #1,r0
        bf      1b
        rts
        nop

! A picture's been shown: VDP1's list goes over if there's a new one, whatever else
! the program has to change changes, the music goes on, and the controllers are asked again.
shown:  push    pr, r8, r9
        sts.l   macl,@-r15
        sts.l   mach,@-r15
        mov.l   =ready,r8
        mov.l   @r8,r0
        tst     r0,r0
        bt      1f
        poke_long D0R, list
        poke_long D0W, 0x05C00000
        load    list_at, r0
        mov.l   =list,r2
        sub     r2,r0
        load    list_extra, r2          ! (or as much as the program says)
        tst     r2,r2
        bt      3f
        mov     r2,r0
3:      store   r0, D0C
        poke_long D0AD, 0x101
        poke_long D0MD, 7
        poke_long D0EN, 0x101
        load    each_picture, r0
        tst     r0,r0
        bt      2f
        jsr     @r0
        nop
2:      mov     #0,r0
        mov.l   r0,@r8
1:      load    pictures, r0
        add     #1,r0
        mov.l   r0,@r1
        call    music
        ! What was asked last time's been answered by now.
        mov.l   =OREG0,r2
        mov.l   =held,r3
        call    one_pad
        call    one_pad
        mov.l   =SMPC_SF,r1
        mov     #1,r0
        mov.b   r0,@r1
        mov.l   =IREG0,r1
        mov     #0,r0
        mov.b   r0,@r1
        mov     #8,r0
        mov.b   r0,@(2,r1)
        mov     #0xF0-256,r0
        mov.b   r0,@(4,r1)
        mov.l   =COMREG,r1
        mov     #0x10,r0
        mov.b   r0,@r1
        lds.l   @r15+,mach
        lds.l   @r15+,macl
        pop     r9, r8, pr
        rts
        nop
        .pool
! One controller's answer at r2, into three longs at r3: what's held, what's just been pressed, and which way the stick is.
one_pad:
        mov.b   @r2,r0
        extu.b  r0,r0
        mov     r0,r1
        mov.l   =0xF1,r0
        cmp/eq  r0,r1
        bf      8f                      ! there's nothing there
        mov.b   @(2,r2),r0
        and     #15,r0
        mov     r0,r9                   ! how much there is of it
        mov.b   @(4,r2),r0
        extu.b  r0,r1
        shll8   r1
        mov.b   @(6,r2),r0
        extu.b  r0,r0
        or      r1,r0
        not     r0,r0
        extu.w  r0,r0
        mov.l   @r3,r1                  ! (a program looks when it's ready: so what's pressed waits)
        mov.l   r0,@r3
        not     r1,r1
        and     r1,r0
        mov.l   @(4,r3),r1
        or      r1,r0
        mov.l   r0,@(4,r3)
        mov     #0,r0
        mov     #2,r1
        cmp/hi  r1,r9
        bf/s    7f
        mov     r0,r1
        mov.b   @(8,r2),r0
        extu.b  r0,r1
        add     #-128,r1
7:      mov.l   r1,@(8,r3)
        shll    r9
        add     #4,r9
        bra     9f
        add     r9,r2
8:      mov     #0,r0
        mov.l   r0,@r3
        mov.l   r0,@(8,r3)
        add     #2,r2
9:      rts
        add     #12,r3

! Waits for a picture to be shown, having finished the list.
next:   load    list_at, r2
        mov.l   =0x80000000,r0
        mov.l   r0,@r2
        add     #32,r2
        mov.l   r2,@r1
        poke_long ready, 1
        mov.l   =ready+THROUGH,r1
1:      mov.l   @r1,r0
        tst     r0,r0
        bf      1b
        rts
        nop
        .pool

! What's been pressed since the last time it was asked, on r4 (0 or 1).
pressed_on:
        mov     r4,r0
        shll    r0
        add     r4,r0
        shll2   r0
        mov.l   =held+4,r1
        add     r0,r1
        mov.l   @r1,r0
        mov     #0,r2
        rts
        mov.l   r2,@r1

! ---------------------------------------------------------------- Letters

! Says what's at r4 (see `message`).
say:    mov.w   @r4+,r1
        mov.w   @r4+,r3
        mov.l   =PAGE,r2
        add     r1,r2
1:      mov.b   @r4+,r0
        tst     r0,r0
        bt      2f
        add     #-32,r0
        or      r3,r0
        mov.w   r0,@r2
        bra     1b
        add     #2,r2
2:      rts
        nop
! The number r4, in r5 digits that end at r6 (as a message has it), in r7's colour (as it has it).
number: push    r8
        mov.l   =PAGE,r1
        add     r1,r6
        mov.l   =DVSR,r2
        mov     #10,r0
1:      mov.l   r0,@r2
        mov.l   r4,@(4,r2)
        mov.l   @(20,r2),r4
        mov.l   @(16,r2),r3
        add     #16,r3
        or      r7,r3
        mov.w   r3,@r6
        dt      r5
        bf/s    1b
        add     #-2,r6
        pop     r8
        rts
        nop
! A blank, over r5 letters from r4 on.
blank:  mov.l   =PAGE,r1
        add     r1,r4
        mov     #0,r0
1:      mov.w   r0,@r4
        dt      r5
        bf/s    1b
        add     #2,r4
        rts
        nop
        .pool

! ---------------------------------------------------------------- VDP1's list

! An empty list, but for where it's drawn and that the middle of the screen is 0, 0.
new_list:
        push    pr
        mov.l   =list,r0
        store   r0, list_at
        mov.l   =whole_screen,r4
        call    add_command
        mov.l   =middle,r4
        call    add_command
        pop     pr
        rts
        nop
! A command like the one at r4. Says where it is, to be finished.
add_command:
        load    list_at, r0
        mov     #8,r3
        mov     r0,r2
1:      mov.l   @r4+,r1
        mov.l   r1,@r2
        dt      r3
        bf/s    1b
        add     #4,r2
        mov.l   =list_end,r3
        cmp/hs  r3,r2
        bf      2f
        mov     r0,r2                   ! (there's no more room: the next goes over this one)
2:      store   r2, list_at
        rts
        nop
        .pool

        .align  4
whole_screen: .word 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 319, 223, 0, 0, 0, 0
middle: .word   10, 0, 0, 0, 0, 0, 160, 112, 0, 0, 0, 0, 0, 0, 0, 0

! ---------------------------------------------------------------- Sums

! The sine of r4, of which 1024 go all the way round: 16384's as big as it gets.
sine:   mov.l   =0x3FF,r0
        and     r4,r0
        shll    r0
        mov.l   =sines,r1
        rts
        mov.w   @(r0,r1),r0
cosine: mov.l   =0x100,r0
        bra     sine
        add     r0,r4
! Something different each time: 16 bits of it.
random: load    seed, r0
        mov.l   =1103515245,r2
        mul.l   r2,r0
        sts     macl,r0
        mov.l   =12345,r2
        add     r2,r0
        mov.l   r0,@r1
        shlr16  r0
        rts
        nop
        .pool
        .align  4
sines:  .sine   1024, 16384

        .include "font.s"
        .align  4
        .include "sound.s"

        .bss
        .align  4
ready:  .space  4                       ! the list's for showing
each_picture: .space 4                  ! something of the program's to do then
pictures: .space 4
held:   .space  12                      ! the first controller: held, pressed and stick; then the second's
        .space  12
seed:   .space  4
list_at: .space 4
list_extra: .space 4                    ! how many bytes go over, if there's something after the list too
        .align  5
list:   .space  LIST_MAX*32
list_end: .space 64+LIST_EXTRA
        .text
