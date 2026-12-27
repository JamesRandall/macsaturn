! Stars: 300 of them, of three sorts, on NBG2: cells 96 to 98, in the fourth colours, on the page at 0x14000.
draw_stars:
        push    pr, r8
        mov.l   =VDP2_VRAM+96*32,r1
        mov.l   =star_cells,r2
        mov     #24,r3
1:      mov.l   @r2+,r0
        mov.l   r0,@r1
        dt      r3
        bf/s    1b
        add     #4,r1
        mov.l   =300,r8
2:      call    random
        mov.l   =0xFFF,r2
        and     r0,r2
        shll    r2
        mov.l   =0x25E14000,r3
        add     r2,r3
        call    random
        and     #3,r0
        cmp/eq  #3,r0
        bf      3f
        mov     #0,r0
3:      mov.l   =0x3000+96,r1
        add     r1,r0
        mov.w   r0,@r3
        dt      r8
        bf      2b
        pop     r8, pr
        rts
        nop
        .pool
star_cells:
        .gfx4   "........"
        .gfx4   "........"
        .gfx4   "........"
        .gfx4   "....1..."
        .gfx4   "........"
        .gfx4   "........"
        .gfx4   "........"
        .gfx4   "........"

        .gfx4   "........"
        .gfx4   ".2......"
        .gfx4   "........"
        .gfx4   "........"
        .gfx4   "........"
        .gfx4   ".....3.."
        .gfx4   "........"
        .gfx4   "........"

        .gfx4   "........"
        .gfx4   "..3....."
        .gfx4   ".313...."
        .gfx4   "..3....."
        .gfx4   "........"
        .gfx4   "........"
        .gfx4   "......1."
        .gfx4   "........"
        .align  2

