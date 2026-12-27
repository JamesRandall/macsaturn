! Ringbreak: a game of bat and ball that goes round and round.
!
! Three rings of bricks turn about a little world, each its own way. The bat goes round
! the outside, and the ball mustn't get past it. Break every brick for the next level,
! which is faster, and from the second on some take two goes.
!
! Left and right move the bat (or the 3D pad's stick), and A lets go of the ball. A second
! player can have a bat too: they press Start. Left alone, it plays by itself.

        .include "lib/machine.s"
        .include "lib/stars.s"

        .equ    BAT, 94                     ! how far out they go
        .equ    BAT_HALF, 38                ! half its length, of 1024 round
        .equ    EDGE, 106
        .equ    CORE, 14
        .equ    BRICKS, 36                  ! 8, 12 and 16
        .equ    BITS, 16
        .equ    WAITING, 0                  ! what's going on: on the title screen it plays itself
        .equ    HELD, 1                     ! the ball's on the bat
        .equ    PLAYING, 2
        .equ    OVER, 3

main:   call    draw_stars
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
        mov     #48,r3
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
        mov.l   =0x25C10000,r1          ! how things are lit: it never changes
        mov.l   =lights,r2
        mov     #10,r3
5:      mov.l   @r2+,r0
        mov.l   r0,@r1
        dt      r3
        bf/s    5b
        add     #4,r1
        poke_long each_picture, go_by
        poke_long high, 1000
        call    title
        poke    TVMD, 0x8000

again:  call    new_list
        load    state, r0
        shll2   r0
        mov.l   =states,r1
        mov.l   @(r0,r1),r0
        jsr     @r0
        nop
        call    turn_rings
        call    move_bits
        call    draw_edge
        call    draw_rings
        call    draw_bats
        call    draw_ball
        call    draw_bits
        call    next
        bra     again
        nop
        .align  2
states: .long   waiting, holding, moving, over
        .pool

! While nothing's being shown.
go_by:  load    pictures, r0
        shlr2   r0
        mov.l   =SCXN2,r1
        mov.w   r0,@r1
        shlr    r0
        rts
        mov.w   r0,@(2,r1)
        .pool

! ---------------------------------------------------------------- What's going on

title:  push    pr
        poke_long state, WAITING
        poke_long level, 1
        poke_long lives, 3
        poke_long bats, 1
        call    fill
        call    let_go
        mov.l   =name_line,r4
        call    say
        mov.l   =start_line,r4
        call    say
        call    scores
        mov.l   =the_tune,r4
        call    tune
        pop     pr
        rts
        nop

! The title screen: the bat goes to the ball by itself.
waiting:
        push    pr, r8
        load    ball_angle, r2
        load    pictures, r0            ! (not always dead on)
        shlr2   r0
        and     #31,r0
        add     #-16,r0
        add     r0,r2
        load    bat_angles, r3
        shlr8   r3
        sub     r3,r2
        mov.l   =1023,r0
        and     r0,r2
        mov.l   =512,r0
        cmp/ge  r0,r2
        bf      1f
        mov.l   =-1024,r0
        add     r0,r2
1:      shll8   r2
        shar    r2
        shar    r2
        mov.l   =0x780,r0
        cmp/gt  r0,r2
        bf      2f
        mov     r0,r2
2:      neg     r0,r0
        cmp/ge  r0,r2
        bt      3f
        mov     r0,r2
3:      load    bat_angles, r0
        add     r2,r0
        mov.l   r0,@r1
        call    move_ball
        load    lives, r0               ! (it's no matter if it misses)
        mov     #3,r0
        mov.l   r0,@r1
        mov     #0,r4
        call    pressed_on
        mov.l   =START|BUTTON_A,r1
        tst     r1,r0
        bt      4f
        ! Off we go.
        call    hush
        mov     #0,r0
        store   r0, score
        store   r0, ring_turns
        mov     #3,r0
        store   r0, lives
        mov     #1,r0
        store   r0, level
        call    fill
        call    hold
        mov.l   =(9*64+8)*2,r4
        mov     #24,r5
        call    blank
        mov.l   =(20*64+5)*2,r4
        mov     #30,r5
        call    blank
        call    scores
        mov.l   =ready_tune,r4
        mov.l   =chime,r5
        call    effect
        mov.l   =the_tune,r4
        call    tune
4:      pop     r8, pr
        rts
        nop
        .pool

! The ball's back on the bat.
hold:   mov     #HELD,r0
        store   r0, state
        mov.l   =200,r0
        store   r0, clock
        rts
        nop

holding:
        push    pr
        call    move_bats
        load    bat_angles, r4
        shlr8   r4
        store   r4, ball_angle
        mov.l   =(BAT-7)<<8,r5
        call    around
        mov.l   =ball_x,r1
        mov.l   r0,@r1
        mov.l   r2,@(4,r1)
        mov     #0,r4
        call    pressed_on
        mov.l   =BUTTON_A|BUTTON_B|BUTTON_C,r1
        tst     r1,r0
        bf      1f
        load    clock, r0
        add     #-1,r0
        mov.l   r0,@r1
        tst     r0,r0
        bf      2f
1:      call    let_go
        mov     #PLAYING,r0
        store   r0, state
        mov.l   =bat_notes,r4
        mov.l   =knock,r5
        call    effect
2:      pop     pr
        rts
        nop
        .pool

moving: push    pr
        call    move_bats
        call    move_ball
        pop     pr
        rts
        nop

over:   push    pr
        load    clock, r0
        add     #-1,r0
        mov.l   r0,@r1
        tst     r0,r0
        bt      1f
        mov     #0,r4
        call    pressed_on
        mov.l   =START,r1
        tst     r1,r0
        bt      2f
1:      mov.l   =(9*64+8)*2,r4
        mov     #24,r5
        call    blank
        call    title
2:      pop     pr
        rts
        nop
        .pool

! The ball leaves the bat, inwards and a little to one side.
let_go: push    pr
        load    bat_angles, r4
        shlr8   r4
        store   r4, ball_angle
        mov.l   =(BAT-7)<<8,r5
        call    around
        mov.l   =ball_x,r1
        mov.l   r0,@r1
        mov.l   r2,@(4,r1)
        load    ball_angle, r4
        mov.l   =512+45,r0
        add     r0,r4
        call    send
        pop     pr
        rts
        nop
! The ball goes the way r4 says, as fast as the level has it.
send:   push    pr
        load    level, r5
        mov     #8,r0
        cmp/hi  r0,r5
        bf      1f
        mov     r0,r5
1:      mov     #40,r0
        mul.l   r0,r5
        sts     macl,r5
        mov.l   =340,r0
        add     r0,r5                   ! in 256ths of a dot
        call    around
        mov.l   =ball_vx,r1
        mov.l   r0,@r1
        mov.l   r2,@(4,r1)
        pop     pr
        rts
        nop
        .pool

! ---------------------------------------------------------------- The ball

move_ball:
        push    pr, r8, r9, r10, r11, r12, r13
        mov.l   =ball_x,r8
        load    ball_radius, r13        ! how far out it was
        mov.l   @r8,r4
        mov.l   @(8,r8),r0
        add     r0,r4
        mov.l   r4,@r8
        mov.l   @(4,r8),r5
        mov.l   @(12,r8),r0
        add     r0,r5
        mov.l   r5,@(4,r8)
        call    polar
        mov     r0,r9                   ! which way, and how far out: r9 and r10
        mov     r2,r10
        store   r9, ball_angle
        store   r10, ball_radius
        ! The little world in the middle.
        mov.l   =(CORE+3)<<8,r0
        cmp/ge  r0,r10
        bt      1f
        mov     r9,r4
        call    outwards
        cmp/pz  r0
        bt      1f
        call    random                  ! (not straight back out)
        mov.l   =127,r4
        and     r0,r4
        add     #-64,r4
        add     r9,r4
        call    send
        mov.l   =core_notes,r4
        mov.l   =chime,r5
        call    effect
        mov     #5,r4
        call    gain
        bra     ball_done
        nop
        .pool
1:      ! The bats, on its way out.
        mov.l   =(BAT-6)<<8,r0
        cmp/ge  r0,r10
        bf      no_bat
        mov.l   =(BAT+2)<<8,r0
        cmp/gt  r0,r10
        bt      past
        mov     r9,r4
        call    outwards
        cmp/pl  r0
        bf      no_bat
        load    bats, r11
        mov.l   =bat_angles,r12
2:      mov.l   @r12+,r0
        shlr8   r0
        mov     r9,r2
        sub     r0,r2
        mov.l   =1023,r0
        and     r0,r2
        mov.l   =512,r0
        cmp/ge  r0,r2
        bf      3f
        mov.l   =-1024,r0
        add     r0,r2
3:      mov     r2,r0                   ! from the middle of the bat
        cmp/pz  r0
        bt      4f
        neg     r0,r0
4:      mov     #BAT_HALF+6,r1
        cmp/gt  r1,r0
        bt      5f
        ! Back in: the further along the bat, the more to the side.
        mov     r9,r4
        mov     r2,r0
        shll2   r0
        add     r2,r0
        neg     r0,r0
        mov.l   =512,r1
        add     r1,r4
        add     r0,r4
        call    send
        mov.l   =bat_notes,r4
        mov.l   =knock,r5
        call    effect
        bra     ball_done
        nop
5:      dt      r11
        bf      2b
no_bat: bra     bricks_now
        nop
past:   mov.l   =(EDGE+6)<<8,r0
        cmp/gt  r0,r10
        bt      6f
        bra     ball_done
        nop
6:      ! It's gone.
        mov     #12,r4
        mov.l   =0x909F,r5
        call    burst
        mov.l   =lost_notes,r4
        mov.l   =knock,r5
        call    effect
        load    lives, r0
        add     #-1,r0
        mov.l   r0,@r1
        load    state, r0
        tst     r0,r0
        bf      7f
        call    let_go
        bra     ball_done
        nop
7:      call    scores
        load    lives, r0
        tst     r0,r0
        bt      8f
        call    hold
        bra     ball_done
        nop
8:      mov     #OVER,r0
        store   r0, state
        mov.l   =300,r0
        store   r0, clock
        mov.l   =over_line,r4
        call    say
        call    hush
        load    score, r2
        load    high, r0
        cmp/gt  r0,r2
        bf      9f
        mov.l   r2,@r1
9:      bra     ball_done
        nop
        .pool

bricks_now:
        mov.l   =rings,r11
        mov.l   =ring_turns,r12
        mov     #3,r7
1:      mov.l   @r11,r0                 ! from here
        mov.l   =3<<8,r1
        mov     r0,r2
        sub     r1,r2
        cmp/ge  r2,r10
        bf      2f
        mov.l   @(4,r11),r0             ! to there?
        mov     r0,r2
        add     r1,r2
        cmp/gt  r2,r10
        bt      2f
        mov.l   @r12,r0
        shlr8   r0
        mov     r9,r2
        sub     r0,r2
        mov.l   =1023,r0
        and     r0,r2
        mov.l   @(8,r11),r0             ! which brick's there?
        mul.l   r0,r2
        sts     macl,r2
        shlr8   r2
        shlr2   r2
        mov.l   @(12,r11),r0
        add     r2,r0
        mov.l   =bricks,r2
        add     r0,r2
        mov.b   @r2,r0
        tst     r0,r0
        bf      hit
2:      add     #24,r11
        add     #4,r12
        dt      r7
        bf      1b
        bra     ball_done
        nop
hit:    add     #-1,r0
        mov.b   r0,@r2
        mov     r0,r12
        ! Did it come at it from inside or outside, or along the ring?
        mov.l   @r11,r0
        mov.l   =3<<8,r1
        mov     r0,r2
        sub     r1,r2
        cmp/gt  r13,r2
        bt      3f
        mov.l   @(4,r11),r0
        add     r1,r0
        cmp/gt  r0,r13
        bt      3f
        mov     r9,r4                   ! along
        mov.l   =256,r0
        bra     4f
        add     r0,r4
3:      mov     r9,r4
4:      call    reflect
        ! It's worth more nearer the middle.
        mov.l   @(16,r11),r4
        call    gain
        mov     #6,r4
        mov.l   @(20,r11),r5
        call    burst
        mov.l   =rings,r0
        mov     r11,r4
        sub     r0,r4
        shlr2   r4                      ! (24 to each ring, and four to each of these)
        mov     #43,r0
        mul.l   r0,r4
        sts     macl,r4
        shlr8   r4
        shll2   r4
        mov.l   =brick_notes,r0
        add     r0,r4
        mov.l   =chime,r5
        call    effect
        tst     r12,r12
        bf      ball_done
        load    left, r0
        add     #-1,r0
        mov.l   r0,@r1
        tst     r0,r0
        bf      ball_done
        ! That was the last: another level.
        call    fill
        load    state, r0
        tst     r0,r0
        bt      ball_done
        load    level, r0
        add     #1,r0
        mov.l   r0,@r1
        call    fill
        call    scores
        call    hold
        mov.l   =level_notes,r4
        mov.l   =chime,r5
        call    effect
ball_done:
        pop     r13, r12, r11, r10, r9, r8, pr
        rts
        nop
        .pool

! How fast it's going out from the middle, if that's r4's way.
outwards:
        push    pr, r8, r9
        mov     r4,r8
        call    cosine
        mov     r0,r9
        mov     r8,r4
        call    sine
        mov.l   =ball_vx,r1
        mov.l   @r1,r2
        muls.w  r2,r9
        sts     macl,r3
        mov.l   @(4,r1),r2
        muls.w  r2,r0
        sts     macl,r0
        pop     r9, r8, pr
        rts
        add     r3,r0
! Turns back whatever of its speed is along r4's way.
reflect:
        push    pr, r8, r9, r10
        mov     r4,r8
        call    cosine
        mov     r0,r9
        mov     r8,r4
        call    sine
        mov     r0,r10
        mov.l   =ball_vx,r1
        mov.l   @r1,r2
        muls.w  r2,r9
        sts     macl,r3
        mov.l   @(4,r1),r2
        muls.w  r2,r10
        sts     macl,r0
        add     r0,r3
        shll2   r3
        shlr16  r3
        exts.w  r3,r3
        shll    r3                      ! twice it
        muls.w  r3,r9
        sts     macl,r0
        shll2   r0
        shlr16  r0
        exts.w  r0,r0
        mov.l   @r1,r2
        sub     r0,r2
        mov.l   r2,@r1
        muls.w  r3,r10
        sts     macl,r0
        shll2   r0
        shlr16  r0
        exts.w  r0,r0
        mov.l   @(4,r1),r2
        sub     r0,r2
        mov.l   r2,@(4,r1)
        pop     r10, r9, r8, pr
        rts
        nop
        .pool

! r5 out from the middle, r4 of the way round: across in r0 and down in r2, with as many bits after the point as r5.
around: push    pr, r8
        mov     r4,r8
        call    cosine
        muls.w  r0,r5
        sts     macl,r0
        shll2   r0
        shlr16  r0
        exts.w  r0,r0
        push    r0
        mov     r8,r4
        call    sine
        muls.w  r0,r5
        sts     macl,r2
        shll2   r2
        shlr16  r2
        exts.w  r2,r2
        pop     r0
        pop     r8, pr
        rts
        nop
! And back: which way r4 across and r5 down is, in r0, and how far, in r2.
polar:  push    pr, r8, r9, r10
        mov     r4,r8
        mov     r5,r9
        cmp/pz  r4
        bt      1f
        neg     r4,r4
1:      cmp/pz  r5
        bt      2f
        neg     r5,r5
2:      mov     #0,r10                  ! the smaller over the larger, in 128ths
        cmp/hi  r4,r5
        bf      3f
        mov     r4,r0
        mov     r5,r4
        mov     r0,r5
        mov     #1,r10
3:      mov.l   =DVSR,r1
        tst     r4,r4
        bf      4f
        mov     #1,r4
4:      mov.l   r4,@r1
        shll8   r5
        shlr    r5
        mov.l   r5,@(4,r1)
        mov.l   @(20,r1),r0
        mov.l   =arcs,r1
        mov.b   @(r0,r1),r0
        extu.b  r0,r0
        tst     r10,r10
        bt      5f
        mov.l   =256,r1                 ! (it was the other way about)
        sub     r0,r1
        mov     r1,r0
5:      cmp/pz  r8
        bt      6f
        mov.l   =512,r1
        sub     r0,r1
        mov     r1,r0
6:      cmp/pz  r9
        bt      7f
        neg     r0,r0
7:      mov.l   =1023,r1
        and     r1,r0
        mov     r0,r10
        mov     r10,r4                  ! how far: x.cos + y.sin
        call    cosine
        muls.w  r0,r8
        sts     macl,r5
        mov     r10,r4
        call    sine
        muls.w  r0,r9
        sts     macl,r0
        add     r0,r5
        shll2   r5
        shlr16  r5
        extu.w  r5,r2
        mov     r10,r0
        pop     r10, r9, r8, pr
        rts
        nop
        .pool

! ---------------------------------------------------------------- The rest that moves

turn_rings:
        mov.l   =ring_turns,r1
        mov.l   =turning,r2
        mov     #3,r3
1:      mov.w   @r2+,r0
        mov.l   @r1,r4
        add     r0,r4
        mov.l   r4,@r1
        dt      r3
        bf/s    1b
        add     #4,r1
        rts
        nop
turning: .word  70, -50, 36, 0

! The players' bats.
move_bats:
        push    pr, r8, r9
        mov.l   =held,r8
        mov.l   =bat_angles,r9
        mov     #2,r7
1:      mov.l   @r8,r2
        mov.l   @(8,r8),r3              ! the stick, if it's got one
        mov     r3,r0
        cmp/pz  r0
        bt      2f
        neg     r0,r0
2:      mov     #12,r1
        cmp/gt  r1,r0
        bt      3f
        mov     #0,r3
3:      mov     #-20,r1
        muls.w  r1,r3
        sts     macl,r3
        mov.l   =RIGHT,r0
        tst     r0,r2
        bt      4f
        mov.l   =-0x900,r3
4:      mov.l   =LEFT,r0
        tst     r0,r2
        bt      5f
        mov.l   =0x900,r3
5:      mov.l   @(8,r9),r1              ! it takes a moment to get going
        sub     r1,r3
        shar    r3
        shar    r3
        add     r3,r1
        mov.l   r1,@(8,r9)
        mov.l   @r9,r0
        add     r1,r0
        mov.l   r0,@r9
        add     #12,r8
        dt      r7
        bf/s    1b
        add     #4,r9
        ! Someone else wants to play.
        load    bats, r0
        cmp/eq  #2,r0
        bt      6f
        mov     #1,r4
        call    pressed_on
        mov.l   =START,r1
        tst     r1,r0
        bt      6f
        mov     #2,r0
        store   r0, bats
        load    bat_angles, r0
        mov.l   =512<<8,r2
        add     r2,r0
        mov.l   r0,@(4,r1)
6:      pop     r9, r8, pr
        rts
        nop
        .pool

        .macro  store2 reg, address
        mov.l   =\address,r6
        mov.l   \reg,@r6
        .endm
        .macro  load2 address, reg
        mov.l   =\address,r6
        mov.l   @r6,\reg
        .endm
! Every brick back where it was. On later levels some take two goes.
fill:   mov.l   =bricks,r1
        mov     #BRICKS,r2
        mov     r2,r0
        store2  r0, left
        load2   level, r3
1:      mov     #1,r0
        mov     #1,r4
        cmp/gt  r4,r3
        bf      2f
        mov     r2,r5                   ! (one in four)
        mov     #3,r4
        and     r4,r5
        tst     r5,r5
        bf      2f
        mov     #2,r0
2:      mov.b   r0,@r1
        dt      r2
        bf/s    1b
        add     #1,r1
        rts
        nop
        .pool

! So many more points.
gain:   push    pr
        load    state, r0
        tst     r0,r0
        bt      1f
        load    score, r0
        add     r4,r0
        mov.l   r0,@r1
        call    scores
1:      pop     pr
        rts
        nop

scores: push    pr
        mov.l   =top_line,r4
        call    say
        mov.l   =low_line,r4
        call    say
        load    score, r4
        mov     #5,r5
        mov.l   =(1*64+11)*2,r6
        mov     #0,r7
        call    number
        load    high, r4
        mov     #5,r5
        mov.l   =(1*64+37)*2,r6
        mov     #0,r7
        call    number
        load    level, r4
        mov     #2,r5
        mov.l   =(26*64+37)*2,r6
        mov     #0,r7
        call    number
        load    lives, r4
        mov     #1,r5
        mov.l   =(26*64+9)*2,r6
        mov     #0,r7
        call    number
        pop     pr
        rts
        nop
        .pool

! Bits of whatever's broken: r4 of them, of colour r5, from where the ball is.
burst:  push    pr, r8, r9, r10
        mov     r4,r9
        mov     r5,r10
1:      load    next_bit, r0
        add     #1,r0
        and     #BITS-1,r0
        mov.l   r0,@r1
        mov     r0,r8
        shll2   r8
        shll    r8
        mov     r8,r1
        shll    r1
        add     r1,r8
        mov.l   =bits,r1
        add     r1,r8
        mov.l   =ball_x,r1
        mov.l   @r1,r0
        mov.l   r0,@r8
        mov.l   @(4,r1),r0
        mov.l   r0,@(4,r8)
        call    random
        exts.w  r0,r0
        shlr8   r0
        exts.b  r0,r0
        shll    r0
        mov.l   r0,@(8,r8)
        call    random
        exts.b  r0,r0
        shll    r0
        mov.l   r0,@(12,r8)
        mov     #30,r0
        mov.l   r0,@(16,r8)
        mov.l   r10,@(20,r8)
        dt      r9
        bf      1b
        pop     r10, r9, r8, pr
        rts
        nop
move_bits:
        mov.l   =bits,r1
        mov     #BITS,r2
1:      mov.l   @(16,r1),r0
        tst     r0,r0
        bt      2f
        add     #-1,r0
        mov.l   r0,@(16,r1)
        mov.l   @r1,r0
        mov.l   @(8,r1),r3
        add     r3,r0
        mov.l   r0,@r1
        mov.l   @(4,r1),r0
        mov.l   @(12,r1),r3
        add     r3,r0
        mov.l   r0,@(4,r1)
2:      dt      r2
        bf/s    1b
        add     #24,r1
        rts
        nop
        .pool

! ---------------------------------------------------------------- Drawing

! One curved piece, as near as a flat one gets: from r4 to r5 of the way round, and r6 to r7 out. Its colour's in r8, and which way it's lit in r9.
wedge:  push    pr, r10, r11, r12, r13
        mov     r4,r10
        mov     r5,r11
        mov     r6,r12
        mov     r7,r13
        mov.l   =piece,r4
        call    add_command
        mov     r0,r7
        mov     r8,r0
        mov.w   r0,@(6,r7)
        mov     r9,r0
        mov.w   r0,@(28,r7)
        mov     r10,r4
        mov     r12,r5
        call    around
        mov.w   r0,@(12,r7)
        mov     r2,r0
        mov.w   r0,@(14,r7)
        mov     r11,r4
        call    around
        mov.w   r0,@(16,r7)
        mov     r2,r0
        mov.w   r0,@(18,r7)
        mov     r11,r4
        mov     r13,r5
        call    around
        mov.w   r0,@(20,r7)
        mov     r2,r0
        mov.w   r0,@(22,r7)
        mov     r10,r4
        call    around
        mov.w   r0,@(24,r7)
        mov     r2,r0
        mov.w   r0,@(26,r7)
        pop     r13, r12, r11, r10, pr
        rts
        nop
        .pool

draw_rings:
        push    pr, r8, r9, r10, r11, r12, r13, r14
        mov.l   =rings,r14
        mov     #0,r13                  ! which ring
1:      mov.l   @(12,r14),r12
        mov.l   =bricks,r0
        add     r0,r12
        mov     #0,r11                  ! which brick
        mov     r13,r0
        shll2   r0
        mov.l   =ring_turns,r1
        mov.l   @(r0,r1),r10
        shlr8   r10
2:      mov.b   @r12+,r0
        tst     r0,r0
        bt      4f
        mov.l   @(20,r14),r8
        cmp/eq  #1,r0
        bt      3f
        mov.l   =0xD6B5,r8              ! (one that takes two goes)
3:      mov.l   =0x10000/8,r9
        mov.l   @(8,r14),r5             ! how much of the way round each is
        mov     r5,r4
        mov.l   =DVSR,r1
        mov.l   r4,@r1
        mov.l   =1024,r0
        mov.l   r0,@(4,r1)
        mov.l   @(20,r1),r3
        mul.l   r3,r11
        sts     macl,r4
        mov     #12,r0                  ! (1024 isn't 12s: the last's a little longer)
        cmp/eq  r0,r5
        bf      5f
        mov     r11,r0
        shlr    r0
        add     r0,r4
5:      add     r10,r4
        mov     r4,r5
        shlr    r3
        add     r3,r5                   ! in two halves, with a gap after
        push    r3, r5
        add     #2,r4
        mov.l   @r14,r6
        shlr8   r6
        mov.l   @(4,r14),r7
        shlr8   r7
        call    wedge
        pop     r5, r3
        mov     r5,r4
        add     r3,r5
        add     #-2,r5
        mov.l   @r14,r6
        shlr8   r6
        mov.l   @(4,r14),r7
        shlr8   r7
        call    wedge
4:      add     #1,r11
        mov.l   @(8,r14),r0
        cmp/eq  r0,r11
        bf      2b
        add     #24,r14
        add     #1,r13
        mov     #3,r0
        cmp/eq  r0,r13
        bt      6f
        bra     1b
        nop
6:      ! And the world in the middle, as eight pieces.
        mov     #0,r10
7:      mov     r10,r4
        mov     r10,r5
        mov.l   =128,r0
        add     r0,r5
        mov     #0,r6
        mov     #CORE,r7
        mov.l   =0xB24E,r8
        mov.l   =0x10000/8+1,r9
        call    wedge
        mov.l   =128,r0
        add     r0,r10
        mov.l   =1024,r0
        cmp/eq  r0,r10
        bf      7b
        pop     r14, r13, r12, r11, r10, r9, r8, pr
        rts
        nop
        .pool

draw_bats:
        push    pr, r8, r9, r10, r11, r12
        load    bats, r11
        mov.l   =bat_angles,r12
        mov.l   =0x9B1F,r8              ! gold; and the other one's blue
1:      mov.l   @r12+,r10
        shlr8   r10
        mov     #-BAT_HALF,r0
        add     r0,r10
        mov.l   =0x10000/8+2,r9
        mov     #3,r7
2:      push    r7
        mov     r10,r4
        mov     #26,r0
        add     r0,r10
        mov     r10,r5
        mov     #BAT-3,r6
        mov     #BAT+3,r7
        call    wedge
        pop     r7
        dt      r7
        bf      2b
        mov.l   =0xF24A,r8
        dt      r11
        bf      1b
        pop     r12, r11, r10, r9, r8, pr
        rts
        nop
        .pool

! Where the ball mustn't go: a ring of lines, brighter where the ball is.
draw_edge:
        push    pr, r8, r9, r10
        mov     #0,r8
1:      mov.l   =line,r4
        call    add_command
        mov     r0,r9
        mov     r8,r4
        mov     #EDGE,r5
        call    around
        mov.w   r0,@(12,r9)
        mov     r2,r0
        mov.w   r0,@(14,r9)
        mov     r8,r4
        add     #32,r4
        call    around
        mov.w   r0,@(16,r9)
        mov     r2,r0
        mov.w   r0,@(18,r9)
        load    ball_angle, r0
        sub     r8,r0
        mov     #48,r1
        add     r1,r0
        mov.l   =1023,r1
        and     r1,r0
        mov     #112,r1
        cmp/hs  r1,r0
        bt      2f
        mov.l   =0xE739,r0
        mov.w   r0,@(6,r9)
2:      add     #32,r8
        mov.l   =1024,r0
        cmp/eq  r0,r8
        bf      1b
        pop     r10, r9, r8, pr
        rts
        nop

draw_ball:
        push    pr
        load    state, r0
        cmp/eq  #OVER,r0
        bt      1f
        mov.l   =ball_shape,r4
        load    ball_x, r2
        mov.l   @(4,r1),r3
        mov     #3,r5
        call    diamond
1:      pop     pr
        rts
        nop
! A piece like the one at r4, r5 across each way from its middle, at r2 and r3.
diamond: push   pr, r8, r9
        shlr8   r2
        exts.w  r2,r8
        shlr8   r3
        exts.w  r3,r9
        call    add_command
        mov     r0,r2
        mov     r8,r0
        mov.w   r0,@(12,r2)
        mov.w   r0,@(20,r2)
        add     r5,r0
        mov.w   r0,@(16,r2)
        sub     r5,r0
        sub     r5,r0
        mov.w   r0,@(24,r2)
        mov     r9,r0
        mov.w   r0,@(18,r2)
        mov.w   r0,@(26,r2)
        sub     r5,r0
        mov.w   r0,@(14,r2)
        add     r5,r0
        add     r5,r0
        mov.w   r0,@(22,r2)
        mov     r2,r0
        pop     r9, r8, pr
        rts
        nop
draw_bits:
        push    pr, r8, r9
        mov.l   =bits,r8
        mov     #BITS,r9
1:      mov.l   @(16,r8),r5
        tst     r5,r5
        bt      2f
        shlr2   r5
        shlr    r5
        add     #1,r5
        mov.l   @r8,r2
        mov.l   @(4,r8),r3
        mov.l   =bit_shape,r4
        call    diamond
        mov     r0,r2
        mov.l   @(20,r8),r0
        mov.w   r0,@(6,r2)
2:      dt      r9
        bf/s    1b
        add     #24,r8
        pop     r9, r8, pr
        rts
        nop
        .pool

        .align  4
piece:  .word   4, 0, 0x00C4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
line:   .word   6, 0, 0x00C0, 0xA94A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
ball_shape: .word 4, 0, 0x00C4, 0xFFFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10000/8+3, 0
bit_shape: .word 4, 0, 0x00C3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
! Each ring: from here to there (in 256ths of a dot), how many bricks, which is its first, what each is worth, and its colour.
rings:  .long   28<<8, 38<<8, 8, 0, 30, 0x925F
        .long   42<<8, 52<<8, 12, 8, 20, 0xBE88
        .long   56<<8, 66<<8, 16, 20, 10, 0xF1CC
! How the corners are lit: the inside darker than the outside; and for the world, the edge.
lights: .word   0x318C, 0x318C, 0x5294, 0x5294
        .word   0x5AD6, 0x5AD6, 0x318C, 0x294A
        .word   0x4210, 0x4210, 0x5EF7, 0x5EF7
        .word   0x4210, 0x3DEF, 0x2D6B, 0x3DEF
        .word   0x4210, 0x4210, 0x4210, 0x4210
arcs:
        .byte   0, 1, 3, 4, 5, 6, 8, 9, 10, 11, 13, 14, 15, 16, 18, 19
        .byte   20, 22, 23, 24, 25, 27, 28, 29, 30, 31, 33, 34, 35, 36, 38, 39
        .byte   40, 41, 42, 44, 45, 46, 47, 48, 49, 51, 52, 53, 54, 55, 56, 57
        .byte   58, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 74, 75
        .byte   76, 77, 78, 79, 80, 81, 82, 83, 84, 84, 85, 86, 87, 88, 89, 90
        .byte   91, 92, 93, 94, 95, 96, 96, 97, 98, 99, 100, 101, 102, 102, 103, 104
        .byte   105, 106, 106, 107, 108, 109, 110, 110, 111, 112, 113, 113, 114, 115, 116, 116
        .byte   117, 118, 119, 119, 120, 121, 121, 122, 123, 123, 124, 125, 125, 126, 127, 127
        .byte   128

        .align  2
screen: .word   0x0E, 0x1300
        .word   0x10, 0xFF67, 0x12, 0x23FF, 0x14, 0xFFFF, 0x16, 0xFFFF
        .word   0x18, 0xFFFF, 0x1A, 0xFFFF, 0x1C, 0xFFFF, 0x1E, 0xFFFF
        .word   0x20, 0x000C
        .word   0x34, 0x8000
        .word   0x48, 0x0A0A, 0x4A, 0x0A0A
        .word   0xAC, 0x8000, 0xAE, 0xC000
        .word   0xE0, 0x0020
        .word   0xF0, 0x0505, 0xF2, 0x0505, 0xF4, 0x0505, 0xF6, 0x0505
        .word   0xFA, 0x0701
        .word   0, 0
colours: .rgb   0, 0xF0E8D8, 0x282030, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xF8C848, 0x603010, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0x70C8F8, 0x103050, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .rgb    0, 0xC0C8E8, 0x7080B0, 0x485888, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        .fill   32, 2, 0
sky:    .tabw   224, 0x8000 | (1 + i/60) | (1 + i/110) << 5 | (4 + i/28) << 10
        .align  2
top_line: message 0, 1, 1, "SCORE                   BEST"
low_line: message 0, 26, 2, "BALLS                       LEVEL"
name_line: message 1, 9, 13, "R I N G B R E A K"
start_line: message 2, 20, 6, "PRESS START    LEFT, RIGHT, A"
over_line: message 1, 9, 15, "GAME OVER"

! ---------------------------------------------------------------- What it plays

chime:  instrument SOFT, 31, 9, 6, 11, 16, 0x05, 6, 9, 2
knock:  instrument REED, 31, 14, 9, 16, 20, 0, 3
pluck:  instrument BRASS, 31, 9, 6, 13, 46, 0x15, 5
beat:   instrument SOFT, 31, 14, 14, 18, 14, 0, 0, 11, 0
snare:  noise   31, 15, 20, 18, 40, 0, 3
bass:   instrument ORGAN, 29, 8, 5, 14, 34, 0x04, 0, 7, 0
sweep:  instrument BRASS, 9, 3, 3, 9, 70, 0x0A, 6

bat_notes: .byte 48, 2, 55, 4, STOP, 0
core_notes: .byte 91, 3, 96, 3, 103, 10, STOP, 0
lost_notes: .byte 60, 4, 55, 4, 51, 4, 48, 4, 43, 4, 36, 14, STOP, 0
level_notes: .byte 72, 5, 76, 5, 79, 5, 84, 5, 88, 5, 91, 20, STOP, 0
ready_tune: .byte 72, 4, 79, 4, 84, 16, STOP, 0
        .align  2
brick_notes: .byte 91, 14, STOP, 0, 88, 14, STOP, 0, 84, 14, STOP, 0
        .align  2
the_tune: .long 7
        .long   pluck, tune_pluck, bass, tune_bass, beat, tune_beat, snare, tune_snare, sweep, tune_sweep, 0
        .macro  riff a, b, c
        .byte   \a, 1, \a, 1, \c, 1, \a, 1, \b, 1, \a, 1, \c, 1, \b, 1
        .byte   \a, 1, \c, 1, \b, 1, \a, 1, \c, 1, \b, 1, \a, 1, \c, 1
        .endm
tune_pluck:
        riff    69, 72, 76
        riff    69, 72, 76
        riff    65, 69, 72
        riff    67, 71, 74
        riff    69, 72, 76
        riff    72, 76, 79
        riff    65, 69, 74
        riff    64, 68, 71
        .byte   LOOP
        .macro  thump n
        .byte   \n, 2, \n, 1, \n+12, 1, 0, 2, \n, 1, \n+12, 1, \n, 2, \n+7, 2, \n+12, 2, \n+7, 2
        .endm
tune_bass:
        .irp    n, 33, 33, 29, 31, 33, 36, 38, 28
        thump   \n
        .endr
        .byte   LOOP
tune_beat: .byte 31, 4, 31, 4, 31, 4, 31, 3, 31, 1, LOOP
tune_snare: .byte 0, 4, 90, 3, 90, 1, 0, 4, 90, 2, 90, 1, 90, 1, LOOP
tune_sweep: .byte 0, 128, 81, 32, 77, 16, 79, 16, 81, 24, 84, 8, 77, 16, 76, 16, LOOP

        .bss
        .align  4
state:  .space  4
clock:  .space  4
level:  .space  4
lives:  .space  4
score:  .space  4
high:   .space  4
left:   .space  4                       ! bricks
bats:   .space  4
bat_angles: .space 8                    ! in 256ths of 1024ths
bat_speeds: .space 8
ring_turns: .space 12
ball_x: .space  4                       ! from the middle, in 256ths of a dot
ball_y: .space  4
ball_vx: .space 4
ball_vy: .space 4
ball_angle: .space 4
ball_radius: .space 4
next_bit: .space 4
bits:   .space  BITS*24                 ! where, how fast, how long it's got, and what colour
bricks: .space  BRICKS
        .align  2
        .text
