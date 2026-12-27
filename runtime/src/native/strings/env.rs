// Each call owns a closed set of typed local handles. No address in an APK
// is ever dereferenced as a host object, buffer or function pointer.
use std::sync::Arc;

use super::Word;
use Word::{Buffer, Int, Literal, Local, Null, Unset};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Api {
    DeleteLocalRef,
    NewLocalRef,
    NewString,
    GetStringLength,
    GetStringChars,
    ReleaseStringChars,
    NewStringUtf,
    GetStringUtfLength,
    GetStringUtfChars,
    ReleaseStringUtfChars,
}

impl Api {
    // Indices in the NDK JNINativeInterface table, in pointer-sized slots.
    pub(super) fn at(index: u32) -> Option<Self> {
        Some(match index {
            23 => Self::DeleteLocalRef,
            25 => Self::NewLocalRef,
            163 => Self::NewString,
            164 => Self::GetStringLength,
            165 => Self::GetStringChars,
            166 => Self::ReleaseStringChars,
            167 => Self::NewStringUtf,
            168 => Self::GetStringUtfLength,
            169 => Self::GetStringUtfChars,
            170 => Self::ReleaseStringUtfChars,
            _ => return None,
        })
    }
}

enum Chars {
    Utf16(Vec<u16>),
    Modified(Vec<u8>),
}

struct Borrowed {
    owner: Arc<str>,
    chars: Chars,
}

#[derive(Default)]
pub(super) struct Frame {
    validating: bool,
    refs: Vec<Option<Arc<str>>>,
    buffers: Vec<Option<Borrowed>>,
    bytes: usize,
}

fn modified_utf8(text: &str) -> Vec<u8> {
    let mut result = Vec::new();
    for unit in text.encode_utf16() {
        match unit {
            1..=127 => result.push(unit as u8),
            0..=0x7ff => {
                result.push(0xc0 | (unit >> 6) as u8);
                result.push(0x80 | (unit & 63) as u8);
            }
            _ => {
                result.push(0xe0 | (unit >> 12) as u8);
                result.push(0x80 | ((unit >> 6) & 63) as u8);
                result.push(0x80 | (unit & 63) as u8);
            }
        }
    }
    result
}

pub(super) fn decode(bytes: &[u8]) -> Option<String> {
    let text = crate::dex::decode_modified_utf8(bytes).ok()?;
    // JNI permits C0 80 for NUL but no other overlong encodings.
    (modified_utf8(&text) == bytes).then_some(text)
}

impl Frame {
    pub(super) fn validation() -> Self {
        Self {
            validating: true,
            ..Default::default()
        }
    }

    fn charge(&mut self, bytes: usize) -> Option<()> {
        self.bytes = self.bytes.checked_add(bytes)?;
        (self.bytes <= 65536).then_some(())
    }

    pub(super) fn complete(&self) -> bool {
        self.buffers.iter().all(Option::is_none)
    }

    pub(super) fn cost(&self) -> u32 {
        self.bytes.div_ceil(32) as u32
    }

    fn local(&mut self, text: Arc<str>) -> Option<Word> {
        if self.refs.len() >= 32 {
            return None;
        }
        self.refs.push(Some(text));
        Some(Local(self.refs.len() - 1))
    }

    pub(super) fn input(&mut self, text: &Arc<str>) -> Option<Word> {
        self.charge(text.len())?;
        self.local(text.clone())
    }

    pub(super) fn string(&mut self, text: &str) -> Option<Word> {
        self.charge(text.len())?;
        self.local(Arc::from(text))
    }

    pub(super) fn get(&self, word: Word) -> Option<&Arc<str>> {
        let Local(index) = word else { return None };
        self.refs.get(index)?.as_ref()
    }

    fn borrow(&self, word: Word) -> Option<&Borrowed> {
        let Buffer(index) = word else { return None };
        self.buffers.get(index)?.as_ref()
    }

    pub(super) fn invoke(
        &mut self,
        api: Api,
        first: Word,
        second: Word,
        literals: &[String],
    ) -> Option<Word> {
        use Api::*;
        match api {
            NewLocalRef if first == Null => Some(Null),
            NewLocalRef => self.local(self.get(first)?.clone()),
            DeleteLocalRef if first == Null => Some(Unset),
            DeleteLocalRef => {
                let Local(index) = first else { return None };
                self.refs.get_mut(index)?.take()?;
                Some(Unset)
            }
            GetStringLength | GetStringUtfLength => {
                let text = self.get(first)?.clone();
                self.charge(text.len())?;
                let n = if api == GetStringLength {
                    text.encode_utf16().count()
                } else {
                    text.encode_utf16()
                        .map(|u| match u {
                            1..=127 => 1,
                            0..=0x7ff => 2,
                            _ => 3,
                        })
                        .sum()
                };
                Some(Int(i32::try_from(n).ok()?))
            }
            GetStringChars | GetStringUtfChars => {
                if second != Null || self.buffers.len() >= 16 {
                    return None;
                }
                let owner = self.get(first)?.clone();
                let chars = if api == GetStringChars {
                    let units: Vec<_> = owner.encode_utf16().collect();
                    self.charge(2 * units.len())?;
                    Chars::Utf16(units)
                } else {
                    let bytes = modified_utf8(&owner);
                    self.charge(bytes.len())?;
                    Chars::Modified(bytes)
                };
                self.buffers.push(Some(Borrowed { owner, chars }));
                Some(Buffer(self.buffers.len() - 1))
            }
            ReleaseStringChars | ReleaseStringUtfChars => {
                let Buffer(index) = second else { return None };
                let borrowed = self.borrow(second)?;
                if !Arc::ptr_eq(&borrowed.owner, self.get(first)?)
                    || matches!(borrowed.chars, Chars::Utf16(_)) != (api == ReleaseStringChars)
                {
                    return None;
                }
                self.buffers[index] = None;
                Some(Unset)
            }
            NewString => {
                let Int(n) = second else { return None };
                let Chars::Utf16(units) = &self.borrow(first)?.chars else {
                    return None;
                };
                // The binding pass knows the argument types but not the
                // actual number of available UTF-16 units.
                if self.validating {
                    return self.string("");
                }
                let result = String::from_utf16(units.get(..usize::try_from(n).ok()?)?).ok()?;
                self.string(&result)
            }
            NewStringUtf => {
                if let Literal(index) = first {
                    return self.string(literals.get(index)?);
                }
                let Chars::Modified(bytes) = &self.borrow(first)?.chars else {
                    return None;
                };
                self.string(&decode(bytes)?)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Api::*;

    #[test]
    fn utf_lengths_include_nul_and_surrogate_pairs() {
        let mut frame = Frame::default();
        let text = "A\0中🌱";
        let input = frame.string(text).unwrap();
        assert_eq!(
            frame.invoke(GetStringLength, input, Unset, &[]),
            Some(Int(5))
        );
        assert_eq!(
            frame.invoke(GetStringUtfLength, input, Unset, &[]),
            Some(Int(12))
        );
        assert_eq!(decode(&modified_utf8(text)).as_deref(), Some(text));
        for bytes in [
            &[0][..],
            &[0xc1, 0x81],
            &[0xed, 0xa0, 0x80],
            &[0xf0, 0x9f, 0x8c, 0xb1],
        ] {
            assert!(decode(bytes).is_none());
        }
    }

    #[test]
    fn aliases_and_borrows_have_separate_lifetimes() {
        let mut frame = Frame::default();
        let value = frame.string("hello").unwrap();
        let alias = frame.invoke(NewLocalRef, value, Unset, &[]).unwrap();
        let chars = frame.invoke(GetStringUtfChars, value, Null, &[]).unwrap();
        assert!(!frame.complete());
        frame.invoke(DeleteLocalRef, value, Unset, &[]).unwrap();
        assert!(frame.get(value).is_none());
        assert!(frame.invoke(DeleteLocalRef, value, Unset, &[]).is_none());
        assert!(
            frame
                .invoke(ReleaseStringChars, alias, chars, &[])
                .is_none()
        );
        let other = frame.string("hello").unwrap();
        assert!(
            frame
                .invoke(ReleaseStringUtfChars, other, chars, &[])
                .is_none()
        );
        let copy = frame.invoke(NewStringUtf, chars, Unset, &[]).unwrap();
        frame
            .invoke(ReleaseStringUtfChars, alias, chars, &[])
            .unwrap();
        assert!(
            frame
                .invoke(ReleaseStringUtfChars, alias, chars, &[])
                .is_none()
        );
        assert!(frame.invoke(NewStringUtf, chars, Unset, &[]).is_none());
        assert!(frame.complete());
        assert_eq!(&**frame.get(copy).unwrap(), "hello");
    }

    #[test]
    fn null_limits_and_invalid_utf16_ranges_fail_closed() {
        let mut f = Frame::default();
        assert_eq!(f.invoke(NewLocalRef, Null, Unset, &[]), Some(Null));
        assert!(f.invoke(GetStringLength, Null, Unset, &[]).is_none());
        let text = f.string("🌱").unwrap();
        let chars = f.invoke(GetStringChars, text, Null, &[]).unwrap();
        for n in [-1, 1, 3] {
            assert!(f.invoke(NewString, chars, Int(n), &[]).is_none());
        }
        assert!(f.invoke(NewStringUtf, chars, Unset, &[]).is_none());
        assert!(f.string(&"x".repeat(65537)).is_none());
    }

    #[test]
    fn binding_checks_the_buffer_kind_and_defers_its_actual_length() {
        let mut check = Frame::validation();
        let input = check.string("").unwrap();
        let chars = check.invoke(GetStringChars, input, Null, &[]).unwrap();
        assert!(check.invoke(NewString, chars, Int(1), &[]).is_some());
        let mut call = Frame::default();
        let input = call.string("").unwrap();
        let chars = call.invoke(GetStringChars, input, Null, &[]).unwrap();
        assert!(call.invoke(NewString, chars, Int(1), &[]).is_none());
    }
}
