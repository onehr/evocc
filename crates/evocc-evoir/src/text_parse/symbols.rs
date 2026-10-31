//! The attributes that follow a symbol name: linkage, visibility and aliases.

use super::{Cursor, ParseResult};
use crate::{GlobalVisibility, Linkage, SymbolAlias};

pub(super) fn parse_linkage(cursor: &mut Cursor<'_>) -> ParseResult<Linkage> {
    if cursor.at(" linkage=weak") {
        cursor.expect(" linkage=weak")?;
        Ok(Linkage::Weak)
    } else {
        Ok(Linkage::Strong)
    }
}

pub(super) fn parse_alias(line: &str) -> ParseResult<SymbolAlias> {
    let mut cursor = Cursor::new(line);
    cursor.expect("alias @")?;
    let name = cursor.ident()?.to_owned();
    cursor.expect(" = @")?;
    let target = cursor.ident()?.to_owned();
    let visibility = parse_visibility(&mut cursor)?;
    let linkage = parse_linkage(&mut cursor)?;
    cursor.finish()?;
    Ok(SymbolAlias {
        name,
        target,
        visibility,
        linkage,
    })
}

pub(super) fn parse_visibility(cursor: &mut Cursor<'_>) -> ParseResult<GlobalVisibility> {
    if cursor.at(" visibility=internal") {
        cursor.expect(" visibility=internal")?;
        Ok(GlobalVisibility::Internal)
    } else if cursor.at(" visibility=hidden") {
        cursor.expect(" visibility=hidden")?;
        Ok(GlobalVisibility::Hidden)
    } else if cursor.at(" visibility=protected") {
        cursor.expect(" visibility=protected")?;
        Ok(GlobalVisibility::Protected)
    } else {
        Ok(GlobalVisibility::External)
    }
}
