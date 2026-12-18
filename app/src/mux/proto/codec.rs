//! The hand-written codec under the wire format: `Enc` and `Dec` for the primitives, plus the
//! shared pieces (rows, signals, batches) both message kinds carry.

use super::*;

pub(super) fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

#[derive(Default)]
pub(super) struct Enc(pub(super) Vec<u8>);

impl Enc {
    pub(super) fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub(super) fn bool(&mut self, v: bool) -> &mut Self {
        self.u8(v.into())
    }
    pub(super) fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub(super) fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub(super) fn i32(&mut self, v: i32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub(super) fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub(super) fn i64(&mut self, v: i64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub(super) fn f32(&mut self, v: f32) -> &mut Self {
        self.u32(v.to_bits())
    }
    pub(super) fn str(&mut self, v: &str) -> &mut Self {
        self.u32(v.len() as u32);
        self.0.extend_from_slice(v.as_bytes());
        self
    }
    pub(super) fn opt<T>(&mut self, v: Option<T>, f: impl FnOnce(&mut Self, T)) -> &mut Self {
        match v {
            Some(v) => {
                self.u8(1);
                f(self, v);
            }
            None => {
                self.u8(0);
            }
        }
        self
    }
    pub(super) fn list<T>(&mut self, v: &[T], mut f: impl FnMut(&mut Self, &T)) -> &mut Self {
        self.u32(v.len() as u32);
        for x in v {
            f(self, x);
        }
        self
    }
    pub(super) fn rgb(&mut self, c: [u8; 3]) -> &mut Self {
        self.0.extend_from_slice(&c);
        self
    }
    pub(super) fn size(&mut self, s: Size) -> &mut Self {
        self.u16(s.cols).u16(s.rows).f32(s.scale)
    }
    pub(super) fn style(&mut self, s: &Style) -> &mut Self {
        self.str(&s.theme).f32(s.font_size)
    }
}

pub(super) struct Dec<'a> {
    pub(super) b: &'a [u8],
}

impl<'a> Dec<'a> {
    pub(super) fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if self.b.len() < n {
            return Err(bad("frame ends early"));
        }
        let (head, rest) = self.b.split_at(n);
        self.b = rest;
        Ok(head)
    }
    pub(super) fn arr<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("length checked"))
    }
    pub(super) fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub(super) fn bool(&mut self) -> io::Result<bool> {
        Ok(self.u8()? != 0)
    }
    pub(super) fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_le_bytes(self.arr()?))
    }
    pub(super) fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.arr()?))
    }
    pub(super) fn i32(&mut self) -> io::Result<i32> {
        Ok(i32::from_le_bytes(self.arr()?))
    }
    pub(super) fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.arr()?))
    }
    pub(super) fn i64(&mut self) -> io::Result<i64> {
        Ok(i64::from_le_bytes(self.arr()?))
    }
    pub(super) fn f32(&mut self) -> io::Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    pub(super) fn str(&mut self) -> io::Result<String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| bad("string is not UTF-8"))
    }
    pub(super) fn opt<T>(&mut self, f: impl FnOnce(&mut Self) -> io::Result<T>) -> io::Result<Option<T>> {
        Ok(if self.bool()? { Some(f(self)?) } else { None })
    }
    pub(super) fn list<T>(&mut self, mut f: impl FnMut(&mut Self) -> io::Result<T>) -> io::Result<Vec<T>> {
        let n = self.u32()? as usize;
        if n > self.b.len() {
            return Err(bad("list longer than the frame"));
        }
        (0..n).map(|_| f(self)).collect()
    }
    pub(super) fn rgb(&mut self) -> io::Result<[u8; 3]> {
        self.arr()
    }
    pub(super) fn size(&mut self) -> io::Result<Size> {
        Ok(Size {
            cols: self.u16()?,
            rows: self.u16()?,
            scale: self.f32()?,
        })
    }
    pub(super) fn style(&mut self) -> io::Result<Style> {
        Ok(Style {
            theme: self.str()?,
            font_size: self.f32()?,
        })
    }
    pub(super) fn end(&self) -> io::Result<()> {
        if self.b.is_empty() {
            Ok(())
        } else {
            Err(bad("trailing bytes"))
        }
    }
}

pub(super) fn mods(e: &mut Enc, m: key::Mods) {
    e.u16(m.bits());
}

pub(super) fn dec_mods(d: &mut Dec) -> io::Result<key::Mods> {
    Ok(key::Mods::from_bits_truncate(d.u16()?))
}

fn enc_row(e: &mut Enc, r: &PlainRow) {
    e.u16(r.y).str(&r.text);
    e.list(&r.spans, |e, s| {
        e.u32(s.start as u32)
            .u32(s.end as u32)
            .rgb(s.fg)
            .bool(s.bold)
            .bool(s.italic)
            .opt(s.underline, |e, c| {
                e.rgb(c);
            });
    });
    e.list(&r.fills, |e, (a, b, c)| {
        e.u16(*a).u16(*b).rgb(*c);
    });
    e.list(&r.pinned, |e, (x, w, t, c)| {
        e.u16(*x).u16(*w).str(t).rgb(*c);
    });
    e.list(&r.links, |e, (a, b, uri)| {
        e.u16(*a).u16(*b).str(uri);
    });
}

fn dec_row(d: &mut Dec) -> io::Result<PlainRow> {
    let y = d.u16()?;
    let text = d.str()?;
    let spans = d.list(|d| {
        let (start, end) = (d.u32()? as usize, d.u32()? as usize);
        if start > end || end > text.len() || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            return Err(bad("span outside its row"));
        }
        Ok(TextSpan {
            start,
            end,
            fg: d.rgb()?,
            bold: d.bool()?,
            italic: d.bool()?,
            underline: d.opt(Dec::rgb)?,
        })
    })?;
    Ok(PlainRow {
        y,
        spans,
        fills: d.list(|d| Ok((d.u16()?, d.u16()?, d.rgb()?)))?,
        pinned: d.list(|d| Ok((d.u16()?, d.u16()?, d.str()?, d.rgb()?)))?,
        links: d.list(|d| Ok((d.u16()?, d.u16()?, d.str()?)))?,
        text,
    })
}

fn enc_signal(e: &mut Enc, s: &Signal) {
    match s {
        Signal::Bell => e.u8(0),
        Signal::Title(t) => e.u8(1).str(t),
        Signal::Prompt => e.u8(2),
        Signal::CommandStart => e.u8(3),
        Signal::CommandEnd(code) => e.u8(4).opt(*code, |e, c| {
            e.i32(c);
        }),
        Signal::Notify { title, body } => e.u8(5).str(title).str(body),
    };
}

fn dec_signal(d: &mut Dec) -> io::Result<Signal> {
    Ok(match d.u8()? {
        0 => Signal::Bell,
        1 => Signal::Title(d.str()?),
        2 => Signal::Prompt,
        3 => Signal::CommandStart,
        4 => Signal::CommandEnd(d.opt(Dec::i32)?),
        5 => Signal::Notify {
            title: d.str()?,
            body: d.str()?,
        },
        _ => return Err(bad("unknown signal")),
    })
}

pub(super) fn enc_batch(e: &mut Enc, b: &Batch) {
    e.u16(b.cols).u16(b.rows);
    e.list(&b.changed, enc_row);
    e.opt(b.cursor, |e, (x, y)| {
        e.u16(x).u16(y);
    });
    e.u64(b.viewport.offset).u64(b.viewport.total).u64(b.viewport.len);
    e.opt(b.found.as_ref(), |e, f| {
        e.u64(f.total as u64)
            .opt(f.current, |e, c| {
                e.u64(c as u64);
            })
            .bool(f.searching)
            .list(&f.marks, |e, m| {
                e.u16(m.y).u16(m.from).u16(m.to).bool(m.current);
            });
    });
    e.list(&b.signals, enc_signal);
    e.list(&b.blocks, |e, s| {
        e.u64(s.id)
            .i64(s.top)
            .i64(s.bottom)
            .opt(s.exit, |e, c| {
                e.i32(c);
            })
            .bool(s.running)
            .opt(s.took, |e, t| {
                e.u64(t.as_millis() as u64);
            });
    });
}

pub(super) fn dec_batch(d: &mut Dec) -> io::Result<Batch> {
    Ok(Batch {
        cols: d.u16()?,
        rows: d.u16()?,
        changed: d.list(dec_row)?,
        cursor: d.opt(|d| Ok((d.u16()?, d.u16()?)))?,
        viewport: Viewport {
            offset: d.u64()?,
            total: d.u64()?,
            len: d.u64()?,
        },
        found: d.opt(|d| {
            Ok(Found {
                total: d.u64()? as usize,
                current: d.opt(Dec::u64)?.map(|c| c as usize),
                searching: d.bool()?,
                marks: d.list(|d| {
                    Ok(Mark {
                        y: d.u16()?,
                        from: d.u16()?,
                        to: d.u16()?,
                        current: d.bool()?,
                    })
                })?,
            })
        })?,
        signals: d.list(dec_signal)?,
        blocks: d.list(|d| {
            Ok(Shown {
                id: d.u64()?,
                top: d.i64()?,
                bottom: d.i64()?,
                exit: d.opt(Dec::i32)?,
                running: d.bool()?,
                took: d.opt(Dec::u64)?.map(Duration::from_millis),
            })
        })?,
    })
}
