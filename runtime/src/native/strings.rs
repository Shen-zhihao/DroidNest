// A closed ARM64 JNI call frame. Guest registers hold typed tokens only.
// The stack stores saved register pairs, never guest or host addresses.
mod env;

use super::{Argument, ReturnValue};
use crate::DexMethodReference;
use env::{Api, Frame};

const STRING: &str = "Ljava/lang/String;";
const RET: u32 = 0xd65f03c0;
const NOP: u32 = 0xd503201f;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word {
    Unset,
    Env,
    Table,
    Entry(Api),
    Saved(usize),
    FramePointer,
    Null,
    Int(i32),
    Local(usize),
    Buffer(usize),
    Literal(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Int,
    Text,
}

impl Kind {
    fn parse(ty: &str) -> Option<Self> {
        match ty {
            "I" => Some(Self::Int),
            STRING => Some(Self::Text),
            _ => None,
        }
    }
}

pub(crate) struct StringMethod {
    params: Vec<Kind>,
    result: Kind,
    words: Vec<u32>,
    literals: Vec<String>,
}

impl StringMethod {
    pub(super) fn supports(signature: &DexMethodReference) -> bool {
        let params = &signature.parameter_types;
        params.len() <= 6
            && Kind::parse(&signature.return_type).is_some()
            && params.iter().all(|ty| Kind::parse(ty).is_some())
            && (signature.return_type == STRING || params.iter().any(|ty| ty == STRING))
    }

    pub(super) fn decode<'a>(
        body: &[u8],
        address: u64,
        signature: &DexMethodReference,
        literal: impl Fn(u64) -> Option<&'a [u8]>,
    ) -> Option<Self> {
        if !Self::supports(signature)
            || !(4..=256).contains(&body.len())
            || !body.len().is_multiple_of(4)
        {
            return None;
        }
        let mut literals = Vec::new();
        let mut words = Vec::new();
        let mut instructions = body.chunks_exact(4).enumerate();
        while let Some((pc, chunk)) = instructions.next() {
            let word = u32::from_le_bytes(chunk.try_into().ok()?);
            if word & 0x1f00_0000 != 0x1000_0000 {
                words.push(word);
                continue;
            }
            let pc = address.checked_add((4 * pc) as u64)?;
            let imm = ((word >> 5 & 0x7ffff) << 2) | (word >> 29 & 3);
            let offset = i64::from(((imm << 11) as i32) >> 11);
            let page_relative = word >> 31 != 0;
            let target = if page_relative {
                // A same-register ADRP + ADD pair is a single literal address.
                // Keep the second instruction in the budget, never expose the page.
                let (_, next) = instructions.next()?;
                let add = u32::from_le_bytes(next.try_into().ok()?);
                let rd = word & 31;
                if add & 0xffc0_03ff != 0x9100_0000 | (rd << 5) | rd {
                    return None;
                }
                (pc & !4095)
                    .checked_add_signed(offset * 4096)?
                    .checked_add(u64::from(add >> 10 & 4095))?
            } else {
                pc.checked_add_signed(offset)?
            };
            let data = literal(target)?;
            if data.len() > 4096 {
                return None;
            }
            literals.push(env::decode(data)?);
            words.push(0x1000_0000 | (word & 31));
            if page_relative {
                words.push(NOP)
            }
        }
        let params = signature
            .parameter_types
            .iter()
            .map(|ty| Kind::parse(ty))
            .collect::<Option<Vec<_>>>()?;
        let result = Kind::parse(&signature.return_type)?;
        let method = Self {
            params,
            result,
            words,
            literals,
        };
        // No data-dependent branches are admitted. Check every instruction,
        // API slot and reference transition before binding the library.
        let empty = std::sync::Arc::from("");
        let args = method
            .params
            .iter()
            .map(|kind| match kind {
                Kind::Int => Argument::Int(0),
                Kind::Text => Argument::Text(&empty),
            })
            .collect::<Vec<_>>();
        method.run(&args, Frame::validation())?;
        Some(method)
    }

    pub(super) fn call(&self, args: &[Argument<'_>]) -> Option<(ReturnValue, u32)> {
        self.run(args, Frame::default())
    }

    fn run(&self, args: &[Argument<'_>], mut frame: Frame) -> Option<(ReturnValue, u32)> {
        use Word::*;
        if args.len() != self.params.len() {
            return None;
        }
        let mut regs = [Unset; 32];
        regs[0] = Env;
        regs[31] = Null;
        for (i, reg) in regs.iter_mut().enumerate().take(31).skip(19) {
            *reg = Saved(i);
        }
        for (i, (ty, arg)) in self.params.iter().zip(args).enumerate() {
            regs[2 + i] = match (ty, arg) {
                (Kind::Int, Argument::Int(n)) => Int(*n),
                (Kind::Text, Argument::Text(text)) => frame.input(text)?,
                (Kind::Text, Argument::Null) => Null,
                _ => return None,
            };
        }
        let mut stack = Saves::default();
        let mut literal = 0;
        let mut returned = false;
        for &word in &self.words {
            if returned {
                return None;
            }
            let rd = (word & 31) as usize;
            let rn = (word >> 5 & 31) as usize;
            let rm = (word >> 16 & 31) as usize;
            if word == RET {
                returned = true;
            } else if word == NOP {
                continue;
            } else if word == 0x9100_03fd && stack.size > 0 {
                regs[29] = FramePointer;
            } else if matches!(
                word & 0xffc0_0000,
                0xa980_0000 | 0xa900_0000 | 0xa940_0000 | 0xa8c0_0000
            ) {
                stack.pair(word, &mut regs)?;
            } else if rn == 31 && matches!(word & 0xffc0_0000, 0xf900_0000 | 0xf940_0000) {
                let index = (word >> 10 & 4095) as usize;
                stack.transfer(index, rd, word & (1 << 22) != 0, &mut regs)?;
            } else if matches!(word & 0xffff_fc1f, 0xd61f_0000 | 0xd63f_0000) {
                // Only BR/BLR via a verified function table entry is legal.
                let Entry(api) = regs[rn] else { return None };
                if regs[0] != Env {
                    return None;
                }
                let value = frame.invoke(api, regs[1], regs[2], &self.literals)?;
                regs[..=18].fill(Unset);
                regs[0] = value;
                if word & 0x0020_0000 == 0 {
                    returned = true
                } else {
                    regs[30] = Unset
                }
            } else {
                if matches!(rd, 18 | 29..=31) {
                    return None;
                }
                regs[rd] = match word {
                    w if w & 0xffc0_0000 == 0xf940_0000 => {
                        let slot = w >> 10 & 4095;
                        match regs[rn] {
                            Env if slot == 0 => Table,
                            Table => Entry(Api::at(slot)?),
                            _ => return None,
                        }
                    }
                    w if w & 0x9f00_0000 == 0x1000_0000 => {
                        let out = Literal(literal);
                        literal += 1;
                        out
                    }
                    w if w & 0xffe0_ffe0 == 0xaa00_03e0 => match regs[rm] {
                        Saved(_) | Unset | FramePointer => return None,
                        value => value,
                    },
                    w if w & 0xffe0_ffe0 == 0x2a00_03e0 => match regs[rm] {
                        Int(n) => Int(n),
                        Null => Int(0),
                        _ => return None,
                    },
                    _ => return None,
                };
            }
        }
        if !returned
            || stack.size != 0
            || (19..=30).any(|i| regs[i] != Saved(i))
            || !frame.complete()
        {
            return None;
        }
        let value = match (self.result, regs[0]) {
            (Kind::Int, Int(n)) => ReturnValue::Int(n),
            (Kind::Text, Null) => ReturnValue::Null,
            (Kind::Text, handle @ Local(_)) => ReturnValue::Text(frame.get(handle)?.clone()),
            _ => return None,
        };
        Some((value, self.words.len() as u32 + frame.cost()))
    }
}

#[derive(Default)]
struct Saves {
    size: usize,
    slots: [Option<usize>; 16],
}

impl Saves {
    // Only preserve and restore original callee-saved registers. The guest
    // cannot place data on the stack or use it as an address space.
    fn transfer(
        &mut self,
        index: usize,
        reg: usize,
        load: bool,
        regs: &mut [Word; 32],
    ) -> Option<()> {
        if index >= self.size || !(19..=30).contains(&reg) {
            return None;
        }
        let slot = self.slots.get_mut(index)?;
        if load {
            if slot.take()? != reg {
                return None;
            }
            regs[reg] = Word::Saved(reg);
        } else {
            if slot.is_some() || regs[reg] != Word::Saved(reg) {
                return None;
            }
            *slot = Some(reg);
        }
        Some(())
    }

    fn pair(&mut self, word: u32, regs: &mut [Word; 32]) -> Option<()> {
        let a = (word & 31) as usize;
        let b = (word >> 10 & 31) as usize;
        if word >> 5 & 31 != 31 || a == b {
            return None;
        }
        let offset = ((word << 10) as i32) >> 25;
        if offset % 2 != 0 {
            return None;
        }
        let mode = word & 0xffc0_0000;
        let index = match mode {
            0xa980_0000 if self.size == 0 && (-16..0).contains(&offset) => {
                self.size = (-offset) as usize;
                0
            }
            0xa8c0_0000 if offset > 0 && offset as usize == self.size => 0,
            0xa900_0000 | 0xa940_0000 if offset >= 0 => offset as usize,
            _ => return None,
        };
        let load = word & (1 << 22) != 0;
        self.transfer(index, a, load, regs)?;
        self.transfer(index + 1, b, load, regs)?;
        if mode == 0xa8c0_0000 {
            if self.slots.iter().any(Option::is_some) {
                return None;
            }
            self.size = 0;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stub(words: &[u32], params: &[&str], result: &str) -> Option<StringMethod> {
        let signature = DexMethodReference {
            declaring_class: "Ltest/Strings;".into(),
            name: "invoke".into(),
            parameter_types: params.iter().map(|s| s.to_string()).collect(),
            return_type: result.into(),
        };
        let bytes = words
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect::<Vec<_>>();
        StringMethod::decode(&bytes, 0x1000, &signature, |addr| {
            (addr == 0x1004).then_some(b"caption")
        })
    }

    const ENV: u32 = 0xf9400008;
    const PARAM: u32 = 0xaa0203e1;
    const TAIL: u32 = 0xd61f0100;
    const CALL: u32 = 0xd63f0100;
    const SAVE: u32 = 0xa9bf7bfd;
    const RESTORE: u32 = 0xa8c17bfd;
    const fn entry(slot: u32) -> u32 {
        0xf9400108 | (slot << 10)
    }

    #[test]
    fn only_fully_typed_table_calls_can_return_strings_or_lengths() {
        let local = stub(&[ENV, PARAM, entry(25), TAIL], &[STRING], STRING).unwrap();
        assert_eq!(local.call(&[Argument::Null]).unwrap().0, ReturnValue::Null);
        assert!(local.call(&[Argument::Int(1)]).is_none());
        let length = stub(
            &[SAVE, ENV, PARAM, entry(164), CALL, RESTORE, RET],
            &[STRING],
            "I",
        )
        .unwrap();
        assert_eq!(
            length.call(&[Argument::Text(&"a🌱".into())]).unwrap().0,
            ReturnValue::Int(3)
        );
        assert!(length.call(&[Argument::Null]).is_none());
        assert!(stub(&[ENV, PARAM, entry(25), TAIL], &[STRING], "I").is_none());
        assert!(stub(&[ENV, PARAM, entry(164), TAIL], &[STRING], STRING).is_none());
    }

    #[test]
    fn rejects_unknown_targets_unbalanced_saves_and_stale_locals() {
        for words in [
            &[ENV, PARAM, entry(4), TAIL][..],    // unsupported JNIEnv slot
            &[ENV, PARAM, entry(25), CALL, RET],  // lost return address
            &[SAVE, ENV, PARAM, entry(25), TAIL], // live stack frame
            &[SAVE, ENV, PARAM, entry(25), CALL, 0xa8c27bfd, RET], // wrong stack adjustment
            &[ENV, PARAM, entry(25), TAIL, RET],  // unreachable instruction
            &[ENV, PARAM, entry(25), 0xd61f0040], // branch through input
            &[0xf9400040, RET],                   // load through input
            &[0xaa0203f3, 0xaa1303e0, RET],       // unsaved x19
            &[
                0xa9be7bfd,
                0xa90153f3,
                ENV,
                PARAM,
                0xaa0203f3,
                entry(23),
                CALL,
                0xaa1303e0,
                0xa94153f3,
                0xa8c27bfd,
                RET,
            ], // return a deleted local
        ] {
            assert!(stub(words, &[STRING], STRING).is_none(), "{words:x?}");
        }
    }

    #[test]
    fn literal_address_must_resolve_and_stay_inside_the_verified_image() {
        let method = stub(&[ENV, 0x10000001, entry(167), TAIL], &[], STRING).unwrap();
        assert_eq!(
            method.call(&[]).unwrap().0,
            ReturnValue::Text("caption".into())
        );
        assert!(stub(&[ENV, 0x10000021, entry(167), TAIL], &[], STRING).is_none());
    }

    #[test]
    fn typed_integer_zero_is_not_a_null_handle() {
        let method = stub(&[ENV, PARAM, entry(25), TAIL], &[STRING], STRING).unwrap();
        assert!(method.call(&[Argument::Int(0)]).is_none());
    }

    #[test]
    fn a_literal_page_requires_the_immediate_same_register_add() {
        let valid = stub(
            &[ENV, 0x90000001, 0x91001021, entry(167), TAIL],
            &[],
            STRING,
        )
        .unwrap();
        assert_eq!(
            valid.call(&[]).unwrap().0,
            ReturnValue::Text("caption".into())
        );
        for bad in [0x91001022, 0x91001041, 0x91001421, 0xd1001021, NOP] {
            assert!(stub(&[ENV, 0x90000001, bad, entry(167), TAIL], &[], STRING).is_none());
        }
    }

    #[test]
    fn single_stack_slots_only_restore_the_register_that_was_saved() {
        let mut words = [
            0xa9be7bfd, 0xf9000bf3, 0xaa0203f3, 0xaa1303e0, 0xf9400bf3, 0xa8c27bfd, RET,
        ];
        let copy = stub(&words, &[STRING], STRING).unwrap();
        let input = std::sync::Arc::from("same");
        let (ReturnValue::Text(output), _) = copy.call(&[Argument::Text(&input)]).unwrap() else {
            panic!("expected a string")
        };
        assert!(std::sync::Arc::ptr_eq(&input, &output));
        for bad in [0xf9400bf4, 0xf94013f3, 0xf9400bb3] {
            words[4] = bad;
            assert!(stub(&words, &[STRING], STRING).is_none());
        }
    }
}
