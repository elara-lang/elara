#[derive(Clone)]
pub(crate) struct Cursor<'a> {
    pub(crate) source: &'a str,
    pub(crate) bytes: &'a [u8],
    pub(crate) start: usize,
    pub(crate) current: usize,
    pub(crate) line: u32,
    pub(crate) column: u32,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        let mut cursor = Self {
            source,
            bytes: source.as_bytes(),
            start: 0,
            current: 0,
            line: 1,
            column: 1,
        };
        cursor.skip_bom_and_shebang();
        cursor
    }

    fn skip_bom_and_shebang(&mut self) {
        if self.bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            self.current = 3;
        }
        if self.bytes[self.current..].starts_with(b"#!") {
            while let Some(byte) = self.peek() {
                self.advance_byte();
                if byte == b'\n' {
                    break;
                }
            }
        }
        self.start = self.current;
    }

    pub(crate) fn peek(&self) -> Option<u8> {
        self.bytes.get(self.current).copied()
    }

    pub(crate) fn peek_next(&self) -> Option<u8> {
        self.bytes.get(self.current + 1).copied()
    }

    pub(crate) fn peek_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.current + offset).copied()
    }

    pub(crate) fn advance_byte(&mut self) {
        if let Some(&byte) = self.bytes.get(self.current) {
            self.current += 1;
            if byte == b'\n' {
                self.line += 1;
                self.column = 1;
            } else {
                self.column += 1;
            }
        }
    }

    pub(crate) fn advance_char(&mut self) {
        if let Some(ch) = self.source[self.current..].chars().next() {
            let len = ch.len_utf8();
            self.current += len;
            self.column += len as u32;
        }
    }

    pub(crate) fn slice_from_start(&self) -> &'a str {
        &self.source[self.start..self.current]
    }
}
