//! The table editor of the markup windows (FormMarkupTableEdit, with its Headers window FrmWikiTableHeaders): the
//! table markup read into headings, widths and cells, edited, and written back.
//!
//! ```text
//! {|
//! !Width="100"|Heading 1!!Width="150"|Heading 2
//! |-
//! |Cell 1||Cell 2
//! |}
//! ```

/// One table being edited.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkupTable {
    pub names: Vec<String>,
    pub widths: Vec<i64>,
    pub rows: Vec<Vec<String>>,
}

/// The tables of a page, as the windows find them (`\{\|\n.+?\n\|\}`, dot matching new lines): (start, length) in
/// characters.
pub fn find_tables(text: &str) -> Vec<(usize, usize)> {
    let c: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i + 2 < c.len() {
        if c[i] == '{' && c[i + 1] == '|' && c[i + 2] == '\n' {
            // .+? needs at least one character, then "\n|}".
            let mut j = i + 4;
            let mut found = None;
            while j + 2 < c.len() {
                if c[j] == '\n' && c[j + 1] == '|' && c[j + 2] == '}' {
                    found = Some(j + 3);
                    break;
                }
                j += 1;
            }
            if let Some(end) = found {
                out.push((i, end - i));
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// TableOrDoubleClick: the table holding the cursor (its ends counting as inside).
pub fn table_at(text: &str, idx: usize) -> Option<(usize, usize)> {
    find_tables(text).into_iter().find(|(s, l)| *s <= idx && s + l >= idx)
}

/// textContentEmail_KeyPress: typing strictly inside a table is refused.
pub fn typing_blocked(text: &str, idx: usize) -> bool {
    find_tables(text).into_iter().any(|(s, l)| idx > s && idx < s + l)
}

/// The message for typing inside a table.
pub const NO_DIRECT_EDIT: &str = "Direct editing of tables is not allowed here.  Use the table button or double click to edit.";

/// String.Split with StringSplitOptions.RemoveEmptyEntries over several separators, the earliest (then first listed)
/// separator winning at each place.
fn split_many(s: &str, seps: &[&str]) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut i = 0;
    let b = s.as_bytes();
    'outer: while i < b.len() {
        for sep in seps {
            if s[i..].starts_with(sep) {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                i += sep.len();
                continue 'outer;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        cur.push(ch);
        i += ch.len_utf8();
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Whether a header cell starts `Width="digits"|`.
fn has_width(cell: &str) -> bool {
    let Some(rest) = cell.strip_prefix("Width=\"") else { return false };
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    digits > 0 && rest[digits..].starts_with("\"|")
}

/// ParseMarkup: the table, or 24.3's message for a corrupt table (the window then offers the markup to fix by hand).
pub fn parse(markup: &str) -> Result<MarkupTable, String> {
    let mut t = MarkupTable::default();
    let lines = split_many(markup, &["{|\r\n", "{|\n", "\r\n|-\r\n", "\n|-\n", "\r\n|}", "\n|}"]);
    for (i, line) in lines.iter().enumerate() {
        if let Some(h) = line.strip_prefix('!') {
            for cell in h.split("!!") {
                if !has_width(cell) {
                    return Err("Table is corrupt.  Each header must start with Width=\"#\"|.  Please manually edit the markup in the following window.".into());
                }
                let w = &cell[7..];
                let w = &w[..w.find('"').unwrap_or(w.len())];
                t.widths.push(w.parse().unwrap_or(0));
                t.names.push(cell[cell.find('|').map_or(0, |p| p + 1)..].to_string());
            }
            continue;
        }
        if line.trim() == "|-" {
            continue;
        }
        let body: String = line.chars().skip(1).collect();
        let cells: Vec<String> = body.split("||").map(str::to_string).collect();
        if cells.len() != t.names.len() || cells.len() != t.widths.len() {
            return Err(format!(
                "Table is corrupt.  There are {} columns, but row {} has {} cells.  Please manually edit the markup in the following window.",
                t.names.len(),
                (i as i64 - 1) / 2,
                cells.len()
            ));
        }
        t.rows.push(cells);
    }
    Ok(t)
}

/// GenerateMarkup (AppendLine writes "\r\n").
pub fn generate(t: &MarkupTable) -> String {
    let mut s = String::from("{|\r\n!");
    for c in 0..t.widths.len() {
        if c > 0 {
            s += "!!";
        }
        if t.widths[c] > 0 {
            s += &format!("Width=\"{}\"|", t.widths[c]);
        }
        s += &t.names[c];
    }
    s += "\r\n";
    for r in &t.rows {
        s += "|-\r\n|";
        for c in 0..t.widths.len() {
            if c > 0 {
                s += "||";
            }
            s += r.get(c).map(String::as_str).unwrap_or("");
        }
        s += "\r\n";
    }
    s += "|}";
    s
}

/// The grid's selected cell: (column, row), -1 for none.
pub type Cell = (i64, i64);

impl MarkupTable {
    fn cols(&self) -> i64 {
        self.names.len() as i64
    }

    /// Column L: the column swapped with the one on its left. The new selection.
    pub fn column_left(&mut self, sel: Cell) -> Result<Cell, String> {
        if sel.0 == -1 {
            return Err("Please select a column first.".into());
        }
        if sel.0 == 0 {
            return Ok(sel);
        }
        let x = sel.0 as usize;
        self.swap_cols(x, x - 1);
        Ok((sel.0 - 1, sel.1))
    }

    /// Column R.
    pub fn column_right(&mut self, sel: Cell) -> Result<Cell, String> {
        if sel.0 == -1 {
            return Err("Please select a column first.".into());
        }
        if sel.0 == self.cols() - 1 {
            return Ok(sel);
        }
        let x = sel.0 as usize;
        self.swap_cols(x, x + 1);
        Ok((sel.0 + 1, sel.1))
    }

    fn swap_cols(&mut self, a: usize, b: usize) {
        self.names.swap(a, b);
        self.widths.swap(a, b);
        for r in &mut self.rows {
            r.swap(a, b);
        }
    }

    /// Add Column: a column "Header{n}" 100 wide after the selected one (after the last with none). The new selection
    /// (no selection when no row was selected).
    pub fn column_add(&mut self, sel: Cell) -> Option<Cell> {
        let cols = self.cols();
        let index = if sel.0 == -1 { cols - 1 } else { sel.0 };
        let at = (index + 1) as usize;
        self.names.insert(at, format!("Header{}", cols + 1));
        self.widths.insert(at, 100);
        for r in &mut self.rows {
            r.insert(at, String::new());
        }
        let mut p = (index, sel.1);
        if sel.0 == cols - 1 {
            p = (index + 1, sel.1);
        }
        (p.1 > -1).then_some(p)
    }

    /// Column Delete.
    pub fn column_delete(&mut self, sel: Cell) -> Result<Cell, String> {
        if sel.0 == -1 {
            return Err("Please select a column first.".into());
        }
        if self.cols() == 1 {
            return Err("Cannot delete last column.".into());
        }
        let x = sel.0 as usize;
        self.names.remove(x);
        self.widths.remove(x);
        for r in &mut self.rows {
            r.remove(x);
        }
        Ok(((sel.0 - 1).max(0), sel.1))
    }

    /// Row Up.
    pub fn row_up(&mut self, sel: Cell) -> Result<Cell, String> {
        if sel.1 == -1 {
            return Err("Please select a row first.".into());
        }
        if sel.1 == 0 {
            return Ok(sel);
        }
        self.rows.swap(sel.1 as usize, sel.1 as usize - 1);
        Ok((sel.0, sel.1 - 1))
    }

    /// Row Down.
    pub fn row_down(&mut self, sel: Cell) -> Result<Cell, String> {
        if sel.1 == -1 {
            return Err("Please select a row first.".into());
        }
        if sel.1 == self.rows.len() as i64 - 1 {
            return Ok(sel);
        }
        self.rows.swap(sel.1 as usize, sel.1 as usize + 1);
        Ok((sel.0, sel.1 + 1))
    }

    /// Add Row: a blank row under the selected one (under the last with none).
    pub fn row_add(&mut self, sel: Cell) -> Cell {
        let p = if sel.1 == -1 { (0, self.rows.len() as i64 - 1) } else { sel };
        let at = (p.1 + 1) as usize;
        self.rows.insert(at.min(self.rows.len()), vec![String::new(); self.names.len()]);
        (p.0, p.1 + 1)
    }

    /// Row Delete.
    pub fn row_delete(&mut self, sel: Cell) -> Result<Cell, String> {
        if sel.1 == -1 {
            return Err("Please select a row first.".into());
        }
        if self.rows.len() == 1 {
            return Err("Cannot delete last row.".into());
        }
        self.rows.remove(sel.1 as usize);
        Ok((sel.0, (sel.1 - 1).max(0)))
    }

    /// Paste Cells, first step: the clipboard's rows ("\r\n") and cells (tabs), or 24.3's message. `Ok(true)` when
    /// cells with text would be overwritten (24.3 asks first).
    pub fn paste_check(&self, sel: Cell, clip: &str) -> Result<bool, String> {
        if sel.0 < 0 || sel.1 < 0 {
            return Err("Select a cell to paste clipboard contents into.".into());
        }
        let cols_needed = clip.split("\r\n").map(|r| r.split('\t').count()).max().unwrap_or(0) as i64;
        if sel.0 + cols_needed > self.cols() {
            return Err(format!("Additional columns required to paste: {}", sel.0 + cols_needed - self.cols()));
        }
        // 24.3 looks at every cell right of and below the selected one.
        let any = self.rows.iter().skip(sel.1 as usize).any(|r| r.iter().skip(sel.0 as usize).any(|c| !c.is_empty()));
        Ok(any)
    }

    /// Paste Cells: the clipboard put in from the selected cell, rows added as needed.
    pub fn paste(&mut self, sel: Cell, clip: &str) {
        let grid: Vec<Vec<&str>> = clip.split("\r\n").map(|r| r.split('\t').collect()).collect();
        let need = sel.1 as usize + grid.len();
        while self.rows.len() < need {
            self.rows.push(vec![String::new(); self.names.len()]);
        }
        for (i, r) in grid.iter().enumerate() {
            for (j, c) in r.iter().enumerate() {
                self.rows[sel.1 as usize + i][sel.0 as usize + j] = c.to_string();
            }
        }
    }

    /// Save: each heading and cell must read as XML inside a body (with & escaped, "&<" and "&>" meaning < and >);
    /// the markup, or 24.3's message.
    pub fn save(&self) -> Result<String, String> {
        let check = |s: &str| -> bool {
            let s = s.replace('&', "&amp;").replace("&amp;<", "&lt;").replace("&amp;>", "&gt;");
            crate::markup::xml::parse(&format!("<body>{s}</body>")).is_ok()
        };
        for (h, n) in self.names.iter().enumerate() {
            if !check(n) {
                return Err(format!("The header for column {} is invalid.", h + 1));
            }
        }
        for (i, r) in self.rows.iter().enumerate() {
            for (j, c) in r.iter().enumerate() {
                if !check(c) {
                    return Err(format!("The cell at column {}, row {} is invalid", j + 1, i + 1));
                }
            }
        }
        Ok(generate(self))
    }
}

/// The Headers window's Save: the names and widths typed (widths read as PIn.Int), or its message.
pub fn headers_save(names: &[String], widths: &[String]) -> Result<(Vec<String>, Vec<i64>), String> {
    const BAD: &str = "Please enter only positive integer widths in the 2nd row";
    let mut w = vec![];
    for t in widths {
        let t = t.trim();
        let v: i64 = if t.is_empty() { 0 } else { t.parse().map_err(|_| BAD.to_string())? };
        if v < 1 {
            return Err(BAD.into());
        }
        w.push(v);
    }
    Ok((names.to_vec(), w))
}

/// The page with an edited table put back (None deletes it), as TableOrDoubleClick does.
pub fn replace_table(text: &str, at: (usize, usize), new: Option<&str>) -> String {
    let c: Vec<char> = text.chars().collect();
    let before: String = c[..at.0].iter().collect();
    let after: String = c[at.0 + at.1..].iter().collect();
    format!("{before}{}{after}", new.unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_edits() {
        let t = parse(crate::markup::NEW_TABLE).unwrap();
        assert_eq!(t.names, ["Heading1", "Heading2", "Heading3"]);
        assert_eq!(t.widths, [100, 100, 100]);
        assert_eq!(t.rows.len(), 2);
        let mut t2 = t.clone();
        assert_eq!(t2.column_add((-1, -1)), None);
        assert_eq!(t2.names[3], "Header4");
        assert!(generate(&t).starts_with("{|\r\n!Width=\"100\"|Heading1!!"));
        assert_eq!(parse(&generate(&t)).unwrap(), t);
        assert!(parse("{|\n!Heading\n|-\n|a\n|}").unwrap_err().starts_with("Table is corrupt.  Each header"));
        assert_eq!(
            parse("{|\n!Width=\"5\"|A!!Width=\"5\"|B\n|-\n|x\n|}").unwrap_err(),
            "Table is corrupt.  There are 2 columns, but row 0 has 1 cells.  Please manually edit the markup in the following window."
        );
        let mut t3 = t.clone();
        t3.rows[0][0] = "<b>x".into();
        assert_eq!(t3.save().unwrap_err(), "The cell at column 1, row 1 is invalid");
        let text = format!("a\n{}\nb", crate::markup::NEW_TABLE);
        let found = find_tables(&text);
        assert_eq!(found, vec![(2, crate::markup::NEW_TABLE.chars().count())]);
        assert!(typing_blocked(&text, 5));
        assert!(!typing_blocked(&text, 2));
        assert_eq!(table_at(&text, 2), Some(found[0]));
    }
}
