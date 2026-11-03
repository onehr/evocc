//! The lines of a module that each hold one quoted string: `asm "..."` and
//! `reserve "..."`.

use super::{Cursor, ModuleParser, ParseResult};

impl ModuleParser<'_> {
    /// The lines that start with `prefix` and hold a quoted string, in order,
    /// and the blank line after them.
    pub(super) fn quoted_lines(&mut self, prefix: &str) -> ParseResult<Vec<String>> {
        let mut quoted = Vec::new();
        while let Some(line) = self.lines.get(self.position) {
            if !line.starts_with(prefix) {
                break;
            }
            let mut cursor = Cursor::new(line);
            cursor.expect(prefix)?;
            quoted.push(cursor.quoted()?);
            cursor.finish()?;
            self.position += 1;
        }
        if self.lines.get(self.position) == Some(&"") {
            self.position += 1;
        }
        Ok(quoted)
    }
}
