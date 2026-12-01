//! A small binary encoding for the cache: LEB128 integers, length-prefixed
//! strings and lists. Reading never panics; any problem is an error.

use crate::MapError;
use std::collections::BTreeMap;

pub(crate) struct Writer {
    pub buf: Vec<u8>,
}

pub(crate) struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

fn bad() -> MapError {
    MapError::Cache("file is damaged".into())
}

impl Writer {
    pub fn new() -> Writer {
        Writer { buf: Vec::new() }
    }

    pub fn varint(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.buf.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.buf.push(v as u8);
    }

    pub fn put<T: Codec + ?Sized>(&mut self, v: &T) {
        v.put(self);
    }
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Reader<'a> {
        Reader { data, pos: 0 }
    }

    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], MapError> {
        let end = self.pos.checked_add(n).ok_or_else(bad)?;
        let out = self.data.get(self.pos..end).ok_or_else(bad)?;
        self.pos = end;
        Ok(out)
    }

    pub fn varint(&mut self) -> Result<u64, MapError> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.bytes(1)?[0];
            v |= ((b & 0x7f) as u64) << shift;
            if b < 0x80 {
                return Ok(v);
            }
        }
        Err(bad())
    }

    /// A length that cannot be larger than the bytes left (each element
    /// takes at least one byte), so damaged lengths never allocate much.
    pub fn len(&mut self) -> Result<usize, MapError> {
        let n = self.varint()? as usize;
        if n > self.data.len() - self.pos {
            return Err(bad());
        }
        Ok(n)
    }

    pub fn get<T: Codec>(&mut self) -> Result<T, MapError> {
        T::get(self)
    }

    pub fn at_end(&self) -> bool {
        self.pos == self.data.len()
    }
}

pub(crate) trait Codec: Sized {
    fn put(&self, w: &mut Writer);
    fn get(r: &mut Reader) -> Result<Self, MapError>;
}

macro_rules! uint {
    ($($t:ty),*) => {$(
        impl Codec for $t {
            fn put(&self, w: &mut Writer) {
                w.varint(*self as u64);
            }
            fn get(r: &mut Reader) -> Result<Self, MapError> {
                <$t>::try_from(r.varint()?).map_err(|_| bad())
            }
        }
    )*};
}
uint!(u8, u32, u64, usize);

impl Codec for i64 {
    fn put(&self, w: &mut Writer) {
        w.varint(((self << 1) ^ (self >> 63)) as u64);
    }
    fn get(r: &mut Reader) -> Result<Self, MapError> {
        let v = r.varint()?;
        Ok(((v >> 1) as i64) ^ -((v & 1) as i64))
    }
}

impl Codec for f32 {
    fn put(&self, w: &mut Writer) {
        w.buf.extend_from_slice(&self.to_le_bytes());
    }
    fn get(r: &mut Reader) -> Result<Self, MapError> {
        Ok(f32::from_le_bytes(
            r.bytes(4)?.try_into().map_err(|_| bad())?,
        ))
    }
}

impl Codec for f64 {
    fn put(&self, w: &mut Writer) {
        w.buf.extend_from_slice(&self.to_le_bytes());
    }
    fn get(r: &mut Reader) -> Result<Self, MapError> {
        Ok(f64::from_le_bytes(
            r.bytes(8)?.try_into().map_err(|_| bad())?,
        ))
    }
}

impl Codec for bool {
    fn put(&self, w: &mut Writer) {
        w.buf.push(*self as u8);
    }
    fn get(r: &mut Reader) -> Result<Self, MapError> {
        match r.bytes(1)?[0] {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(bad()),
        }
    }
}

impl Codec for String {
    fn put(&self, w: &mut Writer) {
        w.varint(self.len() as u64);
        w.buf.extend_from_slice(self.as_bytes());
    }
    fn get(r: &mut Reader) -> Result<Self, MapError> {
        let n = r.len()?;
        String::from_utf8(r.bytes(n)?.to_vec()).map_err(|_| bad())
    }
}

impl Codec for [u8; 3] {
    fn put(&self, w: &mut Writer) {
        w.buf.extend_from_slice(self);
    }
    fn get(r: &mut Reader) -> Result<Self, MapError> {
        r.bytes(3)?.try_into().map_err(|_| bad())
    }
}

impl<T: Codec> Codec for Vec<T> {
    fn put(&self, w: &mut Writer) {
        w.varint(self.len() as u64);
        for v in self {
            v.put(w);
        }
    }
    fn get(r: &mut Reader) -> Result<Self, MapError> {
        let n = r.len()?;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(T::get(r)?);
        }
        Ok(out)
    }
}

impl<T: Codec> Codec for Option<T> {
    fn put(&self, w: &mut Writer) {
        match self {
            None => w.buf.push(0),
            Some(v) => {
                w.buf.push(1);
                v.put(w);
            }
        }
    }
    fn get(r: &mut Reader) -> Result<Self, MapError> {
        match bool::get(r)? {
            false => Ok(None),
            true => Ok(Some(T::get(r)?)),
        }
    }
}

impl<A: Codec, B: Codec> Codec for (A, B) {
    fn put(&self, w: &mut Writer) {
        self.0.put(w);
        self.1.put(w);
    }
    fn get(r: &mut Reader) -> Result<Self, MapError> {
        Ok((A::get(r)?, B::get(r)?))
    }
}

impl<K: Codec + Ord, V: Codec> Codec for BTreeMap<K, V> {
    fn put(&self, w: &mut Writer) {
        w.varint(self.len() as u64);
        for (k, v) in self {
            k.put(w);
            v.put(w);
        }
    }
    fn get(r: &mut Reader) -> Result<Self, MapError> {
        let n = r.len()?;
        let mut out = BTreeMap::new();
        for _ in 0..n {
            let k = K::get(r)?;
            out.insert(k, V::get(r)?);
        }
        Ok(out)
    }
}

/// `Codec` for a struct, field by field in the order given.
macro_rules! record {
    ($t:ty { $($f:ident),* $(,)? }) => {
        impl $crate::bin::Codec for $t {
            fn put(&self, w: &mut $crate::bin::Writer) {
                $( w.put(&self.$f); )*
            }
            fn get(r: &mut $crate::bin::Reader) -> Result<Self, $crate::MapError> {
                Ok(Self { $( $f: r.get()?, )* })
            }
        }
    };
}
pub(crate) use record;
