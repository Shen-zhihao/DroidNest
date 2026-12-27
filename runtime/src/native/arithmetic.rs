// AAPCS64 gives x0 and x1 to JNIEnv* and jclass. The only available inputs
// are the six remaining integer argument registers. No host pointers exist.
#[derive(Debug)]
pub(crate) struct Leaf {
    arity: usize,
    words: Box<[u32]>,
}

impl Leaf {
    pub(super) fn decode(body: &[u8], arity: usize) -> Option<Self> {
        if !(8..=64).contains(&body.len()) || !body.len().is_multiple_of(4) || arity > 6 {
            return None;
        }
        let (ops, end) = body.split_last_chunk::<4>()?;
        if u32::from_le_bytes(*end) != 0xd65f03c0 {
            return None;
        }
        let leaf = Self {
            arity,
            words: ops
                .chunks_exact(4)
                .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
                .collect(),
        };
        // This subset has no branches or data-dependent addressing. One pass
        // checks every instruction and register read before publishing a binding.
        leaf.call(&[0; 6][..arity])?;
        Some(leaf)
    }

    pub(crate) fn cost(&self) -> u32 {
        self.words.len() as u32 + 1
    }

    pub(crate) fn call(&self, args: &[i32]) -> Option<i32> {
        if args.len() != self.arity {
            return None;
        }
        let mut regs = [None; 18];
        for (reg, &value) in regs[2..].iter_mut().zip(args) {
            *reg = Some(value as u32);
        }
        for &word in &self.words {
            let read = |offset: u32| {
                let reg = ((word >> offset) & 31) as usize;
                if reg == 31 {
                    Some(0)
                } else {
                    regs.get(reg).copied().flatten()
                }
            };
            let result = if word & 0xbf80_0000 == 0x1100_0000 || word & 0xbfe0_8000 == 0x0b00_0000 {
                let right = if word & (1 << 28) != 0 {
                    // ADD/SUB immediate encode the stack pointer instead of WZR.
                    if word >> 5 & 31 == 31 {
                        return None;
                    }
                    ((word >> 10) & 4095) << ((word >> 22 & 1) * 12)
                } else {
                    read(16)? << (word >> 10 & 31)
                };
                let left = read(5)?;
                if word & (1 << 30) != 0 {
                    left.wrapping_sub(right)
                } else {
                    left.wrapping_add(right)
                }
            } else if word & 0xffe0_ffe0 == 0x2a00_03e0 {
                read(16)? // MOV alias of ORR with WZR
            } else if matches!(word & 0xffc0_0000, 0x5280_0000 | 0x1280_0000) {
                let value = ((word >> 5) & 0xffff) << ((word >> 21 & 1) * 16);
                if word & (1 << 30) != 0 { value } else { !value }
            } else if word & 0xffe0_8000 == 0x1b00_0000 {
                read(5)?.wrapping_mul(read(16)?).wrapping_add(read(10)?)
            } else {
                return None;
            };
            *regs.get_mut((word & 31) as usize)? = Some(result);
        }
        Some(regs[0]? as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(words: &[u32], arity: usize) -> Option<Leaf> {
        let bytes: Vec<_> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        Leaf::decode(&bytes, arity)
    }

    const RET: u32 = 0xd65f03c0;

    #[test]
    fn interprets_android_jint_arguments_and_wraps_at_32_bits() {
        let scale = decode(&[0x0b020448, 0x11000500, RET], 1).unwrap();
        assert_eq!(scale.call(&[4]), Some(13));
        assert_eq!(scale.call(&[-4]), Some(-11));
        assert_eq!(scale.cost(), 3);
        assert_eq!(scale.call(&[]), None);
        let add = decode(&[0x0b020060, RET], 2).unwrap();
        assert_eq!(add.call(&[i32::MAX, 1]), Some(i32::MIN));
        for (word, expected) in [
            (0x4b030040, 5),
            (0x51000440, 6),
            (0x2a0303e0, 2),
            (0x52800540, 42),
            (0x12800000, -1),
            (0x1b037c40, 14),
            (0x1b031040, 23),
        ] {
            assert_eq!(
                decode(&[word, RET], 3).unwrap().call(&[7, 2, 9]),
                Some(expected),
                "{word:x}"
            );
        }
    }

    #[test]
    fn rejects_unavailable_registers_and_every_non_arithmetic_path() {
        for word in [
            0x2a0003e0, 0x2a0103e0, 0x2a0303e0, 0x110003e0, 0x11000452, 0x91000440, 0xb9400040,
            0xb9000040, 0x14000001, 0xd4000001, RET,
        ] {
            assert!(decode(&[word, RET], 1).is_none(), "{word:x}");
        }
        assert!(decode(&[0x11000448, RET], 1).is_none());
        assert!(decode(&[0x52800020, 0x52800040], 0).is_none());
        assert!(decode(&[0x52800020, RET], 7).is_none());
        assert!(Leaf::decode(&[0; 9], 0).is_none());
        let mut long = [0x52800020; 17];
        long[16] = RET;
        assert!(decode(&long, 0).is_none());
    }
}
