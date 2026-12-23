//! A grid of rows and columns as the original program's grids show them: per-row and per-cell colors and bold text.
//! Built by the modules in cd-core, drawn by the app.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    pub title: String,
    pub columns: Vec<GridColumn>,
    pub rows: Vec<GridRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GridColumn {
    pub heading: String,
    pub width: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridRow {
    pub cells: Vec<Cell>,
    pub bold: bool,
    /// 0xRRGGBB.
    pub text_color: Option<u32>,
    pub back_color: Option<u32>,
    /// A dark line under the row, which the original uses to group rows.
    pub line_below: bool,
    /// What the row stands for, for double clicks: a kind and a key.
    pub tag: String,
    pub key: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub text: String,
    pub bold: bool,
    pub color: Option<u32>,
    pub underline: bool,
}

impl From<String> for Cell {
    fn from(text: String) -> Cell {
        Cell { text, ..Default::default() }
    }
}
impl From<&str> for Cell {
    fn from(text: &str) -> Cell {
        Cell { text: text.into(), ..Default::default() }
    }
}

impl Grid {
    pub fn new(title: &str, columns: &[(&str, f32)]) -> Grid {
        Grid { title: title.into(), columns: columns.iter().map(|(h, w)| GridColumn { heading: h.to_string(), width: *w }).collect(), rows: vec![] }
    }
    pub fn add(&mut self, cells: Vec<Cell>) -> &mut GridRow {
        self.rows.push(GridRow { cells, ..Default::default() });
        self.rows.last_mut().unwrap()
    }
    /// The text in a row's first cell and the value next to it, for tests and lookups.
    pub fn value(&self, label: &str) -> Option<&str> {
        self.rows.iter().find(|r| r.cells.first().is_some_and(|c| c.text == label)).and_then(|r| r.cells.get(1)).map(|c| c.text.as_str())
    }
}

pub fn cells<I: Into<Cell>>(items: impl IntoIterator<Item = I>) -> Vec<Cell> {
    items.into_iter().map(Into::into).collect()
}

/// Named colors of .NET used by the grids.
pub mod colors {
    pub const RED: u32 = 0xFF0000;
    pub const FIREBRICK: u32 = 0xB22222;
    pub const BLUE: u32 = 0x0000FF;
    pub const LIGHT_SALMON: u32 = 0xFFA07A;
    pub const DARK_SLATE_GRAY: u32 = 0x2F4F4F;
    pub const ORANGE_RED: u32 = 0xFF4500;
}
