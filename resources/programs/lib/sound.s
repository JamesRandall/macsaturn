! Sound: the SCSP's slots, worked from the picture's sixty a second.
!
! There are eight parts. Each has two slots: one's heard, and the other can shake it (FM).
! The first six are for music, and the last two for whatever happens.
!
! What a part plays is bytes: a note (24 to 119) and how many steps it's for; 0 and how
! many, for quiet; LOOP to go round again; or STOP.

        .equ    LOOP, 255
        .equ    STOP, 254
        .equ    PARTS, 8
        .equ    WAVES, 0x1000               ! in sound memory: 64 samples each
        .equ    SOFT, WAVES                 ! only the one note
        .equ    REED, WAVES+0x80            ! the odd ones above it too
        .equ    BRASS, WAVES+0x100          ! and all of them
        .equ    ORGAN, WAVES+0x180

        ! What a note's played on: a wave, how quickly it starts, fades, sinks to and stops
        ! (31's quickest), how loud (0's loudest), which side (0 is the middle), how much of
        ! it echoes, and how much it's shaken, by the same wave so many times higher.
        .macro  instrument wave, attack, decay, sustain, release, quiet, side=0, echo=3, shake=0, higher=0
        .align  2
        ! The one that does the shaking: it's never heard.
        .word   (\shake!=0)<<11 | 0x20, SOFT, 0, 63, 6<<6 | 31, 12<<5 | 20, 0x20, 0, \higher<<11, 0, 0, 0
        .word   0x0820, \wave, 0, 63, \decay<<6 | \attack, \sustain<<5 | \release, \quiet, (\shake!=0)*(\shake<<12 | 63<<6 | 63), 0, 0, \echo, 6<<13 | \side<<8
        .endm
        ! The same for a rushing noise.
        .macro  noise attack, decay, sustain, release, quiet, side=0, echo=3
        .align  2
        .word   0x20, SOFT, 0, 63, 0, 31, 255, 0, 0, 0, 0, 0
        .word   0x08A0, SOFT, 0, 63, \decay<<6 | \attack, \sustain<<5 | \release, \quiet, 0, 0, 0, \echo, 6<<13 | \side<<8
        .endm

sound_on:
        push    pr, r8, r9, r10
        mov.l   =SCSP_SLOTS,r1          ! all quiet
        mov.l   =0x100,r2
        call    clear
        mov.l   =MVOL,r1
        mov.l   =0x020E,r0
        mov.w   r0,@r1
        ! The waves, each from the sine: how much of it, twice, three times and so on.
        mov.l   =SOUND_RAM+WAVES,r8
        mov.l   =recipes,r9
1:      mov     #0,r10                  ! which sample
2:      mov     #0,r5
        mov     #8,r6
        mov     r9,r7
        mov     r10,r3
3:      mov     r3,r0
        and     #63,r0
        shll2   r0
        shll2   r0
        shll    r0
        mov.l   =sines,r1
        mov.w   @(r0,r1),r1
        mov.w   @r7+,r2
        muls.w  r1,r2
        sts     macl,r1
        add     r1,r5
        dt      r6
        bf/s    3b
        add     r10,r3
        shlr8   r5
        mov.w   r5,@r8
        add     #2,r8
        add     #1,r10
        mov     #64,r0
        cmp/eq  r0,r10
        bf      2b
        add     #16,r9
        mov.l   =recipes+64,r0
        cmp/eq  r0,r9
        bf      1b
        ! The echo: what's sent to it comes back a fifth of a second later.
        poke    RBP, 1<<7 | 0x20
        poke    COEF, 0x7FF8
        poke    COEF+2, 0x2800
        poke    MADRS, 0
        poke    MADRS+2, 8800
        mov.l   =echo,r2
        mov.l   =MPRO,r1
        mov     #28,r3
4:      mov.w   @r2+,r0
        mov.w   r0,@r1
        dt      r3
        bf/s    4b
        add     #2,r1
        poke    SCSP_SLOTS+22, 0xE0
        pop     r10, r9, r8, pr
        rts
        nop
        .pool
recipes: .word  380, 0, 0, 0, 0, 0, 0, 0
        .word   300, 0, 100, 0, 60, 0, 40, 0
        .word   220, 110, 73, 55, 44, 36, 30, 26
        .word   200, 130, 0, 90, 0, 0, 0, 60
echo:   .word   0, 1<<15 | 1<<13 | 0x20<<6, 2, 0
        .word   0, 0, 1<<14 | 1<<5 | 1<<4 | 2, 1<<15
        .word   0, 0, 2, 0
        .word   0, 0, 1<<13 | 2, 1<<15 | 1<<2
        .word   0, 1<<5 | 1, 2, 0
        .word   0, 1<<15 | 1<<13 | 1<<6, 2, 1<<9
        .word   0, 0, 1<<12 | 2, 0

! Part r4 plays what's at r5, on r6, with r7 pictures to each step.
play:   shll2   r4
        shll2   r4
        shll    r4
        mov.l   =parts,r1
        add     r4,r1
        mov     #0,r0
        mov.l   r0,@r1                  ! (not until it's all there)
        mov.l   r5,@(4,r1)
        mov.l   r6,@(8,r1)
        mov.l   r7,@(12,r1)
        mov     #2,r0
        mov.l   r0,@(16,r1)
        rts
        mov.l   r5,@r1
! A whole tune: how many pictures to a step, then the parts, each an instrument and its notes, and a 0.
tune:   push    pr, r8, r9, r10
        mov     r4,r8
        mov.l   @r8+,r9
        mov     #0,r10
1:      mov.l   @r8+,r6
        tst     r6,r6
        bt      2f
        mov.l   @r8+,r5
        mov     r9,r7
        mov     r10,r4
        call    play
        bra     1b
        add     #1,r10
2:      pop     r10, r9, r8, pr
        rts
        nop
! Quiet: the music's parts stop.
hush:   mov.l   =parts,r1
        mov     #6,r2
        mov.l   =quiet_end,r0
1:      mov.l   r0,@r1
        mov     #2,r3
        mov.l   r3,@(16,r1)
        dt      r2
        bf/s    1b
        add     #32,r1
        rts
        nop
quiet_end: .byte 0, 1, STOP, STOP
! A noise for something that's happened: its notes at r4, on r5, a picture each. The two parts for it take turns.
effect: push    pr
        mov     r5,r6
        mov     r4,r5
        load    turn, r0
        xor     #1,r0
        mov.l   r0,@r1
        mov     r0,r4
        add     #6,r4
        mov     #1,r7
        call    play
        pop     pr
        rts
        nop

! A picture's worth.
music:  push    pr, r8, r9, r10, r11
        mov.l   =parts,r8
        mov.l   =SCSP_SLOTS,r9
        mov     #PARTS,r10
a_part: mov.l   @r8,r11
        tst     r11,r11
        bt      a_done
        mov.l   @(16,r8),r0
        add     #-1,r0
        mov.l   r0,@(16,r8)
        cmp/eq  #1,r0
        bf      1f
        ! The last picture of a note: it's let go.
        mov.w   @r9,r0
        mov.l   =0xE7FF,r1
        and     r1,r0
        mov.w   r0,@r9
        mov.l   =0x20,r1
        add     r9,r1
        mov.w   @r1,r0
        mov.l   =0xF7FF,r2
        and     r2,r0
        mov.l   =0x1000,r2
        or      r2,r0
        bra     a_done
        mov.w   r0,@r1
1:      tst     r0,r0
        bf      a_done
a_again: mov.b   @r11+,r0
        extu.b  r0,r1
        mov     r1,r0
        cmp/eq  #0,r0
        bt      a_rest
        mov.l   =STOP,r2
        cmp/eq  r2,r1
        bt      a_stop
        cmp/gt  r2,r1
        bf      a_sound_it
        bra     a_again
        mov.l   @(4,r8),r11
a_stop: mov     #0,r0
        bra     a_done
        mov.l   r0,@r8
a_rest: mov.b   @r11+,r2
        bra     a_long
        extu.b  r2,r2
a_sound_it:
        add     #-24,r1
        shll    r1
        mov.l   =pitches,r2
        add     r1,r2
        mov.w   @r2,r5
        mov.l   @(8,r8),r2              ! both slots, as the instrument has them
        mov     r9,r3
        mov     #2,r7
2:      mov     #12,r6
        mov     r3,r4
        add     #2,r3
        add     #2,r2
3:      dt      r6
        bt      4f
        mov.w   @r2+,r0
        mov.w   r0,@r3
        bra     3b
        add     #2,r3
4:      mov     r4,r1                   ! how high (an octave carries past the note)
        add     #16,r1
        mov.w   @r1,r0
        add     r5,r0
        mov.l   =0x7BFF,r6
        and     r6,r0
        mov.w   r0,@r1
        add     #8,r3
        dt      r7
        bf      2b
        ! And both start together.
        mov.l   @(8,r8),r2
        mov.w   @r2,r0
        mov.w   r0,@r9
        mov.w   @(24,r2),r0
        mov.l   =0x1000,r1
        or      r1,r0
        mov.l   =0x20,r1
        add     r9,r1
        mov.w   r0,@r1
        mov.b   @r11+,r2
        extu.b  r2,r2
a_long: mov.l   @(12,r8),r1
        mul.l   r1,r2
        sts     macl,r0
        mov.l   r0,@(16,r8)
        mov.l   r11,@r8
a_done: add     #32,r8
        mov.l   =0x40,r0
        add     r0,r9
        dt      r10
        bt      5f
        mov.l   =a_part,r0
        jmp     @r0
        nop
5:      pop     r11, r10, r9, r8, pr
        rts
        nop
        .pool
        .include "notes.s"

        .bss
        .align  2
parts:  .space  PARTS*32                ! where it is, where it began, on what, how long a step is, and how long's left
turn:   .space  4
        .text
