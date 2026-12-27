//! The whole machine, and how its processors take turns.
//!
//! The two SH-2s go a few clocks at a time, one after the other, so that
//! what one tells the other gets there soon. Where each turn ends depends only
//! on the machine itself and never on how far it was asked to run, so that
//! going one instruction at a time comes to exactly the same as running.

use crate::bus::{Bus, CartKind};
use crate::disc::{Disc, Region};
use crate::sh2::Sh2;
use crate::smpc::Act;
use crate::state::{State, Sync};
use std::sync::Arc;

/// Clocks a second as the outside sees it. The machine's own clock changes with its picture and its region; this doesn't.
pub const HZ: u64 = 28_636_364;
/// How long each processor goes for in turn.
const SLICE: u64 = 32;

pub struct Console {
    pub master: Sh2,
    pub slave: Sh2,
    pub bus: Bus,
    pub now: u64,
    pub slave_on: bool,
    /// Whose turn it is: nobody's yet, the first's, the second's; and when it ends.
    turn: u8,
    end: u64,
    /// When the clock last changed: by its own time, and by the outside's.
    base: (u64, u64),
    /// What was asked for, if it was: otherwise it goes by the disc.
    /// Someone's own BIOS. (Programs that aren't on a disc start with ours all the same: it's the one that can.)
    pub own: Option<Arc<Vec<u8>>>,
    pub wanted: Option<Region>,
    pub region: Region,
}

const MAGIC: &[u8; 8] = b"SATURN01";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stop {
    Done,
    Frame,
    Debugger,
}

/// A place in time that's exact: the turn, whose part of it, and how many instructions there have been.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Moment {
    pub now: u64,
    pub turn: u8,
    pub count: u64,
}

/// Who's just done something.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Who {
    Master,
    Slave,
    Nobody,
}

impl Sync for Console {
    fn sync(&mut self, s: &mut State) {
        self.master.sync(s);
        self.slave.sync(s);
        self.bus.sync(s);
        self.now.sync(s);
        self.slave_on.sync(s);
        self.turn.sync(s);
        self.end.sync(s);
        self.base.sync(s);
    }
}

/// Which BIOS a state's with, without saying anything of what's in it.
fn hash(b: &[u8]) -> u32 {
    b.iter().fold(0x811C_9DC5u32, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193))
}

impl Console {
    /// Switched on. Without a BIOS it's given our own.
    pub fn new(bios: Option<Vec<u8>>, region: Region) -> Console {
        let ours = bios.is_none();
        let own = bios.map(Arc::new);
        let mut bus = Bus::new(own.as_ref().map_or_else(|| crate::bios::rom().to_vec(), |b| b.to_vec()), region.code(), region.pal());
        bus.ours = ours;
        let mut c = Console { master: Sh2::new(false), slave: Sh2::new(true), bus, now: 0, slave_on: false, turn: 0, end: 0, base: (0, 0), wanted: None, own, region };
        c.bus.cd.reset(0);
        c.master.reset(&mut c.bus, 0);
        c
    }
    /// Ours, or their own if they've given one.
    fn use_bios(&mut self, ours: bool) {
        let own = self.own.as_ref().filter(|_| !ours);
        self.bus.ours = own.is_none();
        self.bus.bios = own.map_or_else(|| crate::bios::rom().to_vec(), |b| b.to_vec());
    }
    /// Off and on again. What's in backup memory stays, and so does the disc.
    pub fn power_cycle(&mut self) {
        let region = self.wanted.or_else(|| self.disc().and_then(|d| d.about.as_ref()).map(|a| a.region(Region::America))).unwrap_or(Region::America);
        let b = &mut self.bus;
        let mut c = Console::new(None, region);
        c.own = self.own.take();
        c.use_bios(b.program.is_some());
        c.bus.backup = std::mem::take(&mut b.backup);
        c.bus.backup_writes = b.backup_writes;
        c.bus.cart_writes = b.cart_writes;
        let kept = (b.cart_kind == CartKind::Backup).then(|| std::mem::take(&mut b.cart));
        c.bus.set_cart(b.cart_kind, kept);
        c.bus.program = b.program.take();
        c.bus.hurry = b.hurry;
        c.bus.cd.speed = b.cd.speed;
        c.bus.cd.insert(b.cd.disc.take());
        c.bus.cd.reset(0);
        c.bus.vdp2.hidden = b.vdp2.hidden;
        c.bus.scsp.chip.muted = b.scsp.chip.muted;
        c.bus.scsp.chip.no_cd = b.scsp.chip.no_cd;
        for (to, from) in c.bus.smpc.ports.iter_mut().zip(b.smpc.ports) {
            *to = from;
        }
        c.wanted = self.wanted;
        c.master = Sh2::new(false);
        c.master.reset(&mut c.bus, 0);
        *self = c;
    }
    pub fn disc(&self) -> Option<&Arc<Disc>> {
        self.bus.cd.disc.as_ref()
    }
    pub fn insert_disc(&mut self, d: Option<Arc<Disc>>) {
        if self.bus.cd.disc.is_some() {
            self.bus.cd.open();
        }
        self.bus.cd.insert(d);
        self.bus.plan();
    }
    pub fn bios_name(&self) -> String {
        if self.bus.ours { "MacSaturn’s own".into() } else { crate::bios::name(&self.bus.bios) }
    }

    /// The time the outside knows.
    pub fn time(&self) -> u64 {
        self.outside(self.now)
    }
    pub fn outside(&self, now: u64) -> u64 {
        self.base.1 + (now.saturating_sub(self.base.0) as u128 * HZ as u128 / self.bus.hz as u128) as u64
    }
    /// And its own, for one of the outside's.
    fn inside(&self, t: u64) -> u64 {
        self.base.0 + (t.saturating_sub(self.base.1) as u128 * self.bus.hz as u128).div_ceil(HZ as u128) as u64
    }
    /// How many instructions there have been, and interrupts: a place in time that's exact.
    pub fn position(&self) -> u64 {
        [&self.master, &self.slave].iter().map(|c| c.instructions + c.interrupts + c.crashes).sum()
    }
    pub fn moment(&self) -> Moment {
        Moment { now: self.now, turn: self.turn, count: self.position() }
    }
    pub fn seconds(&self) -> f64 {
        self.time() as f64 / HZ as f64
    }
    pub fn cpu(&self, slave: bool) -> &Sh2 {
        if slave { &self.slave } else { &self.master }
    }
    pub fn cpu_mut(&mut self, slave: bool) -> &mut Sh2 {
        if slave { &mut self.slave } else { &mut self.master }
    }

    /// The reset button: everything but the memory, and the CD.
    pub fn reset(&mut self) {
        let now = self.now;
        self.bus.smpc.reset();
        self.power_down(false);
        self.bus.cd.reset(now);
        self.master.reset(&mut self.bus, now);
    }
    /// What changing the clock, and resetting, do to everything else.
    fn power_down(&mut self, wide: bool) {
        self.base = (self.now, self.time());
        self.slave_on = false;
        self.bus.clock(wide);
        self.bus.reset(self.now);
        let b = &mut self.bus;
        (b.line_at, b.y, b.hblank) = (self.now, 0, false);
        b.set_sound_clock(self.now);
        b.smpc.retime(self.now);
        b.vdp2.frame();
        b.plan();
        (self.turn, self.end) = (0, self.now);
    }
    fn act(&mut self, a: Act) {
        match a {
            Act::Slave(true) => {
                self.slave_on = true;
                self.slave.reset(&mut self.bus, self.now);
            }
            Act::Slave(false) => self.slave_on = false,
            Act::Sound(on) => {
                self.bus.sound(self.now);
                self.bus.smpc.sound = on;
                self.bus.scsp.power(on);
            }
            Act::Nmi => self.master.raise_nmi(),
            Act::Reset => self.reset(),
            Act::Clock(wide) => {
                self.power_down(wide);
                self.master.raise_nmi();
            }
        }
    }

    /// The start of a turn: what's due, and who's been told what.
    #[inline(always)]
    fn begin(&mut self) {
        if self.now >= self.bus.next {
            self.bus.run_events(self.now);
        }
        if self.bus.attend {
            self.news();
        }
        self.end = (self.now + SLICE).min(self.bus.next.max(self.now + 1));
    }
    #[inline(never)]
    fn news(&mut self) {
        while !self.bus.acts.is_empty() {
            let a = self.bus.acts.remove(0);
            self.act(a);
        }
        self.bus.attend = false;
        if std::mem::take(&mut self.bus.called[0]) {
            self.master.capture(self.now);
        }
        if std::mem::take(&mut self.bus.called[1]) {
            self.slave.capture(self.now);
        }
        self.master.attend();
        self.slave.attend();
    }

    /// A whole turn for everybody.
    #[inline(always)]
    fn go_round(&mut self) {
        self.begin();
        let end = self.end;
        self.master.run(&mut self.bus, end);
        if self.master.chip.dma_running() {
            self.master.run_dma(&mut self.bus, end);
        }
        if self.slave_on {
            self.slave.run(&mut self.bus, end);
            if self.slave.chip.dma_running() {
                self.slave.run_dma(&mut self.bus, end);
            }
        }
        self.now = end;
    }

    /// One instruction, of whoever's turn it is; or nobody's, when it's changing over.
    #[inline(always)]
    pub fn step(&mut self) -> Who {
        match self.next() {
            Who::Master => {
                self.master.step(&mut self.bus, self.end);
                return Who::Master;
            }
            Who::Slave => {
                self.slave.step(&mut self.bus, self.end);
                return Who::Slave;
            }
            Who::Nobody => {}
        }
        match self.turn {
            0 => {
                self.begin();
                self.turn = 1;
            }
            1 => {
                self.dma(false);
                self.turn = 2;
            }
            _ => {
                if self.slave_on {
                    self.dma(true);
                }
                self.now = self.end;
                self.turn = 0;
            }
        }
        Who::Nobody
    }
    /// Goes on to where somebody's about to do something.
    pub fn settle(&mut self) {
        while self.next() == Who::Nobody {
            self.step();
        }
    }
    fn dma(&mut self, slave: bool) {
        let cpu = if slave { &mut self.slave } else { &mut self.master };
        if cpu.chip.dma_running() {
            self.bus.who = "DMA";
            cpu.run_dma(&mut self.bus, self.end);
            self.bus.who = "";
        }
    }
    /// Who'd be next to do something, and whether they're about to. For a debugger, before it does it.
    #[inline(always)]
    pub fn next(&self) -> Who {
        if self.turn == 1 && self.master.now < self.end {
            Who::Master
        } else if self.turn == 2 && self.slave_on && self.slave.now < self.end {
            Who::Slave
        } else {
            Who::Nobody
        }
    }

    /// Runs to a time by the outside's clock, or to the end of a picture if that's sooner.
    pub fn run(&mut self, until: u64) -> Stop {
        let frames = self.bus.frames;
        while self.turn != 0 {
            self.step();
        }
        let mut hz = self.bus.hz;
        let mut to = self.inside(until);
        while self.now < to {
            self.go_round();
            if self.bus.frames != frames {
                return Stop::Frame;
            }
            if self.bus.hz != hz {
                hz = self.bus.hz;
                to = self.inside(until);
            }
        }
        Stop::Done
    }
    /// Turns that nobody needs to watch, up to one of its own times.
    pub fn hasten(&mut self, to: u64) {
        while self.turn != 0 {
            self.step();
        }
        while self.now < to {
            self.go_round();
        }
    }
    pub fn run_frame(&mut self) {
        self.run(u64::MAX / 256);
    }

    // MARK: Save states

    fn bios_check(&self) -> u32 {
        if self.bus.ours { 0 } else { hash(&self.bus.bios) }
    }
    /// Everything but the BIOS, the disc, and a program that's waiting to start.
    pub fn save_state(&mut self) -> Vec<u8> {
        let mut s = State::saver();
        s.bytes(&mut MAGIC.clone());
        self.bios_check().sync(&mut s);
        (self.region as u8).sync(&mut s);
        (self.bus.cart_kind as u8).sync(&mut s);
        self.sync(&mut s);
        s.finish()
    }
    /// Goes back to a saved state. If it can't, the machine's as it was.
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let mut magic = [0u8; 8];
        let (mut check, mut region, mut cart) = (0u32, 0u8, 0u8);
        let mut s = State::loader(data);
        s.bytes(&mut magic);
        check.sync(&mut s);
        region.sync(&mut s);
        cart.sync(&mut s);
        if &magic != MAGIC {
            return Err(if magic[..6] == MAGIC[..6] { "This state is from a different version of MacSaturn.".into() } else { "This isn’t a MacSaturn state.".into() });
        }
        if check != 0 && self.own.as_ref().is_none_or(|b| hash(b) != check) {
            return Err("This state was saved with a different BIOS.".into());
        }
        let before = self.save_state();
        let ours = self.bus.ours;
        if ours != (check == 0) {
            self.use_bios(check == 0);
        }
        let was = (self.region, self.bus.cart_kind);
        let put = |c: &mut Console, r: Region, k: CartKind| {
            c.region = r;
            c.bus.vdp2.pal = r.pal();
            if k != c.bus.cart_kind {
                c.bus.set_cart(k, None);
            }
        };
        let kinds = [CartKind::Nothing, CartKind::Backup, CartKind::Ram1, CartKind::Ram4];
        put(self, Region::ALL[region as usize % 3], kinds[cart as usize & 3]);
        self.sync(&mut s);
        if !s.complete() {
            put(self, was.0, was.1);
            self.use_bios(ours);
            self.sync(&mut State::loader(&before[14..]));
            return Err("This state is damaged.".into());
        }
        Ok(())
    }

    /// Takes the sound made since last time.
    pub fn take_audio(&mut self, into: &mut Vec<i16>) {
        into.extend(self.bus.scsp.out.drain(..).flatten());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that has both processors busy, with interrupts, DMA and sound going on.
    pub fn busy() -> Console {
        let mut c = Console::new(None, Region::America);
        let p = crate::asm::assemble(include_str!("../tests/busy.s"), "busy.s", crate::asm::PROGRAM, false, &crate::expr::Nothing).unwrap();
        c.bus.program = Some(Arc::new(crate::bios::Loaded { parts: vec![(p.at, p.bytes().unwrap())], start: p.start() }));
        c
    }

    #[test]
    fn stepping_and_running_are_the_same() {
        let (mut a, mut b) = (busy(), busy());
        for f in 0..12 {
            a.run_frame();
            let frames = b.bus.frames;
            while b.bus.frames == frames || b.turn != 0 {
                b.step();
            }
            assert_eq!(a.moment(), b.moment(), "{f}");
            assert!(a.save_state() == b.save_state(), "{f}");
        }
        let count = |c: &Console, a: u32| u32::from_be_bytes(c.bus.high[a as usize & 0xF_FFFF..][..4].try_into().unwrap());
        assert!(count(&a, 0x0601_0000) > 5 && count(&a, 0x0601_0004) > 1000, "{} {}", count(&a, 0x0601_0000), count(&a, 0x0601_0004));
        assert!(a.slave.interrupts > 100 && a.master.crashes + a.slave.crashes == 0);
    }

    #[test]
    fn a_state_goes_on_the_same() {
        let mut a = busy();
        (0..7).for_each(|_| a.run_frame());
        let s = a.save_state();
        let mut b = Console::new(None, Region::Europe);
        b.load_state(&s).unwrap();
        assert!(b.save_state() == s);
        a.bus.scsp.out.clear();
        for _ in 0..5 {
            a.run_frame();
            b.run_frame();
        }
        assert!(a.save_state() == b.save_state() && a.bus.vdp2.picture == b.bus.vdp2.picture && a.bus.scsp.out == b.bus.scsp.out);
        assert!(b.load_state(&s[..s.len() - 9]).is_err() && b.load_state(b"nonsense").is_err());
        assert!(a.save_state() == b.save_state());
    }
}
