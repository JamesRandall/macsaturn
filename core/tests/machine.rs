//! The machine as programs see it: small ones, that leave their answers in memory at 0x06010000.

use saturn_core::asm;
use saturn_core::backup;
use saturn_core::bios::Loaded;
use saturn_core::bus::CartKind;
use saturn_core::console::Console;
use saturn_core::disc::Region;
use saturn_core::expr::Nothing;
use std::sync::Arc;

const START: &str = "
        .macro  answer reg, n
        mov.l   =0x26010000+(\\n)*4,r14
        mov.l   \\reg,@r14
        .endm
        .macro  put address, value
        mov.l   =\\address,r14
        mov.l   =\\value,r13
        mov.l   r13,@r14
        .endm
        .macro  put_word address, value
        mov.l   =\\address,r14
        mov.l   =\\value,r13
        mov.w   r13,@r14
        .endm
        .macro  put_byte address, value
        mov.l   =\\address,r14
        mov     #\\value,r13
        mov.b   r13,@r14
        .endm
        .macro  bios at
        mov.l   =\\at,r0
        mov.l   @r0,r0
        jsr     @r0
        nop
        .endm
        .macro  done
        put     0x260100FC, 0x600D
9:      bra     9b
        nop
        .pool
        .endm
_start:
";

fn run_with(source: &str, frames: u32, f: impl FnOnce(&mut Console)) -> (Console, Vec<u32>) {
    let p = asm::assemble(&format!("{START}{source}"), "test.s", asm::PROGRAM, false, &Nothing).unwrap();
    let mut c = Console::new(None, Region::America);
    c.bus.program = Some(Arc::new(Loaded { parts: vec![(p.at, p.bytes().unwrap())], start: p.start() }));
    f(&mut c);
    for _ in 0..frames {
        c.run_frame();
    }
    let a: Vec<u32> = c.bus.high[0x1_0000..0x1_0100].chunks(4).map(|b| u32::from_be_bytes(b.try_into().unwrap())).collect();
    assert_eq!(a[63], 0x600D, "It didn't finish: PC {:08X}, {:X?}", c.master.pc, &a[..16]);
    assert_eq!(c.master.crashes, 0);
    (c, a)
}
fn run(source: &str) -> Vec<u32> {
    run_with(source, 20, |_| {}).1
}

#[test]
fn cache() {
    let a = run("
        put     0x06020000, 1            ! through the cache, and past it
        mov.l   =0x06020000,r1
        mov.l   @r1,r2                   ! it's in it now
        put     0x26020000, 2            ! changed behind its back
        mov.l   @r1,r3
        mov.l   =0x46020000,r4           ! that line's put out
        mov     #0,r0
        mov.l   r0,@r4
        mov.l   @r1,r5
        put     0x26020000, 3
        mov.l   =CCR,r4                  ! and everything is
        mov     #0x11,r0
        mov.b   r0,@r4
        mov.l   @r1,r6
        mov.l   =0xC0000000,r7           ! its own memory, straight
        mov.l   =0x12345678,r0
        mov.l   r0,@r7
        mov.l   @r7,r7
        answer  r3, 0
        answer  r5, 1
        answer  r6, 2
        answer  r7, 3
        done");
    assert_eq!(a[..4], [1, 2, 3, 0x1234_5678]);
}

#[test]
fn on_the_chip() {
    let a = run("
        put     DVSR, 7                  ! 1000 by 7, and a long one
        put     DVDNT, 1000
        mov.l   =DVDNTL,r1
        mov.l   @r1,r2
        mov.l   =DVDNTH,r1
        mov.l   @r1,r3
        answer  r2, 0
        answer  r3, 1
        put     DVSR, 0x10000
        put     DVDNTH, 0x12
        put     DVDNTL, 0x34567890
        mov.l   =DVDNTL,r1
        mov.l   @r1,r2
        answer  r2, 2
        put     SAR0, _start             ! 16 longs by its own DMA
        put     DAR0, 0x26030000
        put     TCR0, 16
        put     CHCR0, 0x5A01
        put     DMAOR, 1
        mov.l   =CHCR0,r1
1:      mov.l   @r1,r0
        tst     #2,r0
        bt      1b
        mov.l   =0x26030000,r1
        mov.l   =_start,r2
        mov     #16,r4
        mov     #0,r5
2:      mov.l   @r1+,r0
        mov.l   @r2+,r3
        cmp/eq  r0,r3
        movt    r3
        add     r3,r5
        dt      r4
        bf      2b
        answer  r5, 3
        mov.l   =FRC,r1                  ! the timer goes on: 8 clocks to each
        mov.w   @r1,r2
        mov     #100,r3
3:      dt      r3
        bf      3b
        mov.w   @r1,r4
        sub     r2,r4
        extu.w  r4,r4
        answer  r4, 4
        mov.l   =0x26040000,r1           ! MAC, over two tables
        mov.l   =0xFFFFFFFE,r0
        mov.l   r0,@r1
        mov     #3,r0
        mov.l   r0,@(4,r1)
        mov     r1,r2
        add     #4,r2
        clrmac
        mac.l   @r1+,@r2+
        sts     macl,r5
        sts     mach,r6
        answer  r5, 5
        answer  r6, 6
        done");
    assert_eq!(a[..4], [142, 6, 0x12_3456, 16]);
    assert!((30..80).contains(&a[4]), "{}", a[4]);
    assert_eq!(a[5..7], [0xFFFF_FFFA, 0xFFFF_FFFF]);
}

#[test]
fn copying_and_timers() {
    let (c, a) = run_with("
        mov.l   =0x26020000,r1           ! 64 bytes: 0, 1, 2 and so on
        mov     #0,r0
        mov     #64,r2
1:      mov.b   r0,@r1
        add     #1,r1
        dt      r2
        bf/s    1b
        add     #1,r0
        put     D0R, 0x06020000          ! to VDP2, by twos
        put     D0W, 0x05E00000
        put     D0C, 64
        put     D0AD, 0x101
        put     D0MD, 7
        put     D0EN, 0x101
        put     0x26021000, 8            ! and by a list: 8 bytes, then 6 from an odd place; to VDP1
        put     0x26021004, 0x05C00100
        put     0x26021008, 0x06020010
        put     0x2602100C, 6
        put     0x26021010, 0x05C00200
        put     0x26021014, 0x86020021
        mov.l   =IST,r1
2:      mov.l   @r1,r0
        mov.l   =0x800,r2
        tst     r2,r0
        bt      2b
        put     D1W, 0x06021000
        put     D1AD, 0x101
        put     D1MD, 0x01000007
        put     D1EN, 0x101
3:      mov.l   @r1,r0
        mov.l   =0x400,r2
        tst     r2,r0
        bt      3b
        mov.l   =0x25E00020,r3           ! back from bus B to memory
        put     D2R, 0x05E00020
        put     D2W, 0x06022000
        put     D2C, 16
        put     D2AD, 0x101
        put     D2MD, 7
        put     D2EN, 0x101
4:      mov.l   @r1,r0
        mov.l   =0x200,r2
        tst     r2,r0
        bt      4b
        mov.l   =0x26022000,r1
        mov.l   @r1,r2
        mov.l   @(12,r1),r3
        answer  r2, 0
        answer  r3, 1
        put     IST, 0                   ! timer 0, on line 50
        put     T0C, 50
        put     T1MD, 1
        mov.l   =IST,r1
5:      mov.l   @r1,r0
        tst     #8,r0
        bt      5b
        mov.l   =TVSTAT,r3
        mov.w   @r3,r4                   ! (HBlank; and VBlank, as the display's off)
        answer  r4, 2
        done", 12, |_| {});
    assert_eq!(c.bus.vdp2.vram[..3], [0x0001, 0x0203, 0x0405]);
    assert_eq!(c.bus.vdp2.vram[31], 0x3E3F);
    assert_eq!(c.bus.vdp1.vram[0x80..0x84], [0x1011, 0x1213, 0x1415, 0x1617]);
    assert_eq!(c.bus.vdp1.vram[0x100..0x103], [0x2122, 0x2324, 0x2526]);
    assert_eq!((a[0], a[1], a[2] & 0xC), (0x2021_2223, 0x2C2D_2E2F, 0xC));
}

#[test]
fn the_bios() {
    let source = "
        mov     #5,r4                    ! semaphores: got, not got, let go, got
        bios    0x06000330
        answer  r0, 0
        mov     #5,r4
        bios    0x06000330
        answer  r0, 1
        mov     #5,r4
        bios    0x06000334
        mov     #5,r4
        bios    0x06000330
        answer  r0, 2
        mov     #1,r4                    ! faster, by what it says
        bios    0x06000320
        mov.l   =0x06000324,r1
        mov.l   @r1,r1
        answer  r1, 3
        mov     #0,r4                    ! what's masked
        not     r4,r4
        mov     #0x10,r5
        bios    0x06000344
        mov.l   =0x06000348,r1
        mov.l   @r1,r1
        answer  r1, 4
        mov.l   =0x06030000,r4           ! the backup library
        mov.l   =0x06038000,r5
        mov.l   =0x06039002,r6
        bios    0x06000358
        mov.l   =0x06039002,r1
        mov.w   @r1,r2
        mov.w   @(4,r1),r0
        answer  r2, 5
        answer  r0, 6
        .macro  bup n
        mov.l   =0x06000354,r0
        mov.l   @r0,r0
        mov.l   @(\\n,r0),r0
        jsr     @r0
        nop
        .endm
        mov     #0,r4                    ! nothing's there: it isn't formatted
        mov.l   =name,r5
        mov.l   =0x06050000,r6
        bup     20
        answer  r0, 7
        mov     #0,r4
        bup     8
        mov     #0,r4                    ! write
        mov.l   =name,r5
        mov.l   =data,r6
        mov     #0,r7
        bup     16
        answer  r0, 8
        mov     #0,r4                    ! again, but not over it
        mov.l   =name,r5
        mov.l   =data,r6
        mov     #1,r7
        bup     16
        answer  r0, 9
        mov     #0,r4                    ! read
        mov.l   =name,r5
        mov.l   =0x06050000,r6
        bup     20
        mov.l   =0x06050000,r1
        mov.l   @r1,r1
        answer  r1, 10
        mov     #0,r4                    ! how much room
        mov     #100,r5
        mov.l   =0x06051000,r6
        bup     12
        mov.l   =0x06051000,r1
        mov.l   @(16,r1),r2
        answer  r2, 11
        mov     #0,r4                    ! look for it
        mov.l   =none,r5
        mov     #4,r6
        mov.l   =0x06052000,r7
        bup     28
        answer  r0, 12
        mov.l   =0x06052000,r1
        mov.l   @(28,r1),r1
        answer  r1, 13
        mov     #0,r4                    ! check it, and be rid of it
        mov.l   =name,r5
        mov.l   =data,r6
        bup     32
        answer  r0, 14
        mov     #0,r4
        mov.l   =name,r5
        bup     24
        answer  r0, 15
        done
        .align  2
name:   .asciz  \"MY_GAME\"
        .space  4
        .asciz  \"Remarks\"
        .space  3
        .byte   1
        .long   1000, 12, 0
none:   .long   0, 0, 0
data:   .ascii  \"Some saving!\"
";
    let (c, a) = run_with(source, 30, |c| c.bus.set_cart(CartKind::Backup, None));
    assert_eq!(a[..3], [1, 0, 1]);
    assert_eq!((a[3], c.bus.hz), (1, 28_636_364));
    assert_eq!(a[4], 0xBFFF);
    assert_eq!(a[5..11], [1, 2, backup::UNFORMATTED, backup::OK, backup::FOUND, u32::from_be_bytes(*b"Some")]);
    assert_eq!(a[11..16], [509, 1, 12, 0, 0]);
    // (The clock changed first, which turned everything else off.)
    assert!(backup::formatted(&c.bus.backup) && backup::list(&c.bus.backup).is_empty());
}

#[test]
fn the_controllers_and_the_clock() {
    let ask = "
        put_byte IREG0, 1
        put_byte IREG1, 8
        put_byte IREG2, 0xF0-256
        put_byte SMPC_SF, 1
        put_byte COMREG, 0x10
        mov.l   =SMPC_SF,r1
1:      mov.b   @r1,r0
        tst     #1,r0
        bf      1b
        mov.l   =OREG1,r1
        mov.b   @r1,r2                   ! the year
        mov.b   @(2,r1),r0
        extu.b  r2,r2
        extu.b  r0,r0
        shll8   r2
        or      r0,r2
        answer  r2, 0
        mov.l   =OREG9,r1
        mov.b   @r1,r2
        answer  r2, 1
        put_byte SMPC_SF, 1
        put_byte IREG0, 0x80-256
        mov.l   =SMPC_SF,r1
2:      mov.b   @r1,r0
        tst     #1,r0
        bf      2b
        mov.l   =OREG0,r1
        mov     #0,r2
        mov     #4,r3
3:      mov.b   @r1,r0
        extu.b  r0,r0
        shll8   r2
        or      r0,r2
        dt      r3
        bf/s    3b
        add     #2,r1
        answer  r2, 2
        done";
    let (_, a) = run_with(ask, 10, |c| c.bus.smpc.ports[0].buttons = 0x0C00);
    assert_eq!(a[..3], [0x1997, 4, 0xF102_F3FF]);
}

#[test]
fn both_processors() {
    let (c, a) = run_with("
        mov.l   =0x06000250,r1
        mov.l   =second,r0
        mov.l   r0,@r1
        put_byte SMPC_SF, 1
        put_byte COMREG, 2
        mov.l   =0x26010010,r1
1:      mov.l   @r1,r0                   ! until it says it's ready
        tst     r0,r0
        bt      1b
        put_word 0x21000000, 0xFFFF      ! and call it
        mov.l   =0x26010014,r1
2:      mov.l   @r1,r0
        tst     r0,r0
        bt      2b
        done
second: mov     #1,r0
        answer  r0, 4
        mov.l   =0xFFFFFE11,r1           ! has it been called?
        mov.b   @r1,r0
        mov     #0,r0
        mov.b   r0,@r1
3:      mov.b   @r1,r0
        tst     #0x80,r0
        bt      3b
        mov.l   =TVSTAT,r2
        mov     #7,r0
        answer  r0, 5
4:      bra     4b
        nop
        .pool", 10, |_| {});
    assert_eq!(a[4..6], [1, 7]);
    assert!(c.slave_on && c.slave.crashes == 0);
}

#[test]
fn a_disc_starts() {
    // A disc of our own making: its start in the usual place, that goes on to its first file.
    let p = asm::assemble(&format!("{START} answer r15, 0\n done"), "first.s", 0x0600_4000, false, &Nothing).unwrap();
    let ip = asm::assemble(".org 0xE00\n mov.l =0x06004000,r0\n jmp @r0\n nop\n .pool", "ip.s", 0, false, &Nothing).unwrap();
    let mut b = ip.bytes().unwrap();
    b[..16].copy_from_slice(b"SEGA SEGASATURN ");
    b[0x40..0x4A].copy_from_slice(b"E         ");
    b[0xE8..0xF8].copy_from_slice(&[0x06, 0x09, 0, 0, 0, 0, 0, 0, 0x06, 0, 0x40, 0, 0, 0, 0, 0]);
    let mut c = Console::new(None, Region::America);
    let d = saturn_core::disc::Disc::from_bytes(saturn_core::disc::build(&b, &[("FIRST.BIN", &p.bytes().unwrap())])).unwrap();
    assert_eq!(d.about.as_ref().unwrap().areas.trim(), "E");
    c.bus.cd.insert(Some(Arc::new(d)));
    c.power_cycle();
    assert_eq!((c.region, c.bus.vdp2.pal), (Region::Europe, true));
    c.bus.hurry = true;
    for _ in 0..200 {
        c.run_frame();
    }
    assert_eq!(c.bus.high[0x1_0000..0x1_0004], [0x06, 0x09, 0, 0]);
}

#[test]
fn the_cd_player() {
    // Twelve tracks of four seconds, so that there's one past 9.
    let d = std::env::temp_dir().join(format!("macsaturn-player-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("t.bin"), vec![0; 12 * 300 * 2352]).unwrap();
    let sheet: String = (0..12).map(|i| format!(" TRACK {:02} AUDIO\n  INDEX 01 00:{:02}:00\n", i + 1, i * 4)).collect();
    std::fs::write(d.join("t.cue"), format!("FILE \"t.bin\" BINARY\n{sheet}")).unwrap();
    let mut c = Console::new(None, Region::America);
    c.bus.cd.insert(Some(Arc::new(saturn_core::disc::Disc::open(&d.join("t.cue")).unwrap())));
    c.power_cycle();
    let words = |c: &Console| -> String { (0..17).map(|i| (c.bus.vdp2.vram[0x8000 + (21 * 64 + 12 + i) * 2 + 1] as u8 + 32) as char).collect() };
    let mut seen = std::collections::BTreeSet::new();
    for frame in 0..1500 {
        // On to the next every half a second, until the tenth.
        c.bus.smpc.ports[0].buttons = if (300..570).contains(&frame) && frame % 30 < 5 { 0x8000 } else { 0 };
        c.run_frame();
        if frame > 600 && frame % 20 == 0 {
            let at = c.bus.cd.fad as i32 - 150;
            let (track, second) = (at / 300 + 1, at % 300 / 75);
            // (It's a frame or two behind, so not just after a change.)
            if at % 75 > 8 && at < 3600 {
                assert_eq!(words(&c).trim(), format!("TRACK {track:02}  00:{second:02}"));
                seen.insert(track);
            }
        }
    }
    assert!(seen.contains(&10) && seen.contains(&11), "{seen:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
