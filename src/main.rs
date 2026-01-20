use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::pixels::Color;
use std::time::{Duration, Instant};

const SCREEN_WIDTH: u32 = 32;
const SCREEN_HEIGHT: u32 = 32;
const SCALE: u32 = 16;
const PROGRAM_START: u16 = 0x8000;
const FRAME_CYCLES: usize = 5_000;
const DISPLAY_START: u16 = 0x0200;
const INPUT_ADDR: u16 = 0x0010;

const FLAG_CARRY: u8 = 0b0000_0001;
const FLAG_ZERO: u8 = 0b0000_0010;
const FLAG_INTERRUPT_DISABLE: u8 = 0b0000_0100;
const FLAG_DECIMAL: u8 = 0b0000_1000;
const FLAG_BREAK: u8 = 0b0001_0000;
const FLAG_UNUSED: u8 = 0b0010_0000;
const FLAG_OVERFLOW: u8 = 0b0100_0000;
const FLAG_NEGATIVE: u8 = 0b1000_0000;

#[derive(Clone, Copy)]
enum AddressingMode {
    Immediate,
    ZeroPage,
    ZeroPageX,
    ZeroPageY,
    Absolute,
    AbsoluteX,
    AbsoluteY,
    Indirect,
    IndirectX,
    IndirectY,
    Relative,
    Accumulator,
    Implied,
}

struct Cpu6502 {
    a: u8,
    x: u8,
    y: u8,
    sp: u8,
    pc: u16,
    status: u8,
    memory: [u8; 65536],
}

impl Cpu6502 {
    fn new() -> Self {
        Self {
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFD,
            pc: 0,
            status: FLAG_UNUSED,
            memory: [0; 65536],
        }
    }

    fn reset(&mut self) {
        self.pc = self.read_u16(0xFFFC);
    }

    fn load_program(&mut self, program: &[u8], start: u16) {
        let start_usize = start as usize;
        self.memory[start_usize..start_usize + program.len()].copy_from_slice(program);
        self.write_u16(0xFFFC, start);
    }

    fn read(&self, addr: u16) -> u8 {
        self.memory[addr as usize]
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.memory[addr as usize] = value;
    }

    fn read_u16(&self, addr: u16) -> u16 {
        let lo = self.read(addr) as u16;
        let hi = self.read(addr.wrapping_add(1)) as u16;
        (hi << 8) | lo
    }

    fn write_u16(&mut self, addr: u16, value: u16) {
        let lo = (value & 0xFF) as u8;
        let hi = (value >> 8) as u8;
        self.write(addr, lo);
        self.write(addr.wrapping_add(1), hi);
    }

    fn push(&mut self, value: u8) {
        let addr = 0x0100 | self.sp as u16;
        self.write(addr, value);
        self.sp = self.sp.wrapping_sub(1);
    }

    fn pop(&mut self) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        let addr = 0x0100 | self.sp as u16;
        self.read(addr)
    }

    fn set_flag(&mut self, flag: u8, value: bool) {
        if value {
            self.status |= flag;
        } else {
            self.status &= !flag;
        }
    }

    fn get_flag(&self, flag: u8) -> bool {
        self.status & flag != 0
    }

    fn update_zn(&mut self, value: u8) {
        self.set_flag(FLAG_ZERO, value == 0);
        self.set_flag(FLAG_NEGATIVE, value & 0x80 != 0);
    }

    fn fetch_byte(&mut self) -> u8 {
        let value = self.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        value
    }

    fn fetch_word(&mut self) -> u16 {
        let lo = self.fetch_byte() as u16;
        let hi = self.fetch_byte() as u16;
        (hi << 8) | lo
    }

    fn get_operand_address(&mut self, mode: AddressingMode) -> u16 {
        match mode {
            AddressingMode::Immediate => {
                let addr = self.pc;
                self.pc = self.pc.wrapping_add(1);
                addr
            }
            AddressingMode::ZeroPage => self.fetch_byte() as u16,
            AddressingMode::ZeroPageX => {
                let base = self.fetch_byte();
                base.wrapping_add(self.x) as u16
            }
            AddressingMode::ZeroPageY => {
                let base = self.fetch_byte();
                base.wrapping_add(self.y) as u16
            }
            AddressingMode::Absolute => self.fetch_word(),
            AddressingMode::AbsoluteX => {
                let base = self.fetch_word();
                base.wrapping_add(self.x as u16)
            }
            AddressingMode::AbsoluteY => {
                let base = self.fetch_word();
                base.wrapping_add(self.y as u16)
            }
            AddressingMode::Indirect => {
                let addr = self.fetch_word();
                let lo = self.read(addr);
                let hi_addr = (addr & 0xFF00) | ((addr + 1) & 0x00FF);
                let hi = self.read(hi_addr);
                (hi as u16) << 8 | lo as u16
            }
            AddressingMode::IndirectX => {
                let base = self.fetch_byte().wrapping_add(self.x);
                let lo = self.read(base as u16);
                let hi = self.read(base.wrapping_add(1) as u16);
                (hi as u16) << 8 | lo as u16
            }
            AddressingMode::IndirectY => {
                let base = self.fetch_byte();
                let lo = self.read(base as u16);
                let hi = self.read(base.wrapping_add(1) as u16);
                ((hi as u16) << 8 | lo as u16).wrapping_add(self.y as u16)
            }
            AddressingMode::Relative => self.fetch_byte() as u16,
            AddressingMode::Accumulator | AddressingMode::Implied => 0,
        }
    }

    fn adc(&mut self, value: u8) {
        let carry_in = if self.get_flag(FLAG_CARRY) { 1 } else { 0 };
        let sum = self.a as u16 + value as u16 + carry_in as u16;
        let result = sum as u8;
        self.set_flag(FLAG_CARRY, sum > 0xFF);
        self.set_flag(
            FLAG_OVERFLOW,
            (self.a ^ result) & (value ^ result) & 0x80 != 0,
        );
        self.a = result;
        self.update_zn(self.a);
    }

    fn sbc(&mut self, value: u8) {
        let value = value ^ 0xFF;
        self.adc(value);
    }

    fn and(&mut self, value: u8) {
        self.a &= value;
        self.update_zn(self.a);
    }

    fn ora(&mut self, value: u8) {
        self.a |= value;
        self.update_zn(self.a);
    }

    fn eor(&mut self, value: u8) {
        self.a ^= value;
        self.update_zn(self.a);
    }

    fn compare(&mut self, register: u8, value: u8) {
        let result = register.wrapping_sub(value);
        self.set_flag(FLAG_CARRY, register >= value);
        self.update_zn(result);
    }

    fn asl_accumulator(&mut self) {
        let value = self.a;
        self.set_flag(FLAG_CARRY, value & 0x80 != 0);
        let result = value << 1;
        self.a = result;
        self.update_zn(self.a);
    }

    fn asl_memory(&mut self, addr: u16) {
        let value = self.read(addr);
        self.set_flag(FLAG_CARRY, value & 0x80 != 0);
        let result = value << 1;
        self.write(addr, result);
        self.update_zn(result);
    }

    fn lsr_accumulator(&mut self) {
        let value = self.a;
        self.set_flag(FLAG_CARRY, value & 0x01 != 0);
        let result = value >> 1;
        self.a = result;
        self.update_zn(self.a);
    }

    fn lsr_memory(&mut self, addr: u16) {
        let value = self.read(addr);
        self.set_flag(FLAG_CARRY, value & 0x01 != 0);
        let result = value >> 1;
        self.write(addr, result);
        self.update_zn(result);
    }

    fn rol_accumulator(&mut self) {
        let carry_in = if self.get_flag(FLAG_CARRY) { 1 } else { 0 };
        let value = self.a;
        self.set_flag(FLAG_CARRY, value & 0x80 != 0);
        let result = (value << 1) | carry_in;
        self.a = result;
        self.update_zn(self.a);
    }

    fn rol_memory(&mut self, addr: u16) {
        let carry_in = if self.get_flag(FLAG_CARRY) { 1 } else { 0 };
        let value = self.read(addr);
        self.set_flag(FLAG_CARRY, value & 0x80 != 0);
        let result = (value << 1) | carry_in;
        self.write(addr, result);
        self.update_zn(result);
    }

    fn ror_accumulator(&mut self) {
        let carry_in = if self.get_flag(FLAG_CARRY) { 1 } else { 0 };
        let value = self.a;
        self.set_flag(FLAG_CARRY, value & 0x01 != 0);
        let result = (value >> 1) | (carry_in << 7);
        self.a = result;
        self.update_zn(self.a);
    }

    fn ror_memory(&mut self, addr: u16) {
        let carry_in = if self.get_flag(FLAG_CARRY) { 1 } else { 0 };
        let value = self.read(addr);
        self.set_flag(FLAG_CARRY, value & 0x01 != 0);
        let result = (value >> 1) | (carry_in << 7);
        self.write(addr, result);
        self.update_zn(result);
    }

    fn branch(&mut self, condition: bool) {
        let offset = self.fetch_byte() as i8;
        if condition {
            self.pc = ((self.pc as i32) + (offset as i32)) as u16;
        }
    }

    fn step(&mut self) {
        let opcode = self.fetch_byte();
        match opcode {
            0x00 => {
                self.pc = self.pc.wrapping_add(1);
                self.push((self.pc >> 8) as u8);
                self.push(self.pc as u8);
                let status = self.status | FLAG_BREAK | FLAG_UNUSED;
                self.push(status);
                self.set_flag(FLAG_INTERRUPT_DISABLE, true);
                self.pc = self.read_u16(0xFFFE);
            }
            0x01 => {
                let addr = self.get_operand_address(AddressingMode::IndirectX);
                let value = self.read(addr);
                self.ora(value);
            }
            0x05 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr);
                self.ora(value);
            }
            0x06 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                self.asl_memory(addr);
            }
            0x08 => {
                let status = self.status | FLAG_BREAK | FLAG_UNUSED;
                self.push(status);
            }
            0x09 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                let value = self.read(addr);
                self.ora(value);
            }
            0x0A => self.asl_accumulator(),
            0x0D => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr);
                self.ora(value);
            }
            0x0E => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.asl_memory(addr);
            }
            0x10 => self.branch(!self.get_flag(FLAG_NEGATIVE)),
            0x11 => {
                let addr = self.get_operand_address(AddressingMode::IndirectY);
                let value = self.read(addr);
                self.ora(value);
            }
            0x15 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                let value = self.read(addr);
                self.ora(value);
            }
            0x16 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                self.asl_memory(addr);
            }
            0x18 => self.set_flag(FLAG_CARRY, false),
            0x19 => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteY);
                let value = self.read(addr);
                self.ora(value);
            }
            0x1D => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                let value = self.read(addr);
                self.ora(value);
            }
            0x1E => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                self.asl_memory(addr);
            }
            0x20 => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let pc = self.pc.wrapping_sub(1);
                self.push((pc >> 8) as u8);
                self.push(pc as u8);
                self.pc = addr;
            }
            0x21 => {
                let addr = self.get_operand_address(AddressingMode::IndirectX);
                let value = self.read(addr);
                self.and(value);
            }
            0x24 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr);
                self.set_flag(FLAG_ZERO, self.a & value == 0);
                self.set_flag(FLAG_NEGATIVE, value & 0x80 != 0);
                self.set_flag(FLAG_OVERFLOW, value & 0x40 != 0);
            }
            0x25 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr);
                self.and(value);
            }
            0x26 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                self.rol_memory(addr);
            }
            0x28 => {
                self.status = self.pop();
                self.status |= FLAG_UNUSED;
            }
            0x29 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                let value = self.read(addr);
                self.and(value);
            }
            0x2A => self.rol_accumulator(),
            0x2C => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr);
                self.set_flag(FLAG_ZERO, self.a & value == 0);
                self.set_flag(FLAG_NEGATIVE, value & 0x80 != 0);
                self.set_flag(FLAG_OVERFLOW, value & 0x40 != 0);
            }
            0x2D => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr);
                self.and(value);
            }
            0x2E => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.rol_memory(addr);
            }
            0x30 => self.branch(self.get_flag(FLAG_NEGATIVE)),
            0x31 => {
                let addr = self.get_operand_address(AddressingMode::IndirectY);
                let value = self.read(addr);
                self.and(value);
            }
            0x35 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                let value = self.read(addr);
                self.and(value);
            }
            0x36 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                self.rol_memory(addr);
            }
            0x38 => self.set_flag(FLAG_CARRY, true),
            0x39 => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteY);
                let value = self.read(addr);
                self.and(value);
            }
            0x3D => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                let value = self.read(addr);
                self.and(value);
            }
            0x3E => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                self.rol_memory(addr);
            }
            0x40 => {
                self.status = self.pop();
                self.status &= !FLAG_BREAK;
                self.status |= FLAG_UNUSED;
                let lo = self.pop() as u16;
                let hi = self.pop() as u16;
                self.pc = (hi << 8) | lo;
            }
            0x41 => {
                let addr = self.get_operand_address(AddressingMode::IndirectX);
                let value = self.read(addr);
                self.eor(value);
            }
            0x45 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr);
                self.eor(value);
            }
            0x46 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                self.lsr_memory(addr);
            }
            0x48 => self.push(self.a),
            0x49 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                let value = self.read(addr);
                self.eor(value);
            }
            0x4A => self.lsr_accumulator(),
            0x4C => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.pc = addr;
            }
            0x4D => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr);
                self.eor(value);
            }
            0x4E => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.lsr_memory(addr);
            }
            0x50 => self.branch(!self.get_flag(FLAG_OVERFLOW)),
            0x51 => {
                let addr = self.get_operand_address(AddressingMode::IndirectY);
                let value = self.read(addr);
                self.eor(value);
            }
            0x55 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                let value = self.read(addr);
                self.eor(value);
            }
            0x56 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                self.lsr_memory(addr);
            }
            0x58 => self.set_flag(FLAG_INTERRUPT_DISABLE, false),
            0x59 => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteY);
                let value = self.read(addr);
                self.eor(value);
            }
            0x5D => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                let value = self.read(addr);
                self.eor(value);
            }
            0x5E => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                self.lsr_memory(addr);
            }
            0x60 => {
                let lo = self.pop() as u16;
                let hi = self.pop() as u16;
                self.pc = (hi << 8) | lo;
                self.pc = self.pc.wrapping_add(1);
            }
            0x61 => {
                let addr = self.get_operand_address(AddressingMode::IndirectX);
                let value = self.read(addr);
                self.adc(value);
            }
            0x65 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr);
                self.adc(value);
            }
            0x66 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                self.ror_memory(addr);
            }
            0x68 => {
                self.a = self.pop();
                self.update_zn(self.a);
            }
            0x69 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                let value = self.read(addr);
                self.adc(value);
            }
            0x6A => self.ror_accumulator(),
            0x6C => {
                let addr = self.get_operand_address(AddressingMode::Indirect);
                self.pc = addr;
            }
            0x6D => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr);
                self.adc(value);
            }
            0x6E => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.ror_memory(addr);
            }
            0x70 => self.branch(self.get_flag(FLAG_OVERFLOW)),
            0x71 => {
                let addr = self.get_operand_address(AddressingMode::IndirectY);
                let value = self.read(addr);
                self.adc(value);
            }
            0x75 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                let value = self.read(addr);
                self.adc(value);
            }
            0x76 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                self.ror_memory(addr);
            }
            0x78 => self.set_flag(FLAG_INTERRUPT_DISABLE, true),
            0x79 => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteY);
                let value = self.read(addr);
                self.adc(value);
            }
            0x7D => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                let value = self.read(addr);
                self.adc(value);
            }
            0x7E => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                self.ror_memory(addr);
            }
            0x81 => {
                let addr = self.get_operand_address(AddressingMode::IndirectX);
                self.write(addr, self.a);
            }
            0x84 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                self.write(addr, self.y);
            }
            0x85 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                self.write(addr, self.a);
            }
            0x86 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                self.write(addr, self.x);
            }
            0x88 => {
                self.y = self.y.wrapping_sub(1);
                self.update_zn(self.y);
            }
            0x8A => {
                self.a = self.x;
                self.update_zn(self.a);
            }
            0x8C => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.write(addr, self.y);
            }
            0x8D => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.write(addr, self.a);
            }
            0x8E => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.write(addr, self.x);
            }
            0x90 => self.branch(!self.get_flag(FLAG_CARRY)),
            0x91 => {
                let addr = self.get_operand_address(AddressingMode::IndirectY);
                self.write(addr, self.a);
            }
            0x94 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                self.write(addr, self.y);
            }
            0x95 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                self.write(addr, self.a);
            }
            0x96 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageY);
                self.write(addr, self.x);
            }
            0x98 => {
                self.a = self.y;
                self.update_zn(self.a);
            }
            0x99 => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteY);
                self.write(addr, self.a);
            }
            0x9A => self.sp = self.x,
            0x9D => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                self.write(addr, self.a);
            }
            0xA0 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                self.y = self.read(addr);
                self.update_zn(self.y);
            }
            0xA1 => {
                let addr = self.get_operand_address(AddressingMode::IndirectX);
                self.a = self.read(addr);
                self.update_zn(self.a);
            }
            0xA2 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                self.x = self.read(addr);
                self.update_zn(self.x);
            }
            0xA4 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                self.y = self.read(addr);
                self.update_zn(self.y);
            }
            0xA5 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                self.a = self.read(addr);
                self.update_zn(self.a);
            }
            0xA6 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                self.x = self.read(addr);
                self.update_zn(self.x);
            }
            0xA8 => {
                self.y = self.a;
                self.update_zn(self.y);
            }
            0xA9 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                self.a = self.read(addr);
                self.update_zn(self.a);
            }
            0xAA => {
                self.x = self.a;
                self.update_zn(self.x);
            }
            0xAC => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.y = self.read(addr);
                self.update_zn(self.y);
            }
            0xAD => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.a = self.read(addr);
                self.update_zn(self.a);
            }
            0xAE => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                self.x = self.read(addr);
                self.update_zn(self.x);
            }
            0xB0 => self.branch(self.get_flag(FLAG_CARRY)),
            0xB1 => {
                let addr = self.get_operand_address(AddressingMode::IndirectY);
                self.a = self.read(addr);
                self.update_zn(self.a);
            }
            0xB4 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                self.y = self.read(addr);
                self.update_zn(self.y);
            }
            0xB5 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                self.a = self.read(addr);
                self.update_zn(self.a);
            }
            0xB6 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageY);
                self.x = self.read(addr);
                self.update_zn(self.x);
            }
            0xB8 => self.set_flag(FLAG_OVERFLOW, false),
            0xB9 => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteY);
                self.a = self.read(addr);
                self.update_zn(self.a);
            }
            0xBA => {
                self.x = self.sp;
                self.update_zn(self.x);
            }
            0xBC => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                self.y = self.read(addr);
                self.update_zn(self.y);
            }
            0xBD => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                self.a = self.read(addr);
                self.update_zn(self.a);
            }
            0xBE => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteY);
                self.x = self.read(addr);
                self.update_zn(self.x);
            }
            0xC0 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                let value = self.read(addr);
                self.compare(self.y, value);
            }
            0xC1 => {
                let addr = self.get_operand_address(AddressingMode::IndirectX);
                let value = self.read(addr);
                self.compare(self.a, value);
            }
            0xC4 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr);
                self.compare(self.y, value);
            }
            0xC5 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr);
                self.compare(self.a, value);
            }
            0xC6 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr).wrapping_sub(1);
                self.write(addr, value);
                self.update_zn(value);
            }
            0xC8 => {
                self.y = self.y.wrapping_add(1);
                self.update_zn(self.y);
            }
            0xC9 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                let value = self.read(addr);
                self.compare(self.a, value);
            }
            0xCA => {
                self.x = self.x.wrapping_sub(1);
                self.update_zn(self.x);
            }
            0xCC => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr);
                self.compare(self.y, value);
            }
            0xCD => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr);
                self.compare(self.a, value);
            }
            0xCE => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr).wrapping_sub(1);
                self.write(addr, value);
                self.update_zn(value);
            }
            0xD0 => self.branch(!self.get_flag(FLAG_ZERO)),
            0xD1 => {
                let addr = self.get_operand_address(AddressingMode::IndirectY);
                let value = self.read(addr);
                self.compare(self.a, value);
            }
            0xD5 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                let value = self.read(addr);
                self.compare(self.a, value);
            }
            0xD6 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                let value = self.read(addr).wrapping_sub(1);
                self.write(addr, value);
                self.update_zn(value);
            }
            0xD8 => self.set_flag(FLAG_DECIMAL, false),
            0xD9 => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteY);
                let value = self.read(addr);
                self.compare(self.a, value);
            }
            0xDD => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                let value = self.read(addr);
                self.compare(self.a, value);
            }
            0xDE => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                let value = self.read(addr).wrapping_sub(1);
                self.write(addr, value);
                self.update_zn(value);
            }
            0xE0 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                let value = self.read(addr);
                self.compare(self.x, value);
            }
            0xE1 => {
                let addr = self.get_operand_address(AddressingMode::IndirectX);
                let value = self.read(addr);
                self.sbc(value);
            }
            0xE4 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr);
                self.compare(self.x, value);
            }
            0xE5 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr);
                self.sbc(value);
            }
            0xE6 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPage);
                let value = self.read(addr).wrapping_add(1);
                self.write(addr, value);
                self.update_zn(value);
            }
            0xE8 => {
                self.x = self.x.wrapping_add(1);
                self.update_zn(self.x);
            }
            0xE9 => {
                let addr = self.get_operand_address(AddressingMode::Immediate);
                let value = self.read(addr);
                self.sbc(value);
            }
            0xEA => {}
            0xEC => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr);
                self.compare(self.x, value);
            }
            0xED => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr);
                self.sbc(value);
            }
            0xEE => {
                let addr = self.get_operand_address(AddressingMode::Absolute);
                let value = self.read(addr).wrapping_add(1);
                self.write(addr, value);
                self.update_zn(value);
            }
            0xF0 => self.branch(self.get_flag(FLAG_ZERO)),
            0xF1 => {
                let addr = self.get_operand_address(AddressingMode::IndirectY);
                let value = self.read(addr);
                self.sbc(value);
            }
            0xF5 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                let value = self.read(addr);
                self.sbc(value);
            }
            0xF6 => {
                let addr = self.get_operand_address(AddressingMode::ZeroPageX);
                let value = self.read(addr).wrapping_add(1);
                self.write(addr, value);
                self.update_zn(value);
            }
            0xF8 => self.set_flag(FLAG_DECIMAL, true),
            0xF9 => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteY);
                let value = self.read(addr);
                self.sbc(value);
            }
            0xFD => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                let value = self.read(addr);
                self.sbc(value);
            }
            0xFE => {
                let addr = self.get_operand_address(AddressingMode::AbsoluteX);
                let value = self.read(addr).wrapping_add(1);
                self.write(addr, value);
                self.update_zn(value);
            }
            _ => {
                // Undocumented opcodes are treated as NOP in this simplified emulator.
            }
        }
    }
}

fn load_game_program() -> Vec<u8> {
    vec![
        0xA2, 0xFF, 0x9A, 0xA9, 0x1C, 0x85, 0x00, 0xA9, 0x00, 0x85, 0x01, 0xA9,
        0x1F, 0x85, 0x02, 0x20, 0x20, 0x80, 0x20, 0x34, 0x80, 0x20, 0x80, 0x80,
        0x4C, 0x0F, 0x80, 0xA9, 0x00, 0xA0, 0x00, 0x99, 0x00, 0x02, 0x99, 0x00,
        0x03, 0x99, 0x00, 0x04, 0x99, 0x00, 0x05, 0xC8, 0xD0, 0xF1, 0x60, 0xA0,
        0x00, 0xA9, 0x01, 0x99, 0x80, 0x03, 0xC8, 0xC0, 0x20, 0xD0, 0xF6, 0xA5,
        0x00, 0x0A, 0x0A, 0x0A, 0x0A, 0x0A, 0x85, 0x05, 0xA9, 0x00, 0x85, 0x06,
        0xA9, 0x02, 0x85, 0x07, 0xA5, 0x06, 0x18, 0x65, 0x05, 0x85, 0x06, 0xA5,
        0x07, 0x69, 0x00, 0x85, 0x07, 0xA0, 0x00, 0xA9, 0x01, 0x91, 0x06, 0xA9,
        0x80, 0x85, 0x06, 0xA9, 0x05, 0x85, 0x07, 0xA5, 0x02, 0x18, 0x65, 0x06,
        0x85, 0x06, 0xA5, 0x07, 0x69, 0x00, 0x85, 0x07, 0xA0, 0x00, 0xA9, 0x01,
        0x91, 0x06, 0x60, 0xA5, 0x10, 0xF0, 0x0A, 0xA5, 0x00, 0xC9, 0x1C, 0xD0,
        0x04, 0xA9, 0xFC, 0x85, 0x01, 0xA5, 0x01, 0x18, 0x69, 0x01, 0x85, 0x01,
        0xA5, 0x00, 0x18, 0x65, 0x01, 0x85, 0x00, 0xC9, 0x1C, 0x90, 0x08, 0xA9,
        0x1C, 0x85, 0x00, 0xA9, 0x00, 0x85, 0x01, 0xA5, 0x02, 0x38, 0xE9, 0x01,
        0x85, 0x02, 0x10, 0x04, 0xA9, 0x1F, 0x85, 0x02, 0xA5, 0x02, 0xC9, 0x04,
        0xD0, 0x08, 0xA5, 0x00, 0xC9, 0x1C, 0xD0, 0x02, 0xA9, 0x1F, 0x85, 0x02,
        0x60,
    ]
}

fn main() {
    let sdl_context = sdl2::init().expect("SDL2 init failed");
    let video = sdl_context.video().expect("Video subsystem init failed");
    let window = video
        .window(
            "6502 Runner",
            SCREEN_WIDTH * SCALE,
            SCREEN_HEIGHT * SCALE,
        )
        .position_centered()
        .build()
        .expect("Window creation failed");
    let mut canvas = window.into_canvas().present_vsync().build().expect("Canvas failed");
    canvas
        .set_logical_size(SCREEN_WIDTH, SCREEN_HEIGHT)
        .expect("Logical size failed");

    let mut cpu = Cpu6502::new();
    cpu.load_program(&load_game_program(), PROGRAM_START);
    cpu.reset();

    let mut event_pump = sdl_context.event_pump().expect("Event pump failed");
    let mut last_frame = Instant::now();

    'running: loop {
        for event in event_pump.poll_iter() {
            match event {
                Event::Quit { .. } => break 'running,
                Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    ..
                } => break 'running,
                _ => {}
            }
        }

        let jump_pressed = event_pump
            .keyboard_state()
            .is_scancode_pressed(sdl2::keyboard::Scancode::Space);
        cpu.write(INPUT_ADDR, if jump_pressed { 1 } else { 0 });

        for _ in 0..FRAME_CYCLES {
            cpu.step();
        }

        canvas.set_draw_color(Color::RGB(0, 0, 0));
        canvas.clear();
        canvas.set_draw_color(Color::RGB(255, 255, 255));

        for y in 0..SCREEN_HEIGHT {
            for x in 0..SCREEN_WIDTH {
                let idx = DISPLAY_START as usize + (y * SCREEN_WIDTH + x) as usize;
                if cpu.memory[idx] != 0 {
                    let _ = canvas.draw_point((x as i32, y as i32));
                }
            }
        }

        canvas.present();

        let elapsed = last_frame.elapsed();
        if elapsed < Duration::from_millis(16) {
            std::thread::sleep(Duration::from_millis(16) - elapsed);
        }
        last_frame = Instant::now();
    }
}
