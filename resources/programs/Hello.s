! Hello, Saturn: stars, two rows of dunes and letters on VDP2's four layers, and on
! VDP1 a ship to fly and balls that bounce, each with a note of its own.
!
! The D-pad flies the ship, and A drops a ball from it. Start's for the music.

        .include "lib/machine.s"
        .include "lib/stars.s"

        .equ    BALLS, 12
        .equ    GROUND, 84<<16              ! how far below the middle of the screen
        .equ    BALL, 0x10000               ! in VDP1's memory: a picture for each colour
        .equ    SHADES, 0xF000              ! and what lights the ship

main:   call    draw_stars
        mov.l   =far_dunes,r4
        call    draw_dunes
        mov.l   =near_dunes,r4
        call    draw_dunes
        call    draw_balls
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
        mov     #40,r3
3:      mov.l   @r2+,r0
        mov.l   r0,@r1
        dt      r3
        bf/s    3b
        add     #4,r1
        mov.l   =VDP2_VRAM+0x18000,r1   ! the sky, a colour for each line
        mov.l   =sky,r2
        mov.l   =224,r3
4:      mov.w   @r2+,r0
        mov.w   r0,@r1
        dt      r3
        bf/s    4b
        add     #2,r1
        mov.l   =SHADES+0x25C00000,r1
        mov.l   =lights,r2
        mov     #8,r3
5:      mov.l   @r2+,r0
        mov.l   r0,@r1
        dt      r3
        bf/s    5b
        add     #4,r1

        mov.l   =hello,r4
        call    say
        mov.l   =how,r4
        call    say
        ! The balls, here and there.
        mov.l   =balls,r8
        mov     #BALLS,r9
6:      call    random
        mov     r0,r10
        call    random
        mov     #-80,r1
        shll16  r1
        mov.l   =0x7F,r2
        and     r2,r0
        shll16  r0
        add     r1,r0
        mov     r0,r5
        mov.l   =0xFF,r1
        and     r10,r1
        add     #-128,r1
        shll16  r1
        mov     r1,r4
        call    launch
        dt      r9
        bf      6b
        poke_long ship_y, -40<<16
        mov.l   =the_tune,r4
        call    tune
        poke_long each_picture, move_layers
        poke    TVMD, 0x8000

again:  call    new_list
        call    fly
        call    bounce
        call    draw_ship
        call    next
        bra     again
        nop
        .pool

! ---------------------------------------------------------------- What's behind

! A row of dunes, 512 dots round and 80 deep, by what's at r4: its first cell, where its
! page is, which row of cells it begins at, its colours, and the waves it's made of.
draw_dunes:
        push    pr, r8, r9, r10, r11, r12, r13, r14
        mov     r4,r14
        ! The page: the cells one after another, and the last of them all the way down.
        mov.l   @r14,r8
        mov.l   @(4,r14),r9
        mov.l   =640,r3
1:      mov.w   r8,@r9
        add     #1,r8
        dt      r3
        bf/s    1b
        add     #2,r9
        add     #-1,r8
        mov.l   =640,r3
2:      mov.w   r8,@r9
        dt      r3
        bf/s    2b
        add     #2,r9
        ! Each column, from its top down.
        mov     #0,r8
column: mov     #0,r9                   ! how high it is there
        mov     r14,r13
        add     #12,r13
        mov     #3,r12
3:      mov.w   @r13+,r1                ! so many times round, starting there, and so big
        mov.w   @r13+,r2
        mov.w   @r13+,r11
        muls.w  r8,r1
        sts     macl,r4
        shll    r4
        add     r2,r4
        call    sine
        muls.w  r0,r11
        sts     macl,r0
        dt      r12
        bf/s    3b
        add     r0,r9
        shlr16  r9
        exts.w  r9,r9
        mov.w   @r13+,r0
        add     r0,r9                   ! (how far down it starts)
        mov     #0,r10                  ! how far down it is
        mov     r8,r12                  ! the byte with this dot in
        shlr2   r12
        shlr    r12
        shll2   r12
        shll2   r12
        shll    r12
        mov     r8,r0
        and     #7,r0
        shlr    r0
        add     r0,r12
        mov.l   @(8,r14),r0
        add     r0,r12
4:      cmp/ge  r9,r10
        bf      7f
        mov     r10,r1                  ! the crest's bright, and it's darker further down
        sub     r9,r1
        mov.l   =bands,r2
        mov     r1,r0
        mov.b   @(r0,r2),r1
        mov     r8,r0
        tst     #1,r0
        bf      5f
        shll2   r1
        shll2   r1
5:      mov.b   @r12,r0
        or      r1,r0
        mov.b   r0,@r12
7:      add     #4,r12
        add     #1,r10
        mov     r10,r0
        tst     #7,r0
        bf      8f
        mov.l   =64*32-32,r0
        add     r0,r12
8:      mov     #80,r0
        cmp/eq  r0,r10
        bf      4b
        add     #1,r8
        mov.l   =512,r0
        cmp/eq  r0,r8
        bt      9f
        mov.l   =column,r0
        jmp     @r0
        nop
9:      pop     r14, r13, r12, r11, r10, r9, r8, pr
        rts
        nop
        .pool
        .align  2
far_dunes: .long 128 | 0x1000, 0x25E12000+14*128, VDP2_VRAM+128*32
        .word   3, 100, 44, 5, 500, 22, 14, 0, 7, 24
near_dunes: .long 768 | 0x2000, 0x25E10000+18*128, VDP2_VRAM+768*32
        .word   2, 400, 60, 7, 0, 22, 19, 77, 6, 24
bands:  .byte   1, 2, 3, 3, 4, 4, 5, 4, 5, 5, 6, 5, 6, 6, 6, 7, 6, 7, 7, 7
        .fill   76, 1, 7
        .align  2

! Balls, lit from above: 24 dots across, in four colours.
draw_balls:
        push    pr, r8, r9, r10, r11, r12
        mov.l   =VDP1_VRAM+BALL,r8
        mov     #0,r12
1:      mov     #-12,r9                 ! down
2:      mov     #-12,r10                ! across
3:      mov     r9,r1
        muls.w  r1,r1
        sts     macl,r2
        muls.w  r10,r10
        sts     macl,r1
        add     r1,r2
        mov     #0,r0
        mov.l   =140,r1
        cmp/gt  r1,r2
        bt      5f
        mov     r10,r1                  ! how far from where it's brightest
        add     #4,r1
        muls.w  r1,r1
        sts     macl,r2
        mov     r9,r1
        add     #5,r1
        muls.w  r1,r1
        sts     macl,r1
        add     r1,r2
        mov     r2,r1
        shlr2   r1
        shlr    r1
        shlr    r1
        mov     #31,r0
        cmp/hi  r0,r1
        bf      4f
        mov     r0,r1
4:      mov     r12,r0
        shll2   r0
        shll2   r0
        shll2   r0
        shll    r1
        add     r1,r0
        mov.l   =ball_colours,r1
        mov.w   @(r0,r1),r0
5:      mov.w   r0,@r8
        add     #2,r8
        add     #1,r10
        mov     #12,r0
        cmp/eq  r0,r10
        bf      3b
        add     #1,r9
        cmp/eq  r0,r9
        bf      2b
        add     #1,r12
        mov     #4,r0
        cmp/eq  r0,r12
        bf      1b
        pop     r12, r11, r10, r9, r8, pr
        rts
        nop
        .pool
ball_colours:
        .tabw   32, 0x8000 | (31 - i*2/3) | (27 - i*27/32) << 5 | (18 - i*18/32) << 10
        .tabw   32, 0x8000 | (31 - i*2/3) | (18 - i*17/32) << 5 | (18 - i*12/32) << 10
        .tabw   32, 0x8000 | (20 - i*18/32) | (31 - i*2/3) << 5 | (24 - i*17/32) << 10
        .tabw   32, 0x8000 | (20 - i*15/32) | (24 - i*23/32) << 5 | (31 - i*2/3) << 10

! ---------------------------------------------------------------- What moves

! While nothing's being shown: the layers go by, each at its own speed, and it all comes up out of the dark.
move_layers:
        load    pictures, r2
        mov     r2,r0
        shlr2   r0
        mov.l   =SCXN2,r1
        shlr    r0
        mov.w   r0,@r1
        load    ship_x, r3              ! (and with the ship)
        shlr16  r3
        exts.w  r3,r3
        mov     r2,r0
        shlr    r0
        mov     r3,r4
        shar    r4
        shar    r4
        add     r4,r0
        mov.l   =SCXIN1,r1
        mov.w   r0,@r1
        mov     r2,r0
        shar    r3
        add     r3,r0
        mov.l   =SCXIN0,r1
        mov.w   r0,@r1
        shll2   r2
        mov.l   =-256,r0
        add     r2,r0
        cmp/pl  r0
        bf      1f
        mov     #0,r0
1:      mov.l   =0x1FF,r2
        and     r2,r0
        mov.l   =COAR,r1
        mov.w   r0,@r1
        mov.w   r0,@(2,r1)
        rts
        mov.w   r0,@(4,r1)
        .pool

fly:    push    pr, r8, r9
        mov.l   =held,r8
        mov.l   @r8,r9
        mov     #0,r4
        mov     #0,r5
        mov.l   =RIGHT,r0
        tst     r0,r9
        bt      1f
        add     #1,r4
1:      mov.l   =LEFT,r0
        tst     r0,r9
        bt      2f
        add     #-1,r4
2:      mov.l   =DOWN,r0
        tst     r0,r9
        bt      3f
        add     #1,r5
3:      mov.l   =UP,r0
        tst     r0,r9
        bt      4f
        add     #-1,r5
4:      mov     r4,r0
        shll2   r0
        shll2   r0
        mov.l   r0,@-r15
        shll8   r4
        shll8   r4
        shll    r4
        shll8   r5
        shll8   r5
        shll    r5
        mov.l   =ship_x,r1
        mov.l   @r1,r0
        add     r4,r0
        mov.l   =148<<16,r2
        cmp/gt  r2,r0
        bt      5f
        neg     r2,r3
        cmp/ge  r3,r0
        bf      5f
        mov.l   r0,@r1
5:      mov.l   @(4,r1),r0
        add     r5,r0
        mov.l   =-100<<16,r2
        cmp/ge  r2,r0
        bf      6f
        mov.l   =70<<16,r2
        cmp/gt  r2,r0
        bt      6f
        mov.l   r0,@(4,r1)
6:      mov.l   @r15+,r0                ! it leans the way it's going
        mov.l   @(8,r1),r2
        sub     r2,r0
        shar    r0
        shar    r0
        add     r2,r0
        mov.l   r0,@(8,r1)
        mov     #0,r4
        call    pressed_on
        mov     r0,r9
        mov.l   =BUTTON_A,r0
        tst     r0,r9
        bt      7f
        mov.l   =ship_x,r1
        mov.l   @r1,r4
        mov.l   @(4,r1),r5
        call    launch
7:      mov.l   =START,r0
        tst     r0,r9
        bt      9f
        load    silent, r0
        xor     #1,r0
        mov.l   r0,@r1
        tst     r0,r0
        bt      8f
        call    hush
        bra     9f
        nop
8:      mov.l   =the_tune,r4
        call    tune
9:      pop     r9, r8, pr
        rts
        nop
        .pool

! A ball, from r4 across and r5 down: the one that's been there longest.
launch: push    pr, r8
        load    latest, r0
        add     #1,r0
        mov     #BALLS,r2
        cmp/hs  r2,r0
        bf      1f
        mov     #0,r0
1:      mov.l   r0,@r1
        shll2   r0
        shll2   r0
        mov.l   =balls,r8
        add     r0,r8
        mov.l   r4,@r8
        mov.l   r5,@(4,r8)
        mov     #0,r0
        mov.l   r0,@(12,r8)
        call    random
        shll2   r0
        mov.l   =-0x20000,r1
        add     r1,r0
        mov.l   r0,@(8,r8)
        pop     r8, pr
        rts
        nop

! Every ball falls a little faster, and comes back up as fast as it hit the ground.
bounce: push    pr, r8, r9, r10
        mov.l   =balls,r8
        mov     #0,r9
next_ball:
        mov.l   @(12,r8),r1
        mov.l   =0x1E00,r0
        add     r0,r1
        mov.l   @(4,r8),r2
        add     r1,r2
        mov.l   =GROUND,r0
        cmp/ge  r0,r2
        bf      2f
        mov     r0,r2
        neg     r1,r1
        mov.l   r1,@(12,r8)
        mov.l   r2,@(4,r8)
        mov     r9,r4                   ! with its own note
        shll2   r4
        mov.l   =plings,r0
        add     r0,r4
        mov.l   =bell,r5
        call    effect
        bra     3f
        nop
2:      mov.l   r1,@(12,r8)
        mov.l   r2,@(4,r8)
3:      mov.l   @r8,r1
        mov.l   @(8,r8),r2
        add     r2,r1
        mov.l   =150<<16,r0
        cmp/gt  r0,r1
        bt      4f
        neg     r0,r0
        cmp/ge  r0,r1
        bt      5f
4:      neg     r2,r2
        mov.l   r2,@(8,r8)
        add     r2,r1
5:      mov.l   r1,@r8
        ! Its shadow, which is smaller the higher it is; then itself.
        mov.l   =shadow,r4
        call    add_command
        mov     r0,r10
        mov.l   @(4,r8),r2
        shlr16  r2
        exts.w  r2,r2
        add     #100,r2
        shlr2   r2
        shlr2   r2
        add     #2,r2                   ! half as wide as this
        mov.w   @r8,r3
        mov     r3,r0
        sub     r2,r0
        mov.w   r0,@(12,r10)
        mov     r3,r0
        mov.w   r0,@(16,r10)
        add     r2,r0
        mov.w   r0,@(20,r10)
        mov     r3,r0
        mov.w   r0,@(24,r10)
        mov.l   =ball,r4
        call    add_command
        mov     r0,r10
        mov     r9,r0
        and     #3,r0
        mov.l   =24*24*2/8,r1
        mulu.w  r0,r1
        sts     macl,r1
        mov.w   @(8,r10),r0
        add     r1,r0
        mov.w   r0,@(8,r10)
        mov.w   @r8,r0
        add     #-12,r0
        mov.w   r0,@(12,r10)
        mov.w   @(4,r8),r0
        add     #-12,r0
        mov.w   r0,@(14,r10)
        add     #16,r8
        add     #1,r9
        mov     #BALLS,r0
        cmp/eq  r0,r9
        bt      6f
        mov.l   =next_ball,r0
        jmp     @r0
        nop
6:      pop     r10, r9, r8, pr
        rts
        nop
        .pool

! The ship: six flat pieces, lit from corner to corner.
draw_ship:
        push    pr, r8, r9, r10, r11, r12
        load    pictures, r4            ! (it's never quite still)
        shll2   r4
        shll2   r4
        call    sine
        shlr8   r0
        exts.w  r0,r0
        shlr2   r0
        shlr2   r0
        exts.b  r0,r0
        mov.l   =ship_x,r1
        mov.w   @r1,r8
        mov.w   @(4,r1),r0
        mov     r0,r9
        load    ship_lean, r10
        mov.l   =ship,r11
        mov     #6,r12
1:      mov.l   =plate,r4
        call    add_command
        mov     r0,r5
        mov.w   @r11+,r0                ! its colour, and how it's lit
        mov.w   r0,@(6,r5)
        mov.w   @r11+,r0
        mov.w   r0,@(28,r5)
        add     #12,r5
        mov     #4,r6
2:      mov.w   @r11+,r2
        mov.w   @r11+,r3
        muls.w  r2,r10                  ! one side goes down as the other comes up
        sts     macl,r1
        shar    r1
        shar    r1
        shar    r1
        shar    r1
        shar    r1
        add     r1,r3
        add     r8,r2
        add     r9,r3
        mov.w   r2,@r5
        add     #2,r5
        mov.w   r3,@r5
        dt      r6
        bf/s    2b
        add     #2,r5
        dt      r12
        bf      1b
        ! Its flame.
        mov.l   =flame,r4
        call    add_command
        mov     r0,r5
        load    pictures, r0
        and     #3,r0
        shll2   r0
        add     #12,r0
        mov     r0,r3
        add     r9,r3
        mov     r8,r0
        add     #-5,r0
        mov.w   r0,@(12,r5)
        add     #10,r0
        mov.w   r0,@(16,r5)
        add     #-5,r0
        mov.w   r0,@(20,r5)
        mov.w   r0,@(24,r5)
        mov     r9,r0
        add     #6,r0
        mov.w   r0,@(14,r5)
        mov.w   r0,@(18,r5)
        mov     r3,r0
        mov.w   r0,@(22,r5)
        mov.w   r0,@(26,r5)
        pop     r12, r11, r10, r9, r8, pr
        rts
        nop
        .pool

        .align  4
ball:   .word   0, 0, 0x00A8, 0, BALL/8, 3<<8 | 24, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
shadow: .word   4, 0, 0x01C0, 0x8C63, 0, 0, 0, 88, 0, 85, 0, 88, 0, 91, 0, 0
plate:  .word   4, 0, 0x00C4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
flame:  .word   4, 0, 0x00C4, 0xC5FF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, SHADES/8+3, 0
        .macro  piece colour, light, x0, y0, x1, y1, x2, y2, x3, y3
        .word   \colour, SHADES/8+\light, \x0, \y0, \x1, \y1, \x2, \y2, \x3, \y3
        .endm
ship:   piece   0xC210, 0, -30, 8, -8, -4, -6, 4, -28, 10       ! wings
        piece   0xC210, 1, 30, 8, 8, -4, 6, 4, 28, 10
        piece   0xC20C, 0, -10, 6, 0, -20, 0, 8, -6, 10         ! hull
        piece   0xC20C, 1, 10, 6, 0, -20, 0, 8, 6, 10
        piece   0xF1C6, 0, -4, -2, 0, -12, 0, 2, -3, 3          ! the glass
        piece   0xF1C6, 1, 4, -2, 0, -12, 0, 2, 3, 3
! How each corner's lit: 0x4210 is as it is.
lights: .word   0x4210, 0x6318, 0x4E73, 0x35AD
        .word   0x294A, 0x4631, 0x35AD, 0x1CE7
        .word   0x4210, 0x4210, 0x4210, 0x4210
        .word   0x43FF, 0x43FF, 0x0010, 0x0010

! VDP2's registers, and what goes in each.
screen: .word   0x0E, 0x1300                    ! 2,048 colours; and its memory's in four
        .word   0x10, 0x4567, 0x12, 0x0123, 0x14, 0xFFFF, 0x16, 0xFFFF
        .word   0x18, 0xFFFF, 0x1A, 0xFFFF, 0x1C, 0xFFFF, 0x1E, 0xFFFF
        .word   0x20, 0x000F
        .word   0x30, 0xC000, 0x32, 0xC000, 0x34, 0x8000
        .word   0x40, 0x0808, 0x42, 0x0808, 0x44, 0x0909, 0x46, 0x0909, 0x48, 0x0A0A, 0x4A, 0x0A0A
        .word   0x78, 1, 0x7C, 1, 0x88, 1, 0x8C, 1
        .word   0xAC, 0x8000, 0xAE, 0xC000
        .word   0xE0, 0x0020
        .word   0xF0, 0x0505, 0xF2, 0x0505, 0xF4, 0x0505, 0xF6, 0x0505
        .word   0xF8, 0x0204, 0xFA, 0x0701
        .word   0x110, 0x007F
        .word   0, 0
colours: .rgb   0, 0xF8F0E0, 0x302040, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xD07080, 0xA85070, 0x904468, 0x783C60, 0x683458, 0x582C50, 0x482448, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xF8B070, 0xD08050, 0xB06840, 0x985838, 0x804830, 0x683828, 0x502820, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xFFFFFF, 0xB0C0F0, 0x6878B8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xFFD060, 0x402020, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
sky:    .tabw   224, 0x8000 | (2 + i*i/1900) | (1 + i*i/4200) << 5 | (6 + i/13) << 10

hello:  message 4, 4, 13, "HELLO, SATURN!"
how:    message 0, 25, 4, "D-PAD: FLY   A: BALL   START: MUSIC"

! ---------------------------------------------------------------- What it plays

bell:   instrument SOFT, 31, 10, 6, 12, 22, 0x04, 5, 9, 2
lead:   instrument REED, 20, 4, 3, 10, 44, 0x16, 5
pad_sound: instrument ORGAN, 10, 0, 0, 9, 62, 0x06, 4
bass:   instrument BRASS, 28, 8, 4, 14, 34, 0, 2, 7, 0
hat:    noise   31, 18, 31, 20, 52, 0x05

! Each ball's: on a scale without a wrong note in it.
plings: .irp    n, 84, 79, 72, 91, 76, 88, 67, 96, 74, 81, 69, 86
        .byte   \n, 20, STOP, 0
        .endr

        .align  2
the_tune: .long 9
        .long   lead, tune_top, pad_sound, chords_1, pad_sound, chords_2, bass, tune_bass, hat, tune_hat, 0
tune_top:
        .byte   0, 32
        .byte   76, 3, 79, 3, 84, 6, 83, 2, 79, 2, 81, 12, 0, 4,  76, 3, 79, 3, 81, 6, 79, 2, 76, 2, 74, 12, 0, 4
        .byte   72, 3, 76, 3, 81, 6, 79, 2, 76, 2, 77, 12, 0, 4,  74, 4, 77, 4, 79, 4, 83, 4, 84, 14, 0, 2
        .byte   88, 6, 86, 2, 84, 4, 79, 4, 81, 10, 0, 6,  84, 6, 83, 2, 81, 4, 76, 4, 79, 10, 0, 6
        .byte   77, 4, 81, 4, 84, 6, 81, 2, 79, 4, 76, 4, 72, 8,  74, 4, 76, 4, 77, 4, 71, 4, 72, 16
        .byte   LOOP
chords_1: .byte 64, 16, 64, 16,  64, 16, 65, 16, 64, 16, 62, 16,  60, 16, 60, 16, 62, 16, 64, 16
        .byte   64, 16, 65, 16, 64, 16, 64, 16,  65, 16, 64, 16, 65, 16, 64, 16, LOOP
chords_2: .byte 67, 16, 67, 16,  67, 16, 69, 16, 72, 16, 71, 16,  69, 16, 69, 16, 71, 16, 67, 16
        .byte   67, 16, 69, 16, 69, 16, 72, 16,  69, 16, 67, 16, 71, 16, 67, 16, LOOP
        .macro  walk root:vararg
        .irp    n, \root
        .byte   \n, 3, \n, 3, \n+12, 2, \n, 4, \n+7, 4
        .endr
        .endm
tune_bass: walk 36, 36
        walk    36, 41, 45, 43
        walk    45, 41, 43, 36
        walk    36, 41, 45, 36
        walk    41, 36, 43, 36
        .byte   LOOP
tune_hat: .byte 90, 2, 0, 2, 90, 1, 90, 1, 0, 2, LOOP

        .bss
        .align  2
ship_x: .space  4
ship_y: .space  4
ship_lean: .space 4
latest: .space  4
silent: .space  4
balls:  .space  BALLS*16                ! where each is, across and down, and how fast it's going
        .text
