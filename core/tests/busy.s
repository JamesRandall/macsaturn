! Both processors busy at once, talking through memory, with interrupts, DMA and sound: for tests.
_start: mov.l   =0x06001FF0,r15
        mov.l   =COUNT,r8
        mov.l   =0x06000300,r1          ! its own function for the vertical blank
        mov.l   @r1,r1
        mov     #0x40,r4
        mov.l   =vblank,r5
        jsr     @r1
        nop
        mov.l   =0x06000344,r1          ! let through
        mov.l   @r1,r1
        mov     #-2,r4
        mov     #0,r5
        jsr     @r1
        nop
        mov.l   =0x06000250,r1          ! start the second processor
        mov.l   =second,r0
        mov.l   r0,@r1
        mov.l   =SMPC_SF,r1
        mov     #1,r0
        mov.b   r0,@r1
        mov.l   =COMREG,r1
        mov     #2,r0
        mov.b   r0,@r1
        mov.l   =0x25B00000,r2          ! a square sort of sound
        mov.l   =slot,r3
        mov     #12,r4
1:      mov.w   @r3+,r0
        mov.w   r0,@r2
        dt      r4
        bf/s    1b
        add     #2,r2
        mov.l   =0x25B00400,r2
        mov.l   =0x020F,r0
        mov.w   r0,@r2
        mov.l   =TVMD,r2
        mov.l   =0x8000,r0
        mov.w   r0,@r2
        mov.l   =COUNT+0x20000000,r9
loop:   mov.l   @(8,r9),r0              ! hand it a number, and wait for it back
        add     #1,r0
        mov.l   r0,@(8,r9)
        mov.l   r0,@(12,r9)
2:      mov.l   @(12,r9),r1
        tst     r1,r1
        bf      2b
        mov.l   @(4,r9),r0
        add     #1,r0
        mov.l   r0,@(4,r9)
        mov.l   =CRAM,r2
        mov.w   r0,@r2
        mov.l   =D0R,r2                 ! and copy something with the SCU
        mov.l   =_start,r0
        mov.l   r0,@r2
        mov.l   =VDP2_VRAM,r0
        mov.l   r0,@(4,r2)
        mov     #64,r0
        mov.l   r0,@(8,r2)
        mov.l   =0x101,r0
        mov.l   r0,@(12,r2)
        mov     #7,r0
        mov.l   r0,@(20,r2)
        mov.l   =0x101,r0
        bra     loop
        mov.l   r0,@(16,r2)
        .pool

vblank: mov.l   =COUNT,r1
        mov.l   @r1,r0
        add     #1,r0
        rts
        mov.l   r0,@r1
        .pool

second: mov     #0,r0
        ldc     r0,sr
        mov.l   =COUNT+0x20000000,r9
        mov.l   =0x06000400+0x41*4,r1   ! its own two interrupts
        mov.l   =hush,r0
        mov.l   r0,@r1
        mov.l   r0,@(8,r1)
1:      mov.l   @(12,r9),r0
        tst     r0,r0
        bt      1b
        mul.l   r0,r0
        sts     macl,r1
        mov.l   r1,@(16,r9)
        mov     #0,r0
        bra     1b
        mov.l   r0,@(12,r9)
hush:   rte
        nop
        .pool
slot:   .word   0x1830, 0x0000, 0, 63, 0x001F, 0, 0, 0, 0, 0, 0, 0xE000
        .bss
        .org    0x06010000
COUNT:  .space  32
