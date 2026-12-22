//! just enough ARM decoding to follow control flow
//! anything that doesn't change where execution goes (or point at data in the code) is just Other

/// cond field value for always
pub const ALWAYS: u32 = 0xE;
const PC: u32 = 15;
const LR: u32 = 14;
const SP: u32 = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// b or bl to a known address
    Branch { target: u32, link: bool },
    /// blx to a known addr, flips between ARM and Thumb
    CallOtherMode { target: u32 },
    /// bx or blx thru a reg
    BranchRegister { register: u32, link: bool },
    /// bx lr, pop w/ pc, mov pc lr and friends
    Return,
    /// add pc, pc, rm lsl 2, then a table of branches
    JumpTable,
    /// ldr pc, [pc, rm lsl 2], then a table of addrs
    AddressTable { index: u32 },
    /// any other write to pc we can't know statically
    IndirectJump,
    /// ldr pc from a literal, its value is the target
    LoadPcLiteral { literal: u32 },
    /// a load from a literal pool inside the code
    LiteralLoad { literal: u32, size: u32 },
    Svc,
    /// an encoding that can't be code, so whatever path got here is wrong
    Undefined,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction {
    pub condition: u32,
    pub flow: Flow,
}

impl Instruction {
    pub fn is_conditional(self) -> bool {
        self.condition != ALWAYS
    }
}

/// reg and imm of cmp rn, imm, used to size switch tables
pub fn compare_immediate(word: u32) -> Option<(u32, u32)> {
    if word & 0x0FF0_F000 != 0x0350_0000 {
        return None;
    }
    let rotate = ((word >> 8) & 0xF) * 2;
    Some(((word >> 16) & 0xF, (word & 0xFF).rotate_right(rotate)))
}

fn sign_extend_24(value: u32) -> i32 {
    ((value << 8) as i32) >> 8
}

pub fn decode(word: u32, address: u32) -> Instruction {
    let condition = word >> 28;
    let pc = address.wrapping_add(8);
    let rd = (word >> 12) & 0xF;
    let rn = (word >> 16) & 0xF;

    let flow = if condition == 0xF {
        unconditional(word, pc)
    } else if word & 0x0FF0_00F0 == 0x07F0_00F0 {
        Flow::Undefined
    } else if word & 0x0E00_0000 == 0x0A00_0000 {
        let offset = sign_extend_24(word & 0x00FF_FFFF) << 2;
        Flow::Branch { target: pc.wrapping_add(offset as u32), link: word & (1 << 24) != 0 }
    } else if word & 0x0FFF_FFD0 == 0x012F_FF10 {
        let register = word & 0xF;
        let link = word & (1 << 5) != 0;
        if register == LR && !link {
            Flow::Return
        } else {
            Flow::BranchRegister { register, link }
        }
    } else if word & 0x0F00_0000 == 0x0F00_0000 {
        Flow::Svc
    } else if word & 0x0E00_0010 == 0x0600_0010 {
        media(word)
    } else if word & 0x0C00_0000 == 0x0400_0000 {
        single_transfer(word, pc, rd, rn)
    } else if word & 0x0E00_0000 == 0x0800_0000 {
        let load = word & (1 << 20) != 0;
        let writeback = word & (1 << 21) != 0;
        if word & (1 << 22) != 0 || word & 0xFFFF == 0 || (rn == PC && writeback) {
            Flow::Undefined
        } else if load && word & (1 << 15) != 0 {
            if rn == SP { Flow::Return } else { Flow::IndirectJump }
        } else {
            Flow::Other
        }
    } else if (word >> 25) & 7 == 0b110 {
        vfp_load_store(word, pc, rd, rn)
    } else if (word >> 25) & 7 == 0b111 {
        if word & (1 << 24) != 0 {
            Flow::Svc
        } else if word & 0x10 != 0 {
            coprocessor_register(word, rd)
        } else {
            vfp_cdp(word)
        }
    } else if word & 0x0C00_0000 == 0 {
        data_processing(word, pc, rd, rn)
    } else {
        Flow::Other
    };
    Instruction { condition, flow }
}

fn unconditional(word: u32, pc: u32) -> Flow {
    let rd = (word >> 12) & 0xF;
    let rn = (word >> 16) & 0xF;
    if word & 0x0E00_0000 == 0x0A00_0000 {
        let half = (word >> 24) & 1;
        let offset = (sign_extend_24(word & 0x00FF_FFFF) << 2) + (half << 1) as i32;
        return Flow::CallOtherMode { target: pc.wrapping_add(offset as u32) };
    }
    if word & 0x0FF0_00F0 == 0x0570_0010 {
        return Flow::Other;
    }
    match (word >> 25) & 7 {
        0b000 => {
            if (word >> 20) & 0xFF == 0x10 && word & (1 << 16) == 0 && (word >> 17) & 7 != 0 {
                Flow::Undefined
            } else {
                Flow::Other
            }
        }
        0b010 | 0b011 => {
            if word & 0x0FF0_00F0 == 0x07F0_00F0 { Flow::Undefined } else { Flow::Other }
        }
        0b110 => vfp_load_store(word, pc, rd, rn),
        0b111 if word & (1 << 24) == 0 => {
            if word & 0x10 != 0 {
                coprocessor_register(word, rd)
            } else {
                vfp_cdp(word)
            }
        }
        _ => Flow::Undefined,
    }
}

fn vfp_load_store(word: u32, pc: u32, rd: u32, rn: u32) -> Flow {
    if !matches!((word >> 8) & 0xF, 10 | 11) {
        return Flow::Undefined;
    }
    if (word >> 21) & 0x7F == 0b110_0010 {
        return if rd == PC || rn == PC { Flow::Undefined } else { Flow::Other };
    }
    let pre = word & (1 << 24) != 0;
    let writeback = word & (1 << 21) != 0;
    let load = word & (1 << 20) != 0;
    if writeback && rn == PC {
        return Flow::Undefined;
    }
    if load && pre && !writeback && rn == PC {
        let offset = (word & 0xFF) * 4;
        let literal = if word & (1 << 23) != 0 { (pc & !3) + offset } else { (pc & !3) - offset };
        let size = if word & (1 << 8) != 0 { 8 } else { 4 };
        return Flow::LiteralLoad { literal, size };
    }
    Flow::Other
}

fn coprocessor_register(word: u32, rd: u32) -> Flow {
    let cp = (word >> 8) & 0xF;
    let load = word & (1 << 20) != 0;
    let opc1 = (word >> 21) & 7;
    let crn = (word >> 16) & 0xF;
    let crm = word & 0xF;
    let opc2 = (word >> 5) & 7;
    match cp {
        10 | 11 => match opc1 {
            0 => if load && rd == PC { Flow::IndirectJump } else { Flow::Other },
            7 if crn == 1 || (load && matches!(crn, 0 | 6 | 7)) || (!load && crn != 8) => Flow::Other,
            _ => Flow::Undefined,
        },
        15 => {
            let valid = if load {
                matches!((opc1, crn, crm, opc2), (0, 13, 0, 3) | (0, 0, 0, 0) | (0, 0, 0, 1))
            } else {
                opc1 == 0 && crn == 7 && !matches!((crm, opc2), (5, 0 | 1) | (7, 0) | (13, 1))
            };
            if valid { Flow::Other } else { Flow::Undefined }
        }
        _ => Flow::Undefined,
    }
}

fn vfp_cdp(word: u32) -> Flow {
    if !matches!((word >> 8) & 0xF, 10 | 11) {
        return Flow::Undefined;
    }
    match ((word >> 20) & 0b1011, word & (1 << 6) != 0) {
        (0b0000..=0b0011, _) | (0b1000, false) => Flow::Other,
        (0b1011, true) => {
            let opc2 = (word >> 16) & 0xF;
            let top = word & (1 << 7) != 0;
            if matches!(opc2, 0b0000 | 0b0001 | 0b0100 | 0b0101 | 0b1000 | 0b1100 | 0b1101)
                || (opc2 == 0b0111 && top)
            {
                Flow::Other
            } else {
                Flow::Undefined
            }
        }
        _ => Flow::Undefined,
    }
}

fn media(word: u32) -> Flow {
    let op1 = (word >> 20) & 0x1F;
    let op2 = (word >> 5) & 7;
    let rd_low = (word >> 12) & 0xF;
    let rd_high = (word >> 16) & 0xF;
    let valid = match op1 >> 3 {
        0b00 => rd_low != PC && op1 & 3 != 0 && !matches!(op2, 5 | 6),
        0b01 if rd_low == PC => false,
        0b01 => match (op1 & 7, op2) {
            (0b000, 0 | 2 | 4 | 6) => op1 == 0b01000,
            (_, 0b011) => matches!(op1 & 7, 0b000 | 0b010 | 0b011 | 0b100 | 0b110 | 0b111),
            (0b000, 0b101) => op1 == 0b01000,
            (0b011, 0b001 | 0b101) => op1 == 0b01011,
            (0b111, 0b001 | 0b101) => op1 == 0b01111,
            (0b010 | 0b110, 0b001) => true,
            (_, o) => o & 1 == 0 && matches!((op1 >> 2) & 7, 0b010 | 0b011),
        },
        0b10 => rd_high != PC && !(op1 == 0b10100 && rd_low == PC) && matches!(op1, 0b10000 | 0b10100 | 0b10101),
        _ => op1 == 0b11000 && op2 == 0 && rd_high != PC,
    };
    if valid { Flow::Other } else { Flow::Undefined }
}

/// ldr and str of a word or byte
fn single_transfer(word: u32, pc: u32, rd: u32, rn: u32) -> Flow {
    let load = word & (1 << 20) != 0;
    let register_offset = word & (1 << 25) != 0;
    let pre = word & (1 << 24) != 0;
    let writeback = !pre || word & (1 << 21) != 0;
    if writeback && rn == PC {
        return Flow::Undefined;
    }
    if !load {
        return Flow::Other;
    }
    // ldr pc, [pc, rm lsl 2] w/ an immediate shift and no writeback
    if rd == PC && rn == PC && register_offset && word & 0x0170_0FF0 == 0x0110_0100 {
        return Flow::AddressTable { index: word & 0xF };
    }
    if rn == PC && !register_offset && pre {
        let offset = word & 0xFFF;
        let literal = if word & (1 << 23) != 0 { pc + offset } else { pc - offset };
        let size = if word & (1 << 22) != 0 { 1 } else { 4 };
        return if rd == PC {
            Flow::LoadPcLiteral { literal }
        } else {
            Flow::LiteralLoad { literal, size }
        };
    }
    if rd == PC {
        // ldr pc, [sp], 4 is a pop
        if rn == SP && !pre { Flow::Return } else { Flow::IndirectJump }
    } else {
        Flow::Other
    }
}

fn data_processing(word: u32, pc: u32, rd: u32, rn: u32) -> Flow {
    let immediate = word & (1 << 25) != 0;
    // multiplies and the extra loads and stores share this space
    if !immediate && word & 0x90 == 0x90 {
        let sh = (word >> 5) & 3;
        let load = word & (1 << 20) != 0;
        if sh == 0 {
            if word & (1 << 24) != 0 {
                if word & (1 << 23) != 0 {
                    let size = (word >> 21) & 3;
                    let pair = if load { rd } else { word & 0xF };
                    if rd == PC || (size == 0b01 && pair >= LR) {
                        return Flow::Undefined;
                    }
                } else if rd == PC {
                    return Flow::Undefined;
                }
                return Flow::Other;
            }
            let kind = (word >> 21) & 7;
            return match kind {
                0b011 => Flow::Undefined,
                0b000 | 0b001 if rn == PC => Flow::Undefined,
                0b010 | 0b100..=0b111 if rn == PC || rd == PC => Flow::Undefined,
                _ => Flow::Other,
            };
        }
        let pre = word & (1 << 24) != 0;
        let writeback = !pre || word & (1 << 21) != 0;
        let pair = !load && sh >= 2;
        if (writeback && rn == PC) || (pair && (rd & 1 != 0 || rd >= LR)) {
            return Flow::Undefined;
        }
        if load && rd == PC {
            return Flow::IndirectJump;
        }
        if rn == PC && pre && word & (1 << 22) != 0 && (load || sh == 2) {
            let imm = ((word >> 4) & 0xF0) | (word & 0xF);
            let literal = if word & (1 << 23) != 0 { pc + imm } else { pc - imm };
            let size = if !load { 8 } else if sh == 2 { 1 } else { 2 };
            return Flow::LiteralLoad { literal, size };
        }
        return Flow::Other;
    }
    let opcode = (word >> 21) & 0xF;
    let sets_flags = word & (1 << 20) != 0;
    // tst teq cmp cmn write no reg, w/o s they're misc instrs
    if (8..=11).contains(&opcode) {
        if !sets_flags {
            if immediate {
                if word & (1 << 21) == 0 || word & (1 << 22) != 0 || (rn & 0b0011) != 0 {
                    return Flow::Undefined;
                }
                return Flow::Other;
            }
            let sub = (word >> 4) & 0xF;
            return match sub {
                0b0000 => {
                    if word & (1 << 22) != 0 {
                        Flow::Undefined
                    } else if word & (1 << 21) == 0 {
                        if rd == PC { Flow::Undefined } else { Flow::Other }
                    } else if (rn & 0b0011) != 0 {
                        Flow::Undefined
                    } else {
                        Flow::Other
                    }
                }
                0b0001 if (word >> 21) & 3 == 0b11 => {
                    if rd == PC { Flow::Undefined } else { Flow::Other }
                }
                0b0001 | 0b0011 => {
                    let link = sub == 0b0011;
                    let register = word & 0xF;
                    if register == LR && !link { Flow::Return } else { Flow::BranchRegister { register, link } }
                }
                0b0101 => {
                    if rd == PC { Flow::Undefined } else { Flow::Other }
                }
                _ if sub & 0b1001 == 0b1000 => {
                    let kind = (word >> 21) & 3;
                    if rn == PC || (kind == 0b10 && rd == PC) { Flow::Undefined } else { Flow::Other }
                }
                _ => Flow::Undefined,
            };
        }
        return Flow::Other;
    }
    if sets_flags && rd == PC {
        return Flow::Undefined;
    }
    if rd != PC {
        return Flow::Other;
    }
    let rm = word & 0xF;
    let shift = (word >> 4) & 0xFF;
    match opcode {
        // mov pc, lr
        0xD if !immediate && rm == LR && shift == 0 => Flow::Return,
        // add pc, pc, rm lsl 2
        0x4 if !immediate && rn == PC && shift == 0x10 && !sets_flags => Flow::JumpTable,
        _ => Flow::IndirectJump,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: u32 = 0x0010_0000;

    fn flow(word: u32) -> Flow {
        decode(word, BASE).flow
    }

    #[test]
    fn branches_and_calls() {
        assert_eq!(flow(0xEA00_0000), Flow::Branch { target: BASE + 8, link: false });
        assert_eq!(flow(0xEB00_0001), Flow::Branch { target: BASE + 12, link: true });
        assert_eq!(flow(0xEAFF_FFFE), Flow::Branch { target: BASE, link: false });
        assert_eq!(flow(0xFB00_0000), Flow::CallOtherMode { target: BASE + 10 });
    }

    #[test]
    fn returns() {
        assert_eq!(flow(0xE12F_FF1E), Flow::Return); // bx lr
        assert_eq!(flow(0xE8BD_8010), Flow::Return); // pop r4, pc
        assert_eq!(flow(0xE1A0_F00E), Flow::Return); // mov pc, lr
        assert_eq!(flow(0xE49D_F004), Flow::Return); // ldr pc, [sp], 4
    }

    #[test]
    fn indirect_flow() {
        assert_eq!(flow(0xE12F_FF33), Flow::BranchRegister { register: 3, link: true }); // blx r3
        assert_eq!(flow(0x908F_F100), Flow::JumpTable); // addls pc, pc, r0 lsl 2
        assert_eq!(flow(0xE593_F000), Flow::IndirectJump); // ldr pc, [r3]
        assert_eq!(flow(0x979F_F100), Flow::AddressTable { index: 0 }); // ldrls pc, [pc, r0 lsl 2]
    }

    #[test]
    fn literals() {
        assert_eq!(flow(0xE59F_0004), Flow::LiteralLoad { literal: BASE + 12, size: 4 });
        assert_eq!(flow(0xE59F_F000), Flow::LoadPcLiteral { literal: BASE + 8 });
        assert_eq!(flow(0xED9F_0A01), Flow::LiteralLoad { literal: BASE + 12, size: 4 }); // vldr s0
    }

    #[test]
    fn ordinary_instructions_do_not_change_flow() {
        assert_eq!(flow(0xE350_0005), Flow::Other); // cmp r0, 5
        assert_eq!(flow(0xE081_0002), Flow::Other); // add r0, r1, r2
        assert_eq!(flow(0xE000_0291), Flow::Other); // mul r0, r1, r2
        assert_eq!(flow(0xEF00_0032), Flow::Svc);
    }

    #[test]
    fn undefined_holes_and_extra_pc_transfers_are_classified() {
        assert_eq!(flow(0xFFFF_FFFF), Flow::Undefined);
        assert_eq!(flow(0x004F_8FD0), Flow::Undefined); // post-indexed ldrd w/ pc writeback
        assert_eq!(flow(0xE7F0_00F0), Flow::Undefined); // udf
        assert_eq!(flow(0xE060_0090), Flow::Undefined); // armv6t2 mls hole
        assert_eq!(flow(0xE120_0070), Flow::Undefined); // bkpt
        assert_eq!(flow(0xF108_0080), Flow::Undefined); // privileged cps
        assert_eq!(flow(0xF101_0000), Flow::Other); // setend le
        assert_eq!(flow(0xE1DF_00B8), Flow::LiteralLoad { literal: BASE + 16, size: 2 }); // ldrh r0, [pc, #8]
        assert_eq!(flow(0xE1DF_00F4), Flow::LiteralLoad { literal: BASE + 12, size: 2 }); // ldrsh r0, [pc, #4]
        assert_eq!(flow(0xE1CF_20D8), Flow::LiteralLoad { literal: BASE + 16, size: 8 }); // ldrd r2, [pc, #8]
        assert_eq!(flow(0xE1DD_F0B0), Flow::IndirectJump); // ldrh pc, [sp]
        assert_eq!(flow(0xEE10_FA10), Flow::IndirectJump); // vmov pc, s0
    }
}
