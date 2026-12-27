! Ringrise: a world with rings, and its two moons, over a floor that goes on for ever.
!
! The two processors share the work. The second turns, lights and places every corner
! for the next picture, and works out how far away each line of the floor is, while the
! first sorts the last one's pieces and makes them into VDP1's commands. The floor's
! VDP2's own: one picture of 512 by 512, turned and stretched line by line.
!
! Left and right go round it, up and down nearer and further, and B and C lower and higher.
! Left alone for a while, it goes round by itself. Start's for the music.

        .equ    LIST_EXTRA, 384*8           ! (how each piece is lit goes over with the list)
        .include "lib/machine.s"
        .include "lib/stars.s"

        .equ    FAR, 256                    ! how far the screen is from the eye, in dots
        .equ    HORIZON, 88                 ! how far down it is
        .equ    FLOOR, 0x25E40000
        .equ    TABLE, 0x25E20000           ! VDP2: how the floor's turned
        .equ    DEPTHS, 0x25E21000          ! and how far off each line is
        .equ    SHADES, LIST_MAX*32+64         ! VDP1: after the list, how each piece is lit
        .equ    THINGS, 8
        .equ    CORNERS, 700
        .equ    PIECES, 384

! Something to be drawn. (For the second processor: it's 64 bytes.)
        .equ    MESH, 0                     ! its shape
        .equ    IS_SHADOW, 4
        .equ    TURN, 8                     ! nine words: 16384 is one
        .equ    AT, 28                      ! where its middle is from the eye, in 32nds
        .equ    LIGHT, 40                   ! which way the light is, as it sees it
        .equ    OUT, 48                     ! where its corners go
! A shape: how many corners and pieces, whether it's flat (so seen from both sides), and where they are.
! A corner's where it is, in 32nds, and which way it faces; a piece is four corners, and a colour.
! And a corner that's been placed is: across, down, how far, how light.

main:   call    draw_stars
        call    draw_floor
        mov.l   =screen,r2
        mov.l   =TVMD,r3
1:      mov.w   @r2+,r1
        mov.w   @r2+,r0
        tst     r1,r1
        bt      2f
        extu.w  r1,r1
        add     r3,r1
        bra     1b
        mov.w   r0,@r1
2:      mov.l   =CRAM,r1
        mov.l   =colours,r2
        mov.l   =128+16,r3
3:      mov.l   @r2+,r0
        mov.l   r0,@r1
        dt      r3
        bf/s    3b
        add     #4,r1
        mov.l   =VDP2_VRAM+0x18000,r1
        mov.l   =sky,r2
        mov.l   =224,r3
4:      mov.w   @r2+,r0
        mov.w   r0,@r1
        dt      r3
        bf/s    4b
        add     #2,r1
        mov.l   =title,r4
        call    say
        ! The shapes.
        mov.l   =world_shape,r4
        mov.l   =world_like,r5
        call    make_ball
        mov.l   =moon_shape,r4
        mov.l   =moon_like,r5
        call    make_ball
        mov.l   =ring_shape,r4
        call    make_ring
        poke_long distance, 150<<16
        poke_long height, 60<<16
        poke_long heading, 100<<16
        ! The second processor.
        poke_long BIOS_SLAVE_ENTRY, second
        mov     #2,r4
        call    smpc
        mov.l   =the_tune,r4
        call    tune
        call    look
        mov     #0,r4                   ! something for it to be getting on with
        call    set_out
        call    ask
        poke_long list_extra, SHADES+PIECES*8
        poke_long each_picture, turn_floor
        poke    TVMD, 0x8000

again:  call    answered
        poke_byte CCR, 0x11             ! (what's in the cache is what was there before)
        call    look
        load    which, r4
        mov     #1,r0
        xor     r0,r4
        mov.l   r4,@r1
        call    set_out
        call    ask
        call    new_list
        poke    list+32+14, HORIZON     ! (that's 0, for this)
        load    which, r4
        mov     #1,r0
        xor     r0,r4
        call    build
        call    next
        bra     again
        nop
        .pool

! ---------------------------------------------------------------- The two of them

! There's work for the second.
ask:    load    which, r4
        mov.l   =job+THROUGH,r1
        mov.l   r4,@r1
        mov     #1,r0
        mov.l   r0,@(4,r1)
        mov.l   =MINIT,r1               ! (what it's waiting for)
        mov     #-1,r0
        rts
        mov.w   r0,@r1
! Waits until it's done.
answered:
        mov.l   =job+4+THROUGH,r1
1:      mov.l   @r1,r0
        tst     r0,r0
        bf      1b
        rts
        nop

second: mov     #0xF0-256,r0
        extu.b  r0,r0
        ldc     r0,sr
1:      mov.l   =FTCSR,r1               ! nothing to do until it's asked
        mov.b   @r1,r0
        tst     #0x80,r0
        bt      1b
        mov     #0,r0
        mov.b   r0,@r1
        poke_byte CCR, 0x11
        mov.l   =job+THROUGH,r1
        mov.l   @r1,r8
        ! How far off each line of the floor is.
        mov     r8,r0
        mov.l   =depths,r9
        tst     r0,r0
        bt      2f
        mov.l   =depths+224*4,r9
2:      load    height, r10
        mov     #0,r11
        mov.l   =DVSR,r12
        mov.l   =0x80000000,r2          ! (there's nothing above the horizon)
3:      mov     r11,r0
        mov     #HORIZON+3,r1
        cmp/ge  r1,r0
        bt      4f
        bra     5f
        mov.l   r2,@r9
4:      add     #-HORIZON,r0
        mov.l   r0,@r12
        mov.l   r10,@(4,r12)
        mov.l   @(20,r12),r0
        mov.l   r0,@r9
5:      add     #4,r9
        add     #1,r11
        mov.l   =224,r0
        cmp/eq  r0,r11
        bf      3b
        ! And then each thing.
        mov     r8,r0
        mov.l   =things,r8
        tst     r0,r0
        bt      6f
        mov.l   =things+THINGS*64,r8
6:      mov     #THINGS,r9
7:      mov     r8,r4
        call    place
        dt      r9
        bf/s    7b
        add     #64,r8
        mov.l   =job+4+THROUGH,r1
        mov     #0,r0
        mov.l   r0,@r1
        mov.l   =second,r0
        jmp     @r0
        nop
        .pool

! Places every corner of the thing at r4.
place:  push    r8, r9, r10, r11, r12, r13, r14
        mov     r4,r14
        mov.l   @(MESH,r14),r8
        mov.l   @r8,r9                  ! how many
        mov.l   @(12,r8),r8             ! and where they are
        mov.l   @(OUT,r14),r10
        mov.l   =DVSR,r11
        mov     r14,r12
        add     #TURN,r12
1:      mov     r12,r1
        ! Across.
        clrmac
        mac.w   @r1+,@r8+
        mac.w   @r1+,@r8+
        mac.w   @r1+,@r8+
        add     #-6,r8
        sts     macl,r2
        shll2   r2
        shlr16  r2
        exts.w  r2,r2
        mov.l   @(AT,r14),r0
        add     r0,r2
        ! Up.
        clrmac
        mac.w   @r1+,@r8+
        mac.w   @r1+,@r8+
        mac.w   @r1+,@r8+
        add     #-6,r8
        sts     macl,r3
        shll2   r3
        shlr16  r3
        exts.w  r3,r3
        mov.l   @(AT+4,r14),r0
        add     r0,r3
        ! And away.
        clrmac
        mac.w   @r1+,@r8+
        mac.w   @r1+,@r8+
        mac.w   @r1+,@r8+
        sts     macl,r4
        shll2   r4
        shlr16  r4
        exts.w  r4,r4
        mov.l   @(AT+8,r14),r0
        add     r0,r4
        mov     #64,r0                  ! (never behind the eye)
        cmp/gt  r0,r4
        bt      2f
        mov     r0,r4
2:      shll8   r2                      ! where that is on the screen. While it divides...
        shll8   r3
        mov.l   r4,@r11
        mov.l   r2,@(4,r11)
        ! ...how light it is there.
        mov     r14,r1
        add     #LIGHT,r1
        clrmac
        mac.w   @r1+,@r8+
        mac.w   @r1+,@r8+
        mac.w   @r1+,@r8+
        sts     macl,r5
        shll2   r5
        shlr16  r5
        exts.w  r5,r5                   ! from -16384 to 16384
        mov.l   @(20,r11),r0
        mov.l   r3,@(4,r11)
        mov.w   r0,@r10
        mov.l   @(MESH,r14),r1
        mov.l   @(8,r1),r0
        tst     r0,r0
        bt      3f
        cmp/pz  r5
        bt      3f
        neg     r5,r5                   ! (it comes through something flat)
        shar    r5
3:      shlr8   r5
        exts.b  r5,r5
        shar    r5
        shar    r5                      ! from -16 to 16
        mov     #-11,r0                 ! it's never quite dark
        cmp/gt  r0,r5
        bt      4f
        mov     r0,r5
4:      mov     #14,r0
        cmp/gt  r0,r5
        bf      5f
        mov     r0,r5
5:      add     #16,r5
        mov     r5,r0
        shll2   r0
        shll2   r0
        shll    r0
        or      r5,r0
        shll2   r0
        shll2   r0
        shll    r0
        or      r5,r0
        mov.w   r0,@(6,r10)
        mov     r4,r0
        mov.w   r0,@(4,r10)
        mov.l   @(20,r11),r0
        neg     r0,r0
        mov.w   r0,@(2,r10)
        dt      r9
        bt/s    6f
        add     #8,r10
        bra     1b
        nop
6:      pop     r14, r13, r12, r11, r10, r9, r8
        rts
        nop
        .pool

! ---------------------------------------------------------------- Where everything is

! Goes round, or where it's told.
look:   push    pr, r8
        load    held, r8
        mov.l   =idle,r1
        mov.l   =0xF700,r0
        tst     r0,r8
        bf      1f
        mov.l   @r1,r0
        add     #1,r0
        bra     2f
        mov.l   r0,@r1
1:      mov     #0,r0
        mov.l   r0,@r1
2:      mov.l   =240,r2
        cmp/hs  r2,r0
        bf      3f
        mov.l   =RIGHT,r8               ! a while since anyone did anything
3:      mov     #0,r2
        mov.l   =RIGHT,r0
        tst     r0,r8
        bt      4f
        mov.l   =0x18000,r2
4:      mov.l   =LEFT,r0
        tst     r0,r8
        bt      5f
        mov.l   =-0x18000,r2
5:      load    turning, r0             ! (it takes a moment to get going)
        sub     r0,r2
        shar    r2
        shar    r2
        shar    r2
        shar    r2
        add     r2,r0
        mov.l   r0,@r1
        mov     r0,r2
        load    heading, r0
        add     r2,r0
        mov.l   r0,@r1
        mov     r8,r4
        mov     #UP>>12,r5
        mov     #DOWN>>12,r6
        shll8   r5
        shll2   r5
        shll2   r5
        shll8   r6
        shll2   r6
        shll2   r6
        mov.l   =distance,r1
        mov.l   =-0x18000,r7
        mov.l   =limits,r2
        call    slide
        mov.l   =BUTTON_B,r5
        mov.l   =BUTTON_C,r6
        mov.l   =height,r1
        mov.l   =-0xC000,r7
        mov.l   =limits+8,r2
        call    slide
        mov     #0,r4
        call    pressed_on
        mov.l   =START,r1
        tst     r1,r0
        bt      8f
        load    silent, r0
        xor     #1,r0
        mov.l   r0,@r1
        tst     r0,r0
        bt      7f
        call    hush
        bra     8f
        nop
7:      mov.l   =the_tune,r4
        call    tune
8:      pop     r8, pr
        rts
        nop
! Adds r7 to what's at r1 if r5's held (of r4), and takes it away if r6 is, between the two at r2.
slide:  mov.l   @r1,r3
        tst     r5,r4
        bt      1f
        add     r7,r3
1:      tst     r6,r4
        bt      2f
        sub     r7,r3
2:      mov.l   @r2+,r0
        cmp/ge  r0,r3
        bt      3f
        mov     r0,r3
3:      mov.l   @r2,r0
        cmp/gt  r0,r3
        bf      4f
        mov     r0,r3
4:      rts
        mov.l   r3,@r1
        .pool
        .align  2
limits: .long   100<<16, 260<<16, 34<<16, 130<<16

! Sets out where everything will be, in set r4: and how the floor's turned.
set_out:
        push    pr, r8, r9, r10, r11, r12, r13, r14
        mov     r4,r14
        load    heading, r4
        shlr16  r4
        mov     r4,r8
        call    sine
        mov     r0,r9
        mov     r8,r4
        call    cosine
        mov     r0,r10
        ! The eye's that far back from the middle.
        load    distance, r2
        shlr8   r2                      ! (six bits after the point, and fourteen of the sine's)
        shlr2   r2
        mov     r9,r3
        muls.w  r2,r3
        sts     macl,r3
        shar    r3
        shar    r3
        shar    r3
        shar    r3
        neg     r3,r3
        mov     r10,r4
        muls.w  r2,r4
        sts     macl,r4
        shar    r4
        shar    r4
        shar    r4
        shar    r4
        neg     r4,r4
        mov.l   =floor_next,r1
        mov     r14,r0
        tst     r0,r0
        bt      1f
        add     #24,r1
1:      mov     r9,r0
        shll2   r0
        mov.l   r0,@r1                  ! sine and cosine, with sixteen bits after the point
        mov     r10,r0
        shll2   r0
        mov.l   r0,@(4,r1)
        mov.l   =96<<16,r0              ! (its middle's at 256, 256: and 160 of that is the screen's)
        add     r0,r3
        mov.l   r3,@(8,r1)
        mov.l   =256<<16,r0
        add     r0,r4
        mov.l   r4,@(12,r1)

        mov.l   =things,r12
        mov.l   =corners,r13
        mov     r14,r0
        tst     r0,r0
        bt      2f
        mov.l   =things+THINGS*64,r12
        mov.l   =corners+CORNERS*8,r13
2:      mov.l   =the_things,r11
        mov     #THINGS/2,r14
one:    mov.l   @r11+,r0                ! its shape
        mov.l   r0,@(MESH,r12)
        ! Where it is: some go round.
        mov.l   @r11+,r4                ! how fast it goes round
        load    pictures, r0
        mul.l   r0,r4
        sts     macl,r4
        shlr2   r4
        mov.l   @r11+,r8                ! how far out
        push    r4
        call    sine
        muls.w  r8,r0
        sts     macl,r5
        pop     r4
        push    r5
        call    cosine
        muls.w  r8,r0
        sts     macl,r6
        pop     r5
        shll2   r5
        shlr16  r5
        exts.w  r5,r5                   ! where that is, in 32nds: r5 across, r6 away
        shll2   r6
        shlr16  r6
        exts.w  r6,r6
        ! As the eye sees it.
        muls.w  r10,r5
        sts     macl,r1
        muls.w  r9,r6
        sts     macl,r0
        sub     r0,r1
        shll2   r1
        shlr16  r1
        exts.w  r1,r1
        mov.l   r1,@(AT,r12)
        load    distance, r0
        shlr8   r0
        shlr2   r0
        shlr    r0
        muls.w  r9,r5
        sts     macl,r1
        muls.w  r10,r6
        sts     macl,r2
        add     r2,r1
        shll2   r1
        shlr16  r1
        exts.w  r1,r1
        add     r0,r1
        mov.l   r1,@(AT+8,r12)
        load    height, r0
        shlr8   r0
        shlr2   r0
        shlr    r0
        mov.l   @r11+,r2                ! how high it is
        sub     r0,r2
        mov.l   r2,@(AT+4,r12)
        neg     r0,r8                   ! (and the floor)
        ! How it's turned: by itself, leaning over, and then by the eye.
        mov.l   @r11+,r4
        load    pictures, r0
        mul.l   r0,r4
        sts     macl,r4
        shlr2   r4
        push    r8, r9, r10
        mov     r4,r8
        call    sine
        mov     r0,r5
        mov     r8,r4
        push    r5
        call    cosine
        pop     r5
        mov     r0,r6                   ! r5, r6: its own turn's sine and cosine
        pop     r10, r9, r8
        mov.l   =LEAN_SINE,r2
        mov.l   =LEAN_COSINE,r3
        ! Each column's where one of its own directions goes: first in the world, then to the eye.
        ! Its x: (cos.C, cos.S, -sin)   its y: (-S, C, 0)   its z: (sin.C, sin.S, cos)
        .macro  scaled a, b, to
        muls.w  \a,\b
        sts     macl,\to
        shll2   \to
        shlr16  \to
        exts.w  \to,\to
        .endm
        ! To the eye: across is x.cos - z.sin, and away is x.sin + z.cos (the eye's, in r10 and r9).
        .macro  column x, y, z, n
        muls.w  \x,r10
        sts     macl,r0
        muls.w  \z,r9
        sts     macl,r1
        sub     r1,r0
        shll2   r0
        shlr16  r0
        mov.w   r0,@(TURN+(\n)*2,r12)
        mov     \y,r0
        mov.w   r0,@(TURN+6+(\n)*2,r12)
        muls.w  \x,r9
        sts     macl,r0
        muls.w  \z,r10
        sts     macl,r1
        add     r1,r0
        shll2   r0
        shlr16  r0
        mov.w   r0,@(TURN+12+(\n)*2,r12)
        ! And how much of the light's along it: that's fixed, in the world.
        mov.l   =light,r1
        mov.w   @r1+,r0
        muls.w  \x,r0
        sts     macl,r7
        mov.w   @r1+,r0
        muls.w  \y,r0
        sts     macl,r0
        add     r0,r7
        mov.w   @r1+,r0
        muls.w  \z,r0
        sts     macl,r0
        add     r0,r7
        shll2   r7
        shlr16  r7
        mov     r7,r0
        mov     r12,r1
        add     #LIGHT,r1
        mov.w   r0,@((\n)*2,r1)
        .endm
        push    r8, r14
        scaled  r6, r3, r4
        scaled  r6, r2, r8
        neg     r5,r14
        column  r4, r8, r14, 0
        neg     r2,r4
        mov     r3,r8
        mov     #0,r14
        column  r4, r8, r14, 1
        scaled  r5, r3, r4
        scaled  r5, r2, r8
        mov     r6,r14
        column  r4, r8, r14, 2
        pop     r14, r8
        mov.l   r13,@(OUT,r12)
        mov.l   @(MESH,r12),r1
        mov.l   @r1,r0
        shll2   r0
        shll    r0
        add     r0,r13
        mov     #0,r0
        mov.l   r0,@(IS_SHADOW,r12)
        ! Its shadow's the same thing, with no height at all, on the floor.
        mov     #16,r3
        mov     r12,r2
        add     #64,r2
        mov     r2,r4
        mov     r12,r1
3:      mov.l   @r1+,r0
        mov.l   r0,@r2
        dt      r3
        bf/s    3b
        add     #4,r2
        mov     #1,r0
        mov.l   r0,@(IS_SHADOW,r4)
        mov     #0,r0
        mov.w   r0,@(TURN+6,r4)
        mov.w   r0,@(TURN+8,r4)
        mov.w   r0,@(TURN+10,r4)
        mov.l   r8,@(AT+4,r4)
        mov.l   r13,@(OUT,r4)
        mov.l   @(MESH,r4),r1
        mov.l   @r1,r0
        shll2   r0
        shll    r0
        add     r0,r13
        mov     #127,r0
        add     r0,r12
        dt      r14
        bt/s    4f
        add     #1,r12
        mov.l   =one,r0
        jmp     @r0
        nop
4:      pop     r14, r13, r12, r11, r10, r9, r8, pr
        rts
        nop
        .pool
        .equ    LEAN_SINE, 6270             ! 22.5 degrees
        .equ    LEAN_COSINE, 15137
        .align  2
! Each one's shape, how fast it goes round and how far out, how high it is, and how fast it turns.
the_things: .long world_shape, 0, 0, 56*32, 5
        .long   ring_shape, 0, 0, 56*32, 2
        .long   moon_shape, 9, 104*32, 70*32, 12
        .long   moon_shape, -5, 84*32, 26*32, -9
light:  .word   -9000, 11500, -7300, 0

! While nothing's being shown: the floor goes as VDP1's picture does, which is drawn a turn before it's seen.
turn_floor:
        push    r8, r9
        load    which, r0
        mov.l   =floor_next,r2          ! (this set's the one that's just gone over)
        mov.l   =depths,r3
        tst     r0,r0
        bf      1f
        add     #24,r2
        mov.l   =depths+224*4,r3
1:      mov.l   =floor_now,r8           ! what was sent last time, and now this
        mov.l   =TABLE,r1
        mov.l   @r8,r4
        mov.l   @(4,r8),r5
        mov.l   @(8,r8),r6
        mov.l   @(12,r8),r7
        mov.l   @r2+,r0
        mov.l   r0,@r8
        mov.l   @r2+,r0
        mov.l   r0,@(4,r8)
        mov.l   @r2+,r0
        mov.l   r0,@(8,r8)
        mov.l   @r2+,r0
        mov.l   r0,@(12,r8)
        mov.l   =FAR<<16,r0
        mov.l   r0,@(8,r1)              ! where the screen begins
        mov.l   =0x10000,r0
        mov.l   r0,@(0x14,r1)           ! a dot across is one across
        mov.l   r5,@(0x1C,r1)
        mov.l   r4,@(0x24,r1)
        neg     r4,r0
        mov.l   r0,@(0x28,r1)
        mov.l   r5,@(0x30,r1)
        mov.l   =160<<16,r0             ! the middle it's turned about
        mov.l   r0,@(0x34,r1)
        mov.l   r0,@(0x3C,r1)
        add     #0x44,r1
        mov.l   r6,@r1
        mov.l   r7,@(4,r1)
        mov.l   =0x84000000,r0          ! where the depths are, and the next line's
        mov.l   r0,@(0x10,r1)
        mov.l   =0x10000,r0
        mov.l   r0,@(0x14,r1)
        mov.l   =DEPTHS,r1
        mov.l   =depths_now,r2
        mov.l   =224,r4
2:      mov.l   @r2,r0
        mov.l   r0,@r1
        add     #4,r1
        mov.l   @r3+,r0
        mov.l   r0,@r2
        dt      r4
        bf/s    2b
        add     #4,r2
        load    pictures, r0            ! the stars go round too
        load    heading, r0
        shlr16  r0
        mov.l   =SCXN2,r1
        pop     r9, r8
        rts
        mov.w   r0,@r1
        .pool

! ---------------------------------------------------------------- VDP1's list

! Every piece of set r4, those furthest away first.
build:  push    pr, r8, r9, r10, r11, r12, r13, r14
        mov.l   =things,r8
        mov     r4,r0
        tst     r0,r0
        bt      1f
        mov.l   =things+THINGS*64,r8
1:      mov.l   =buckets,r1             ! none yet, at any distance
        mov.l   =256,r2
        call    clear
        mov.l   =sorted,r13
        mov     #THINGS,r14
2:      mov.l   @(MESH,r8),r9
        mov.l   @(4,r9),r10             ! how many pieces
        mov.l   @(16,r9),r11
        mov.l   @(OUT,r8),r12
3:      ! Where its four corners are.
        mov.w   @r11+,r0
        add     r12,r0
        mov     r0,r1
        mov.w   @r11+,r0
        add     r12,r0
        mov     r0,r2
        mov.w   @r11+,r0
        add     r12,r0
        mov     r0,r3
        mov.w   @r11+,r0
        add     r12,r0
        mov     r0,r4
        mov.w   @r11+,r5
        mov.l   @(8,r9),r0
        tst     r0,r0
        bf      4f                      ! (something flat's seen from both sides)
        push    r5, r9, r10
        mov.w   @r3,r5                  ! which way round it goes says which side this is
        mov.w   @r1,r0
        sub     r0,r5
        mov.w   @(2,r4),r0
        mov     r0,r6
        mov.w   @(2,r2),r0
        sub     r0,r6
        muls.w  r5,r6
        sts     macl,r7
        mov.w   @(2,r3),r0
        mov     r0,r5
        mov.w   @(2,r1),r0
        sub     r0,r5
        mov.w   @r4,r6
        mov.w   @r2,r0
        sub     r0,r6
        muls.w  r5,r6
        sts     macl,r0
        cmp/gt  r0,r7
        pop     r10, r9, r5
        bf      6f
4:      ! How far off it is.
        mov.w   @(4,r1),r0
        mov     r0,r6
        mov.w   @(4,r3),r0
        add     r0,r6
        mov.w   @(4,r2),r0
        add     r0,r6
        mov.w   @(4,r4),r0
        add     r0,r6
        shlr8   r6
        shlr    r6
        mov.l   =255,r0
        cmp/hi  r0,r6
        bf      5f
        mov     r0,r6
5:      mov.l   @(IS_SHADOW,r8),r7      ! (shadows are behind it all)
        tst     r7,r7
        bt      7f
        mov     r0,r6
7:      mov     r6,r0
        shll2   r0
        mov.l   =buckets,r6
        add     r0,r6
        mov.l   @r6,r0
        mov.l   r0,@r13                 ! what was there comes after it
        mov.l   r13,@r6
        mov.l   r1,@(4,r13)
        mov.l   r2,@(8,r13)
        mov.l   r3,@(12,r13)
        mov.l   r4,@(16,r13)
        mov     r5,r0
        tst     r7,r7
        bt      8f
        mov     #0,r0
8:      mov.l   r0,@(20,r13)
        add     #24,r13
6:      dt      r10
        bf      3b
        add     #64,r8
        dt      r14
        bt      9f
        bra     2b
        nop
9:      ! And now from the back.
        mov.l   =buckets+255*4,r8
        mov.l   =256,r9
        mov.l   =list+SHADES,r10
        mov.l   =SHADES/8,r11
        load    list_at, r12
        mov.l   =PIECES,r14
10:     mov.l   @r8,r13
        bra     12f
        add     #-4,r8
11:     mov.l   @(20,r13),r5
        mov     #4,r0                   ! a polygon
        mov.w   r0,@r12
        mov     #0,r0
        mov.w   r0,@(2,r12)
        mov.l   =0x01C0,r0              ! every other dot of it, for a shadow
        tst     r5,r5
        bt      13f
        mov.l   =0x00C4,r0              ! or lit
13:     mov.w   r0,@(4,r12)
        mov     r5,r0
        tst     r5,r5
        bf      14f
        mov.l   =0x8842,r0
14:     mov.w   r0,@(6,r12)
        mov     r12,r7
        add     #12,r7
        mov     r13,r6
        add     #4,r6
        mov     #4,r4
15:     mov.l   @r6+,r1
        mov.l   @r1,r0
        mov.l   r0,@r7
        add     #4,r7
        mov.w   @(6,r1),r0
        mov.w   r0,@r10
        dt      r4
        bf/s    15b
        add     #2,r10
        mov     r11,r0
        mov.w   r0,@(28,r12)
        add     #1,r11
        add     #32,r12
        mov.l   @r13,r13
        dt      r14
        bt      16f
12:     tst     r13,r13
        bf      11b
        dt      r9
        bf      10b
16:     store   r12, list_at
        pop     r14, r13, r12, r11, r10, r9, r8, pr
        rts
        nop
        .pool

! ---------------------------------------------------------------- Shapes

! A ball at r4, like r5 says: how many pieces round and down, how big, and each row's colour.
make_ball:
        push    pr, r8, r9, r10, r11, r12, r13, r14
        mov     r4,r14
        mov     r5,r13
        mov     r14,r12
        add     #32,r12
        mov.l   r12,@(12,r14)
        mov     #0,r8                   ! which row of corners
1:      mov     r8,r4
        shll8   r4
        shll    r4
        mov.l   @(4,r13),r5
        call    divide
        mov     r0,r9
        mov     r9,r4
        call    cosine
        mov     r0,r10                  ! how far up
        mov     r9,r4
        call    sine
        mov     r0,r11                  ! and how wide it is there
        mov     #0,r9
2:      mov     r9,r4
        shll8   r4
        shll2   r4
        mov.l   @r13,r5
        call    divide
        mov     r0,r5
        mov     r5,r4
        call    cosine
        scaled  r0, r11, r2
        push    r2
        mov     r5,r4
        call    sine
        scaled  r0, r11, r3
        pop     r2
        mov.l   @(8,r13),r7
        scaled  r2, r7, r0
        mov.w   r0,@r12
        scaled  r10, r7, r0
        mov.w   r0,@(2,r12)
        scaled  r3, r7, r0
        mov.w   r0,@(4,r12)
        mov     r2,r0
        mov.w   r0,@(6,r12)
        mov     r10,r0
        mov.w   r0,@(8,r12)
        mov     r3,r0
        mov.w   r0,@(10,r12)
        add     #12,r12
        add     #1,r9
        mov.l   @r13,r0
        cmp/eq  r0,r9
        bf      2b
        add     #1,r8
        mov.l   @(4,r13),r0
        cmp/gt  r0,r8
        bf      1b
        mov.l   r12,@(16,r14)
        mov.l   @r13,r5
        mov.l   @(4,r13),r6
        mul.l   r5,r6
        sts     macl,r0
        mov.l   r0,@(4,r14)
        add     r5,r0
        mov.l   r0,@r14
        mov     #0,r0
        mov.l   r0,@(8,r14)
        ! The pieces: each corner's by how far on it'll be once it's been placed.
        mov     r13,r10
        add     #12,r10
        mov     #0,r8
3:      mov     #0,r9
4:      mov     r9,r0
        add     #1,r0
        cmp/eq  r0,r5
        bf      5f
        mov     #0,r0
5:      mul.l   r8,r5
        sts     macl,r1
        mov     r1,r2
        add     r9,r1
        add     r0,r2
        shll2   r1
        shll    r1
        shll2   r2
        shll    r2
        mov.w   r1,@r12
        mov     r2,r0
        mov.w   r0,@(2,r12)
        mov     r5,r3
        shll2   r3
        shll    r3
        add     r3,r2
        add     r3,r1
        mov     r2,r0
        mov.w   r0,@(4,r12)
        mov     r1,r0
        mov.w   r0,@(6,r12)
        mov.w   @r10,r0
        mov.w   r0,@(8,r12)
        add     #10,r12
        add     #1,r9
        cmp/eq  r5,r9
        bf      4b
        add     #2,r10
        add     #1,r8
        cmp/eq  r6,r8
        bf      3b
        pop     r14, r13, r12, r11, r10, r9, r8, pr
        rts
        nop
        .pool

! The rings, at r4: three rows of 32 corners, so two of pieces.
make_ring:
        push    pr, r8, r9, r10, r11, r12, r14
        mov     r4,r14
        mov     r14,r12
        add     #32,r12
        mov.l   r12,@(12,r14)
        mov.l   =ring_sizes,r11
        mov     #3,r8
1:      mov.w   @r11+,r10
        mov     #0,r9
2:      mov     r9,r4
        call    cosine
        scaled  r0, r10, r2
        mov.w   r2,@r12
        mov     #0,r0
        mov.w   r0,@(2,r12)
        mov.w   r0,@(6,r12)
        mov.w   r0,@(10,r12)
        mov.l   =16384,r0
        mov.w   r0,@(8,r12)
        mov     r9,r4
        call    sine
        scaled  r0, r10, r2
        mov     r2,r0
        mov.w   r0,@(4,r12)
        add     #12,r12
        add     #32,r9
        mov.l   =1024,r0
        cmp/eq  r0,r9
        bf      2b
        dt      r8
        bf      1b
        mov.l   r12,@(16,r14)
        mov     #96,r0
        mov.l   r0,@r14
        mov     #64,r0
        mov.l   r0,@(4,r14)
        mov     #1,r0
        mov.l   r0,@(8,r14)
        mov     #0,r8
3:      mov     r8,r1
        mov     r8,r0
        add     #1,r0
        and     #31,r0
        mov     r8,r2
        mov     #32,r3
        and     r3,r2
        or      r0,r2                   ! the next one round
        shll2   r1
        shll    r1
        shll2   r2
        shll    r2
        mov.w   r1,@r12
        mov     r2,r0
        mov.w   r0,@(2,r12)
        mov.l   =256,r3
        add     r3,r1
        add     r3,r2
        mov     r2,r0
        mov.w   r0,@(4,r12)
        mov     r1,r0
        mov.w   r0,@(6,r12)
        mov     r8,r0
        shlr2   r0
        shlr2   r0
        shlr    r0
        shll    r0
        mov.l   =ring_colours,r1
        mov.w   @(r0,r1),r0
        mov.w   r0,@(8,r12)
        add     #10,r12
        add     #1,r8
        mov     #64,r0
        cmp/eq  r0,r8
        bf      3b
        pop     r14, r12, r11, r10, r9, r8, pr
        rts
        nop
        .pool
! r4 by r5, in r0.
divide: mov.l   =DVSR,r1
        mov.l   r5,@r1
        mov.l   r4,@(4,r1)
        rts
        mov.l   @(20,r1),r0
        .pool

        .align  2
world_like: .long 14, 9, 30*32
        .word   0xC631, 0xB252, 0xC672, 0xAE11, 0xBE73, 0xAA0F, 0xBE52, 0xB231, 0xC631, 0
        .align  2
moon_like: .long 8, 5, 9*32
        .word   0xCA52, 0xC210, 0xC631, 0xC210, 0xCA52, 0
ring_sizes: .word 40*32, 53*32, 66*32
ring_colours: .word 0xBE94, 0xAE0F
        .align  2

! ---------------------------------------------------------------- The floor

! Squares, with a round place in the middle, 512 by 512.
draw_floor:
        push    pr, r8, r9, r10, r11
        mov.l   =FLOOR,r8
        mov     #0,r9
1:      mov     #0,r10
2:      mov     #4,r11                  ! four dots to a long
3:      mov     r10,r1
        mov.l   =-256,r2
        add     r2,r1
        muls.w  r1,r1
        sts     macl,r3
        mov     r9,r1
        add     r2,r1
        muls.w  r1,r1
        sts     macl,r1
        add     r1,r3                   ! how far it is from the middle, squared
        mov.l   =96*96,r2
        cmp/gt  r2,r3
        bf      5f
        mov     r10,r0                  ! a line round each square
        and     #63,r0
        mov     r9,r1
        mov     #63,r2
        and     r2,r1
        mov     #2,r2
        cmp/hs  r2,r0
        bf      4f
        cmp/hs  r2,r1
        bf      4f
        xor     r1,r0                   ! and some grain in it
        mov     r0,r1
        shlr2   r1
        xor     r1,r0
        and     #7,r0
        mov     r10,r1
        xor     r9,r1
        mov     r1,r2
        mov     #64,r1
        tst     r1,r2
        bt      6f
        add     #8,r0
        bra     6f
        nop
4:      bra     6f
        mov     #16,r0
5:      mov     r3,r0
        shlr8   r0
        shlr    r0
        and     #15,r0
        add     #17,r0
6:      add     #1,r0
        shll8   r4
        or      r0,r4
        dt      r11
        bf/s    3b
        add     #1,r10
        mov.l   r4,@r8
        add     #4,r8
        mov.l   =512,r0
        cmp/eq  r0,r10
        bf      2b
        add     #1,r9
        cmp/eq  r0,r9
        bt      7f
        bra     1b
        nop
7:      pop     r11, r10, r9, r8, pr
        rts
        nop
        .pool

        .align  2
screen: .word   0x0E, 0x13F4                    ! the last two parts of the memory are the floor's, and the second's how it's turned
        .word   0x10, 0xFF67, 0x12, 0x23FF, 0x14, 0xFFFF, 0x16, 0xFFFF
        .word   0x18, 0xFFFF, 0x1A, 0xFFFF, 0x1C, 0xFFFF, 0x1E, 0xFFFF
        .word   0x20, 0x001C
        .word   0x2A, 0x1600                    ! the floor: a bitmap, of 256 colours
        .word   0x2E, 0x0001                    ! (the second lot)
        .word   0x34, 0x8000
        .word   0x3E, 0x0002
        .word   0x48, 0x0A0A, 0x4A, 0x0A0A
        .word   0xAC, 0x8000, 0xAE, 0xC000
        .word   0xB4, 0x0001                    ! it's as far off as the table says, a line at a time
        .word   0xBC, 0x0001, 0xBE, 0x0000
        .word   0xE0, 0x0020
        .word   0xF0, 0x0505, 0xF2, 0x0505, 0xF4, 0x0505, 0xF6, 0x0505
        .word   0xFA, 0x0701, 0xFC, 0x0002
        .word   0, 0
colours: .rgb   0, 0xF0E8D8, 0x282030, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .fill   16, 2, 0
        .fill   16, 2, 0
        .rgb    0, 0xFFFFFF, 0xB0C0F0, 0x6878B8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .fill   192, 2, 0
        .word   0
        .tabw   8, 0x8000 | (4 + i/4) | (9 + i/3) << 5 | (13 + i/2) << 10
        .tabw   8, 0x8000 | (6 + i/4) | (12 + i/3) << 5 | (17 + i/2) << 10
        .word   0xE2CC
        .tabw   16, 0x8000 | (9 + i) | (8 + i*3/4) << 5 | (15 + i/3) << 10
        .fill   8, 2, 0
sky:    .tabw   224, 0x8000 | (1 + (i<100)*i*i/500) | (1 + (i<100)*i*i/800) << 5 | (4 + (i<100)*i/5) << 10
        .align  2
title:  message 0, 25, 5, "D-PAD: ROUND, NEAR   B, C: HEIGHT"

! ---------------------------------------------------------------- What it plays

bells:  instrument SOFT, 30, 7, 5, 9, 30, 0x14, 6, 9, 1
strings: instrument BRASS, 7, 0, 0, 7, 72, 0x08, 6
low:    instrument ORGAN, 12, 2, 2, 8, 44, 0, 4
glass:  instrument REED, 24, 7, 8, 9, 48, 0x17, 7

        .align  2
the_tune: .long 11
        .long   bells, tune_bells, strings, high_1, strings, high_2, low, tune_low, glass, tune_glass, 0
        .macro  broken a, b, c, d
        .byte   \a, 2, \b, 2, \c, 2, \d, 2, \c, 2, \b, 2, \d, 2, \c, 2
        .endm
tune_bells:
        broken  62, 69, 74, 77
        broken  62, 69, 74, 77
        broken  58, 65, 74, 77
        broken  60, 67, 72, 76
        broken  57, 65, 69, 72
        broken  55, 62, 70, 74
        broken  57, 64, 69, 73
        broken  57, 64, 67, 73
        .byte   LOOP
high_1: .byte   77, 32, 74, 16, 76, 16, 72, 16, 74, 16, 73, 32, LOOP
high_2: .byte   69, 32, 65, 16, 67, 16, 65, 16, 70, 16, 64, 32, LOOP
tune_low: .byte 38, 14, 0, 2, 38, 10, 45, 6, 34, 16, 36, 16, 41, 16, 43, 16, 45, 16, 33, 16, LOOP
tune_glass:
        .byte   0, 64, 0, 64
        .byte   0, 4, 86, 12, 84, 8, 81, 8,  82, 8, 81, 4, 77, 4, 79, 16
        .byte   0, 4, 81, 8, 84, 4, 86, 12, 82, 4,  81, 24, 0, 8
        .byte   LOOP

        .bss
        .align  4
job:    .space  16                      ! which set, and whether it's still at it
which:  .space  4
heading: .space 4
turning: .space 4
distance: .space 4
height: .space  4
idle:   .space  4
silent: .space  4
floor_next: .space 48
floor_now: .space 16
        .align  4
depths: .space  224*4*2
depths_now: .space 224*4
things: .space  THINGS*64*2
corners: .space CORNERS*8*2
buckets: .space 256*4
sorted: .space  800*24
world_shape: .space 32 + 140*12 + 126*10
        .align  2
moon_shape: .space 32 + 48*12 + 40*10
        .align  2
ring_shape: .space 32 + 96*12 + 64*10
        .text
