//! The SMPC: a small computer that looks after the others. It switches the
//! second processor and the sound's on and off, changes the clock, keeps the
//! time, and reads the controllers.

use crate::state::{State, Sync};
use crate::sync_fields;

/// What's in a controller port.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
#[repr(u8)]
pub enum Device {
    Nothing,
    #[default]
    Pad,
    /// The 3D Control Pad, with its stick and triggers.
    Analogue,
    Mouse,
}
impl Device {
    pub fn new(n: u8) -> Device {
        [Device::Nothing, Device::Pad, Device::Analogue, Device::Mouse][n.min(3) as usize]
    }
    pub fn name(self) -> &'static str {
        ["none", "pad", "analogue", "mouse"][self as usize]
    }
    pub fn named(n: &str) -> Option<Device> {
        (0..4).map(Device::new).find(|d| d.name() == n)
    }
}
/// The buttons, from the bottom bit up: the first three do nothing.
pub const BUTTONS: [&str; 16] = ["", "", "", "l", "z", "y", "x", "r", "b", "c", "a", "start", "up", "down", "left", "right"];
pub const MOUSE_BUTTONS: [&str; 4] = ["left", "right", "middle", "start"];

#[derive(Clone, Copy)]
pub struct Port {
    pub device: Device,
    /// Down, by the bits above; or a mouse's.
    pub buttons: u16,
    /// Across, down, and the left and right triggers. 128's the middle of the first two.
    pub sticks: [u8; 4],
    /// How far a mouse has moved since it was last looked at.
    pub moved: [i32; 2],
}
impl Default for Port {
    fn default() -> Self {
        Port { device: Device::Pad, buttons: 0, sticks: [128, 128, 0, 0], moved: [0; 2] }
    }
}
impl Sync for Port {
    fn sync(&mut self, s: &mut State) {
        let mut d = self.device as u8;
        d.sync(s);
        self.device = Device::new(d);
        self.buttons.sync(s);
        self.sticks.sync(s);
        self.moved.sync(s);
    }
}
impl Port {
    fn buttons(&self) -> u16 {
        // (Up and down at once, or left and right, can't be done on the real thing.)
        let mut b = self.buttons;
        for pair in [0x3000, 0xC000] {
            if b & pair == pair {
                b &= !pair;
            }
        }
        !b | 7
    }
    /// What it sends: what it is, then how it is.
    fn report(&mut self, out: &mut Vec<u8>) {
        let [high, low] = self.buttons().to_be_bytes();
        match self.device {
            Device::Nothing => out.push(0xF0),
            Device::Pad => out.extend([0xF1, 0x02, high, low]),
            Device::Analogue => out.extend([0xF1, 0x16, high, low, self.sticks[0], self.sticks[1], self.sticks[3], self.sticks[2]]),
            Device::Mouse => {
                let [x, y] = self.moved.map(|v| v.clamp(-255, 255));
                self.moved = [0; 2];
                let flags = (y < 0) as u8 * 0x20 | (x < 0) as u8 * 0x10 | self.buttons as u8 & 15;
                out.extend([0xF1, 0xE3, flags, x as u8, y as u8]);
            }
        }
    }
    /// A pad as it is to a program that reads its wires itself.
    fn wires(&self, select: u8) -> u8 {
        if self.device != Device::Pad && self.device != Device::Analogue {
            return 0x7F;
        }
        let b = self.buttons();
        let four = match select & 0x60 { 0x60 => b & 8 | 4, 0x40 => b >> 8 & 15, 0x20 => b >> 12 & 15, _ => b >> 4 & 15 } as u8;
        select & 0x60 | 0x10 | four
    }
}

/// What it wants done that only the whole machine can.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Slave(bool),
    Sound(bool),
    Reset,
    /// To 352 dots a line, or 320.
    Clock(bool),
    Nmi,
}

#[derive(Default)]
pub struct Smpc {
    pub ireg: [u8; 7],
    pub oreg: [u8; 32],
    pub command: u8,
    pub sr: u8,
    pub sf: bool,
    pub due: u64,
    /// It's waiting to be told to go on with the controllers.
    more: bool,
    port_out: [u8; 2],
    ddr: [u8; 2],
    pub iosel: u8,
    pub exle: u8,
    pub ports: [Port; 2],
    /// Seconds since 1 January 1970 by the console's clock, when it was last looked at, and when that was.
    pub clock: u64,
    clock_at: u64,
    pub memory: [u8; 4],
    pub reset_off: bool,
    pub area: u8,
    /// Which processors are on, and the clock: for telling.
    pub sound: bool,
    pub wide: bool,
    /// Times a program's asked about the controllers.
    pub polls: u64,
}
sync_fields!(Smpc { ireg, oreg, command, sr, sf, due, more, port_out, ddr, iosel, exle, ports, clock, clock_at, memory, reset_off, area, sound, wide, polls });

impl Smpc {
    pub fn new(area: u8) -> Smpc {
        // (Three o'clock on the first of March 1997, unless it's told the time.)
        Smpc { due: u64::MAX, area, clock: 857_228_400, ..Default::default() }
    }
    pub fn reset(&mut self) {
        (self.sf, self.more, self.due, self.sr) = (false, false, u64::MAX, 0);
        (self.sound, self.wide) = (false, false);
    }

    pub fn read(&self, a: u32) -> u8 {
        match a & 0x7F {
            0x21..=0x5F if a & 1 != 0 => self.oreg[(a as usize & 0x7F) - 0x21 >> 1],
            0x61 => self.sr,
            0x63 => self.sf as u8,
            0x75 => self.wires(0),
            0x77 => self.wires(1),
            _ => 0,
        }
    }
    fn wires(&self, i: usize) -> u8 {
        let out = self.port_out[i];
        let v = match self.ddr[i] & 0x60 { 0x60 => self.ports[i].wires(out), 0x40 => self.ports[i].wires(out | 0x20), _ => 0x7F };
        out & self.ddr[i] | v & !self.ddr[i]
    }
    pub fn write(&mut self, a: u32, v: u8, now: u64) {
        match a & 0x7F {
            i @ (1 | 3 | 5 | 7 | 9 | 0xB | 0xD) => {
                self.ireg[i as usize >> 1] = v;
                if i == 1 && self.more {
                    if v & 0x40 != 0 {
                        self.more = false;
                        self.sr &= 0x0F;
                    } else if v & 0x80 != 0 {
                        self.sf = true;
                        self.due = now + 6000;
                    }
                }
            }
            0x1F => {
                self.command = v & 0x1F;
                self.more = false;
                // Switching clocks and resetting take milliseconds; the rest are quick.
                self.due = now + match self.command { 0xE | 0xF => 60_000, 0xD => 200_000, 0x10 => 7000, _ => 900 };
            }
            0x63 => self.sf = v & 1 != 0,
            0x75 => self.port_out[0] = v & 0x7F,
            0x77 => self.port_out[1] = v & 0x7F,
            0x79 => self.ddr[0] = v & 0x7F,
            0x7B => self.ddr[1] = v & 0x7F,
            0x7D => self.iosel = v,
            0x7F => self.exle = v,
            _ => {}
        }
    }

    /// Finishes a command. What's to be done about it, and whether it interrupts.
    pub fn finish(&mut self, now: u64, hz: u64) -> (Option<Act>, bool) {
        self.due = u64::MAX;
        self.sf = false;
        self.oreg[31] = self.command;
        if self.more {
            self.controllers();
            return (None, true);
        }
        let act = match self.command {
            2 => Some(Act::Slave(true)),
            3 => Some(Act::Slave(false)),
            6 => Some(Act::Sound(true)),
            7 => Some(Act::Sound(false)),
            0xD => Some(Act::Reset),
            0xE => Some(Act::Clock(true)),
            0xF => Some(Act::Clock(false)),
            0x18 => Some(Act::Nmi),
            0x10 => {
                if self.ireg[0] & 1 != 0 {
                    self.status(now, hz);
                } else if self.ireg[1] & 8 != 0 {
                    self.controllers();
                }
                return (None, true);
            }
            0x16 => {
                self.set_time(now);
                None
            }
            0x17 => {
                self.memory.copy_from_slice(&self.ireg[..4]);
                None
            }
            0x19 => { self.reset_off = false; None }
            0x1A => { self.reset_off = true; None }
            _ => None,
        };
        (act, false)
    }

    fn status(&mut self, now: u64, hz: u64) {
        self.tick(now, hz);
        let [y, month, d, weekday, h, m, s] = date(self.clock);
        let two = |v: u32| (v / 10 << 4 | v % 10) as u8;
        self.oreg[0] = 0x80 | (self.reset_off as u8) << 6;
        self.oreg[1..8].copy_from_slice(&[two(y / 100), two(y % 100), (weekday << 4 | month) as u8, two(d), two(h), two(m), two(s)]);
        self.oreg[8] = 0;
        self.oreg[9] = self.area;
        self.oreg[10] = 0x34 | (self.wide as u8) << 6 | 0xA | !self.sound as u8;
        self.oreg[11] = 0;
        self.oreg[12..16].copy_from_slice(&self.memory);
        self.more = self.ireg[1] & 8 != 0;
        self.sr = 0x4F | (self.more as u8) << 5;
    }
    fn controllers(&mut self) {
        let mut out = vec![];
        self.polls += 1;
        for i in 0..2 {
            // (Either port can be left out.)
            if self.ireg[1] >> (4 + i * 2) & 3 != 3 { self.ports[i].report(&mut out) }
        }
        out.resize(31, 0xF0);
        self.oreg[..31].copy_from_slice(&out);
        self.sr = 0xC0 | self.ireg[1] >> 4;
        self.more = false;
    }

    /// Brings its clock up to date.
    pub fn tick(&mut self, now: u64, hz: u64) {
        let s = now.saturating_sub(self.clock_at) / hz;
        self.clock += s;
        self.clock_at += s * hz;
    }
    /// The processors' clock has changed, or been set back.
    pub fn retime(&mut self, now: u64) {
        self.clock_at = now;
    }
    fn set_time(&mut self, now: u64) {
        let n = |i: usize| (self.ireg[i] >> 4) as u32 * 10 + (self.ireg[i] & 15) as u32;
        self.clock = seconds(n(0) * 100 + n(1), (self.ireg[2] & 15) as u32, n(3), n(4), n(5), n(6));
        self.clock_at = now;
    }
}

/// Year, month, day, day of the week, hour, minute and second.
pub fn date(t: u64) -> [u32; 7] {
    let days = (t / 86400) as i64;
    let s = (t % 86400) as u32;
    // (Counting years from March puts February's odd days at the end.)
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    [(yoe + era * 400 + (m <= 2) as i64) as u32, m as u32, d as u32, ((days + 4) % 7) as u32, s / 3600, s / 60 % 60, s % 60]
}
pub fn seconds(y: u32, m: u32, d: u32, h: u32, min: u32, s: u32) -> u64 {
    let y = y as i64 - (m <= 2) as i64;
    let era = y / 400;
    let yoe = y % 400;
    let doy = (153 * (m as i64 + if m > 2 { -3 } else { 9 }) + 2) / 5 + d as i64 - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    days.max(0) as u64 * 86400 + (h * 3600 + min * 60 + s) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date(857_228_400), [1997, 3, 1, 6, 15, 0, 0]);
        for t in [0, 951_782_399, 951_782_400, 1_709_164_800, 4_000_000_000] {
            let [y, m, d, _, h, min, s] = date(t);
            assert_eq!(seconds(y, m, d, h, min, s), t);
        }
    }

    #[test]
    fn asks_the_controllers() {
        let mut s = Smpc::new(4);
        s.ports[0].buttons = 0x0400 | 0x1000; // A and up
        s.ports[1] = Port { device: Device::Analogue, sticks: [10, 200, 30, 40], ..Default::default() };
        for (a, v) in [(1, 1), (3, 8), (5, 0xF0), (0x63, 1), (0x1F, 0x10)] {
            s.write(a, v, 0);
        }
        assert_eq!((s.read(0x63), s.due), (1, 7000));
        assert_eq!(s.finish(28_636_364 * 61 + 7000, 28_636_364), (None, true));
        assert_eq!((s.read(0x61), s.read(0x5F)), (0x6F, 0x10));
        assert_eq!((0..8).map(|i| s.read(0x21 + i * 2)).collect::<Vec<_>>(), [0x80, 0x19, 0x97, 0x63, 0x01, 0x15, 0x01, 0x01]);
        s.write(1, 0x80, 0);
        assert_eq!(s.finish(0, 1), (None, true));
        assert_eq!((0..13).map(|i| s.read(0x21 + i * 2)).collect::<Vec<_>>(), [0xF1, 2, 0xEB, 0xFF, 0xF1, 0x16, 0xFF, 0xFF, 10, 200, 40, 30, 0xF0]);
        // And by its wires.
        s.write(0x79, 0x60, 0);
        for (select, want) in [(0x60, 0x7C), (0x40, 0x5B), (0x20, 0x3E), (0, 0x1F)] {
            s.write(0x75, select, 0);
            assert_eq!(s.read(0x75), want, "{select:X}");
        }
    }
}
