//! Minimal, schema-less protobuf wire-format reader.
//!
//! Antigravity stores its conversation state as protobuf blobs inside SQLite.
//! We only need a handful of numeric fields, so a tiny reader is enough.

#[derive(Debug, Clone, Copy)]
pub enum Value<'a> {
    Varint(u64),
    Fixed64(u64),
    Fixed32(u32),
    Bytes(&'a [u8]),
}

impl<'a> Value<'a> {
    pub fn as_u64(&self) -> Option<u64> {
        match *self {
            Value::Varint(v) | Value::Fixed64(v) => Some(v),
            Value::Fixed32(v) => Some(v as u64),
            Value::Bytes(_) => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&'a [u8]> {
        match *self {
            Value::Bytes(b) => Some(b),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&'a str> {
        self.as_bytes().and_then(|b| std::str::from_utf8(b).ok())
    }
}

fn varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result: u64 = 0;
    let mut shift = 0u32;
    loop {
        let byte = *buf.get(*pos)?;
        *pos += 1;
        if shift < 64 {
            result |= ((byte & 0x7f) as u64) << shift;
        }
        if byte & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
        if shift > 70 {
            return None;
        }
    }
}

/// Iterator over `(field_number, value)` pairs of a message. Stops silently on
/// malformed input.
pub struct Fields<'a> {
    buf: &'a [u8],
    pos: usize,
}

pub fn fields(buf: &[u8]) -> Fields<'_> {
    Fields { buf, pos: 0 }
}

impl<'a> Iterator for Fields<'a> {
    type Item = (u32, Value<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.buf.len() {
            return None;
        }
        let key = varint(self.buf, &mut self.pos)?;
        let field = (key >> 3) as u32;
        if field == 0 {
            self.pos = self.buf.len();
            return None;
        }
        let value = match key & 7 {
            0 => Value::Varint(varint(self.buf, &mut self.pos)?),
            1 => {
                let b = self.buf.get(self.pos..self.pos + 8)?;
                self.pos += 8;
                Value::Fixed64(u64::from_le_bytes(b.try_into().ok()?))
            }
            2 => {
                let len = varint(self.buf, &mut self.pos)? as usize;
                let end = self.pos.checked_add(len)?;
                let b = self.buf.get(self.pos..end)?;
                self.pos = end;
                Value::Bytes(b)
            }
            5 => {
                let b = self.buf.get(self.pos..self.pos + 4)?;
                self.pos += 4;
                Value::Fixed32(u32::from_le_bytes(b.try_into().ok()?))
            }
            _ => {
                self.pos = self.buf.len();
                return None;
            }
        };
        Some((field, value))
    }
}

/// First occurrence of a field.
pub fn get(buf: &[u8], field: u32) -> Option<Value<'_>> {
    fields(buf).find(|(f, _)| *f == field).map(|(_, v)| v)
}

pub fn get_u64(buf: &[u8], field: u32) -> u64 {
    get(buf, field).and_then(|v| v.as_u64()).unwrap_or(0)
}

/// Decode a `google.protobuf.Timestamp` sub-message into unix milliseconds.
pub fn timestamp_ms(buf: &[u8]) -> Option<i64> {
    let secs = get_u64(buf, 1) as i64;
    let nanos = get_u64(buf, 2) as i64;
    if secs == 0 {
        return None;
    }
    Some(secs * 1000 + nanos / 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_usage_message() {
        // 1: 1406, 2: 12809, 3: 394, 5: 8688
        let buf = [
            0x08, 0xfe, 0x0a, 0x10, 0x89, 0x64, 0x18, 0x8a, 0x03, 0x28, 0xf0, 0x43,
        ];
        assert_eq!(get_u64(&buf, 1), 1406);
        assert_eq!(get_u64(&buf, 2), 12809);
        assert_eq!(get_u64(&buf, 3), 394);
        assert_eq!(get_u64(&buf, 5), 8688);
        assert_eq!(get_u64(&buf, 4), 0);
    }
}
