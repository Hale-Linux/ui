//! Values as D-Bus writes them. See "Marshaling" in the D-Bus specification.

use std::io;

/// A value of a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `y`
    Byte(u8),
    /// `b`
    Bool(bool),
    /// `u`; `i` as well, with the same bits.
    U32(u32),
    /// `t`; `x` as well, with the same bits.
    U64(u64),
    /// `d`, kept as bits.
    F64(u64),
    /// `n` and `q`
    U16(u16),
    /// `s`
    Str(String),
    /// `o`
    Path(String),
    /// `g`
    Signature(String),
    /// `a…` with the type of one element. A dictionary is an array of entries.
    Array(String, Vec<Value>),
    /// `(…)`
    Struct(Vec<Value>),
    /// `{…}`
    Entry(Box<(Value, Value)>),
    /// `v`
    Variant(Box<Value>),
}

/// How deep a message may be nested, as in the specification.
const DEEPEST: u32 = 32;

impl Value {
    /// A text.
    pub fn str(text: impl Into<String>) -> Self {
        Value::Str(text.into())
    }

    /// A dictionary from text to variants: `a{sv}`.
    pub fn dictionary(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Self {
        let entry = |(name, value)| Value::Entry(Box::new((Value::str(name), Value::Variant(Box::new(value)))));
        Value::Array("{sv}".into(), entries.into_iter().map(entry).collect())
    }

    /// The text in a string, a path or a signature.
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Str(s) | Value::Path(s) | Value::Signature(s) => Some(s),
            Value::Variant(v) => v.text(),
            _ => None,
        }
    }

    /// A number without a sign.
    pub fn number(&self) -> Option<u32> {
        match self {
            Value::U32(n) => Some(*n),
            Value::Variant(v) => v.number(),
            _ => None,
        }
    }

    /// The elements of an array or a structure.
    pub fn list(&self) -> &[Value] {
        match self {
            Value::Array(_, all) | Value::Struct(all) => all,
            Value::Variant(v) => v.list(),
            _ => &[],
        }
    }

    /// The entries of a dictionary whose names are texts.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.list().iter().filter_map(|e| match e {
            Value::Entry(e) => Some((e.0.text()?, &e.1)),
            _ => None,
        })
    }

    /// The type of the value.
    pub fn signature(&self) -> String {
        match self {
            Value::Byte(_) => "y".into(),
            Value::Bool(_) => "b".into(),
            Value::U16(_) => "q".into(),
            Value::U32(_) => "u".into(),
            Value::U64(_) => "t".into(),
            Value::F64(_) => "d".into(),
            Value::Str(_) => "s".into(),
            Value::Path(_) => "o".into(),
            Value::Signature(_) => "g".into(),
            Value::Array(element, _) => format!("a{element}"),
            Value::Struct(all) => format!("({})", all.iter().map(Value::signature).collect::<String>()),
            Value::Entry(e) => format!("{{{}{}}}", e.0.signature(), e.1.signature()),
            Value::Variant(_) => "v".into(),
        }
    }
}

/// Writes values one after the other, little-endian.
#[derive(Default)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    /// Fills up with zeros to a multiple of `n`.
    pub fn align(&mut self, n: usize) {
        while !self.0.len().is_multiple_of(n) {
            self.0.push(0);
        }
    }

    /// A number of four bytes.
    pub fn u32(&mut self, n: u32) {
        self.align(4);
        self.0.extend_from_slice(&n.to_le_bytes());
    }

    fn text(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
        self.0.push(0);
    }

    fn signature(&mut self, s: &str) {
        self.0.push(s.len() as u8);
        self.0.extend_from_slice(s.as_bytes());
        self.0.push(0);
    }

    /// One value.
    pub fn value(&mut self, value: &Value) {
        match value {
            Value::Byte(b) => self.0.push(*b),
            Value::Bool(b) => self.u32(u32::from(*b)),
            Value::U16(n) => {
                self.align(2);
                self.0.extend_from_slice(&n.to_le_bytes());
            }
            Value::U32(n) => self.u32(*n),
            Value::U64(n) | Value::F64(n) => {
                self.align(8);
                self.0.extend_from_slice(&n.to_le_bytes());
            }
            Value::Str(s) | Value::Path(s) => self.text(s),
            Value::Signature(s) => self.signature(s),
            Value::Array(element, all) => {
                self.u32(0);
                let length = self.0.len() - 4;
                // The space before the first element does not count, but is there even without one.
                self.align(alignment(element.as_bytes().first().copied().unwrap_or(b'y')));
                let start = self.0.len();
                all.iter().for_each(|v| self.value(v));
                let size = (self.0.len() - start) as u32;
                self.0[length..length + 4].copy_from_slice(&size.to_le_bytes());
            }
            Value::Struct(all) => {
                self.align(8);
                all.iter().for_each(|v| self.value(v));
            }
            Value::Entry(e) => {
                self.align(8);
                self.value(&e.0);
                self.value(&e.1);
            }
            Value::Variant(v) => {
                self.signature(&v.signature());
                self.value(v);
            }
        }
    }
}

fn alignment(kind: u8) -> usize {
    match kind {
        b'n' | b'q' => 2,
        b'b' | b'i' | b'u' | b's' | b'o' | b'a' | b'h' => 4,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 1,
    }
}

/// Reads values from bytes somebody else has written.
pub struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    big: bool,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("a message of the bus is broken: {what}"))
}

impl<'a> Reader<'a> {
    /// From the start of `data`, with the largest byte first if `big`.
    pub fn new(data: &'a [u8], big: bool) -> Self {
        Self { data, at: 0, big }
    }

    /// Where it is.
    pub fn position(&self) -> usize {
        self.at
    }

    /// Goes on at a multiple of `n`.
    pub fn align(&mut self, n: usize) -> io::Result<()> {
        let to = self.at.next_multiple_of(n);
        self.take(to - self.at).map(|_| ())
    }

    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.data.len()).ok_or_else(|| bad("it ends too early"))?;
        let part = &self.data[self.at..end];
        self.at = end;
        Ok(part)
    }

    /// One byte.
    pub fn byte(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }

    /// Four bytes.
    pub fn u32(&mut self) -> io::Result<u32> {
        self.align(4)?;
        let b: [u8; 4] = self.take(4)?.try_into().map_err(|_| bad("a number"))?;
        Ok(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }

    fn u64(&mut self) -> io::Result<u64> {
        self.align(8)?;
        let b: [u8; 8] = self.take(8)?.try_into().map_err(|_| bad("a number"))?;
        Ok(if self.big { u64::from_be_bytes(b) } else { u64::from_le_bytes(b) })
    }

    fn string(&mut self, length: usize) -> io::Result<String> {
        let text = std::str::from_utf8(self.take(length)?).map_err(|_| bad("a text"))?.to_owned();
        if self.byte()? != 0 { Err(bad("a text without an end")) } else { Ok(text) }
    }

    /// All values of these types.
    pub fn values(&mut self, signature: &str) -> io::Result<Vec<Value>> {
        let mut rest = signature.as_bytes();
        let mut all = Vec::new();
        while !rest.is_empty() {
            let one = first(rest, 0)?;
            all.push(self.value(&rest[..one], 0)?);
            rest = &rest[one..];
        }
        Ok(all)
    }

    fn value(&mut self, kind: &[u8], depth: u32) -> io::Result<Value> {
        if depth > DEEPEST {
            return Err(bad("it is nested too deeply"));
        }
        Ok(match kind[0] {
            b'y' => Value::Byte(self.byte()?),
            b'b' => Value::Bool(self.u32()? != 0),
            b'n' | b'q' => {
                self.align(2)?;
                let b: [u8; 2] = self.take(2)?.try_into().map_err(|_| bad("a number"))?;
                Value::U16(if self.big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) })
            }
            b'u' | b'i' | b'h' => Value::U32(self.u32()?),
            b't' | b'x' => Value::U64(self.u64()?),
            b'd' => Value::F64(self.u64()?),
            b's' => {
                let n = self.u32()? as usize;
                Value::Str(self.string(n)?)
            }
            b'o' => {
                let n = self.u32()? as usize;
                Value::Path(self.string(n)?)
            }
            b'g' => {
                let n = self.byte()?.into();
                Value::Signature(self.string(n)?)
            }
            b'a' => {
                let size = self.u32()? as usize;
                let element = &kind[1..];
                self.align(alignment(element[0]))?;
                let end = self.at.checked_add(size).filter(|e| *e <= self.data.len()).ok_or_else(|| bad("an array"))?;
                let mut all = Vec::new();
                while self.at < end {
                    all.push(self.value(element, depth + 1)?);
                }
                if self.at != end {
                    return Err(bad("an array"));
                }
                Value::Array(String::from_utf8_lossy(element).into_owned(), all)
            }
            b'(' => {
                self.align(8)?;
                let mut inside = &kind[1..kind.len() - 1];
                let mut all = Vec::new();
                while !inside.is_empty() {
                    let one = first(inside, depth)?;
                    all.push(self.value(&inside[..one], depth + 1)?);
                    inside = &inside[one..];
                }
                Value::Struct(all)
            }
            b'{' => {
                self.align(8)?;
                let inside = &kind[1..kind.len() - 1];
                let one = first(inside, depth)?;
                if one >= inside.len() {
                    return Err(bad("an entry without a value"));
                }
                Value::Entry(Box::new((self.value(&inside[..one], depth + 1)?, self.value(&inside[one..], depth + 1)?)))
            }
            b'v' => {
                let n = self.byte()?.into();
                let kind = self.string(n)?;
                if kind.is_empty() || first(kind.as_bytes(), depth)? != kind.len() {
                    return Err(bad("a variant"));
                }
                Value::Variant(Box::new(self.value(kind.as_bytes(), depth + 1)?))
            }
            _ => return Err(bad("an unknown type")),
        })
    }
}

/// The length of the first complete type in a signature.
fn first(signature: &[u8], depth: u32) -> io::Result<usize> {
    if depth > DEEPEST {
        return Err(bad("its type is nested too deeply"));
    }
    match signature.first() {
        None => Err(bad("a type is missing")),
        Some(b'a') => Ok(1 + first(&signature[1..], depth + 1)?),
        Some(open @ (b'(' | b'{')) => {
            let close = if *open == b'(' { b')' } else { b'}' };
            let mut at = 1;
            while *signature.get(at).ok_or_else(|| bad("a type without an end"))? != close {
                at += first(&signature[at..], depth + 1)?;
            }
            if at == 1 { Err(bad("an empty type")) } else { Ok(at + 1) }
        }
        Some(b')' | b'}') => Err(bad("a type that ends too early")),
        Some(_) => Ok(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(value: Value) {
        let kind = value.signature();
        let mut w = Writer::default();
        w.value(&value);
        let got = Reader::new(&w.0, false).values(&kind).unwrap();
        assert_eq!(got, [value], "{kind}");
    }

    #[test]
    fn what_is_written_can_be_read() {
        round(Value::Byte(7));
        round(Value::Bool(true));
        round(Value::str("Işık"));
        round(Value::Array("s".into(), vec![]));
        round(Value::Array(
            "(sa{sv})".into(),
            vec![
                Value::Struct(vec![Value::str("unix-user"), Value::dictionary([("uid", Value::U32(1000))])]),
                Value::Struct(vec![Value::str("unix-group"), Value::dictionary([("gid", Value::U32(10))])]),
            ],
        ));
        round(Value::Struct(vec![
            Value::Byte(1),
            Value::U64(u64::MAX),
            Value::Variant(Box::new(Value::Path("/a".into()))),
        ]));
    }

    #[test]
    fn the_layout_is_that_of_the_specification() {
        let mut w = Writer::default();
        w.value(&Value::Byte(1));
        w.value(&Value::Array("t".into(), vec![Value::U64(2)]));
        assert_eq!(w.0, [1, 0, 0, 0, 8, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn broken_messages_are_refused() {
        let read = |data: &[u8], kind: &str| Reader::new(data, false).values(kind);
        assert!(read(&[255, 255, 255, 255], "s").is_err());
        assert!(read(&[1, 0, 0, 0, b'a', 1], "s").is_err());
        assert!(read(&[1, 0, 0, 0, 255, 0], "s").is_err());
        assert!(read(&[3, 0, 0, 0, 1, 0, 0, 0], "au").is_err());
        for kind in ["(", "a", "()", "{s}", ")", "z"] {
            assert!(read(&[0; 64], kind).is_err(), "{kind}");
        }
        let deep = "a".repeat(200) + "y";
        assert!(read(&[0; 64], &deep).is_err());
    }
}
