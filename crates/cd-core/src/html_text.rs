//! HTML shown as readable text for the email windows, which have no browser: block tags start new lines, table cells
//! are separated by tabs, links keep their address, images show as placeholders, bold, italic and headings are kept
//! as styles. Scripts, styles, the head and comments are left out. Tolerant of the broken HTML mail often carries.

/// A piece of the rendered text.
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    Text { text: String, bold: bool, italic: bool, heading: u8 },
    Link { text: String, href: String },
    /// An image: its alternate text or file name, and its source as written.
    Image { name: String, src: String },
    /// A line break.
    Break,
}

fn decode(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out += &rest[..i];
        let tail = &rest[i..];
        let end = tail.find(';').filter(|&e| e <= 10);
        let ch = end.and_then(|e| {
            let name = &tail[1..e];
            if let Some(h) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                u32::from_str_radix(h, 16).ok().and_then(char::from_u32)
            } else if let Some(d) = name.strip_prefix('#') {
                d.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                match name {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some('\u{a0}'),
                    "copy" => Some('©'),
                    "reg" => Some('®'),
                    "trade" => Some('™'),
                    "mdash" => Some('—'),
                    "ndash" => Some('–'),
                    "hellip" => Some('…'),
                    "rsquo" => Some('’'),
                    "lsquo" => Some('‘'),
                    "rdquo" => Some('”'),
                    "ldquo" => Some('“'),
                    "bull" => Some('•'),
                    _ => None,
                }
            }
        });
        match (ch, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &tail[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out + rest
}

/// One attribute's value from a tag's text (case ignored).
fn attr(tag: &str, name: &str) -> Option<String> {
    let low = tag.to_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find(name).map(|x| x + from) {
        let before_ok = i > 0 && low.as_bytes()[i - 1].is_ascii_whitespace();
        let after = low[i + name.len()..].trim_start();
        if before_ok && after.starts_with('=') {
            let v = tag[tag.len() - after.len() + 1..].trim_start();
            let (q, body) = match v.chars().next() {
                Some(q @ ('"' | '\'')) => (Some(q), &v[1..]),
                _ => (None, v),
            };
            let end = match q {
                Some(q) => body.find(q).unwrap_or(body.len()),
                None => body.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(body.len()),
            };
            return Some(decode(&body[..end]));
        }
        from = i + name.len();
    }
    None
}

#[derive(Default)]
struct R {
    runs: Vec<Run>,
    bold: u32,
    italic: u32,
    heading: u8,
    link: Option<(String, String)>,
    pre: u32,
    skip: Option<String>,
    /// The last character written was a space or a line start (for collapsing white space).
    space: bool,
    line_start: bool,
    list: Vec<(bool, u32)>,
}

impl R {
    fn brk(&mut self) {
        if let Some((t, h)) = self.link.take() {
            self.runs.push(Run::Link { text: t, href: h.clone() });
            self.link = Some((String::new(), h));
        }
        self.runs.push(Run::Break);
        self.space = true;
        self.line_start = true;
    }
    /// A new line unless already at one.
    fn block(&mut self) {
        if !self.line_start {
            self.brk();
        }
    }
    fn text(&mut self, raw: &str) {
        let mut t = String::new();
        if self.pre > 0 {
            for (k, line) in decode(raw).split('\n').enumerate() {
                if k > 0 {
                    self.push(std::mem::take(&mut t));
                    self.brk();
                }
                t += line.trim_end_matches('\r');
            }
        } else {
            for c in decode(raw).chars() {
                if c.is_whitespace() && c != '\u{a0}' {
                    if !self.space {
                        t.push(' ');
                        self.space = true;
                    }
                } else {
                    t.push(if c == '\u{a0}' { ' ' } else { c });
                    self.space = false;
                }
            }
        }
        self.push(t);
    }
    fn push(&mut self, t: String) {
        if t.is_empty() {
            return;
        }
        self.line_start = false;
        if let Some((lt, _)) = &mut self.link {
            lt.push_str(&t);
            return;
        }
        let (bold, italic, heading) = (self.bold > 0 || self.heading > 0, self.italic > 0, self.heading);
        if let Some(Run::Text { text, bold: b, italic: i, heading: h }) = self.runs.last_mut() {
            if *b == bold && *i == italic && *h == heading {
                text.push_str(&t);
                return;
            }
        }
        self.runs.push(Run::Text { text: t, bold, italic, heading });
    }
    fn tag(&mut self, raw: &str) {
        let inner = raw.trim_start_matches('<').trim_end_matches('>').trim();
        let closing = inner.starts_with('/');
        let name: String = inner.trim_start_matches('/').chars().take_while(|c| c.is_alphanumeric() || *c == ':' || *c == '!').collect::<String>().to_lowercase();
        if let Some(s) = &self.skip {
            if closing && name == *s {
                self.skip = None;
            }
            return;
        }
        match (name.as_str(), closing) {
            ("head" | "style" | "script" | "title" | "xml", false) if !inner.ends_with('/') => self.skip = Some(name),
            ("br", _) => self.brk(),
            ("p" | "div" | "tr" | "table" | "blockquote" | "center" | "section" | "article" | "header" | "footer" | "form", _) => self.block(),
            ("hr", _) => {
                self.block();
                self.push("────────".into());
                self.brk();
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                self.block();
                self.heading = name[1..].parse().unwrap_or(3);
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => {
                self.heading = 0;
                self.block();
            }
            ("ul" | "ol", false) => {
                self.block();
                self.list.push((name == "ol", 0));
            }
            ("ul" | "ol", true) => {
                self.list.pop();
                self.block();
            }
            ("li", false) => {
                self.block();
                let depth = self.list.len().max(1);
                let marker = match self.list.last_mut() {
                    Some((true, n)) => {
                        *n += 1;
                        format!("{n}. ")
                    }
                    _ => "• ".to_string(),
                };
                self.push(format!("{}{marker}", "    ".repeat(depth - 1)));
                self.space = true;
            }
            ("td" | "th", false) => {
                if !self.line_start {
                    self.push("\t".into());
                    self.space = true;
                }
            }
            ("b" | "strong", false) => self.bold += 1,
            ("b" | "strong", true) => self.bold = self.bold.saturating_sub(1),
            ("i" | "em", false) => self.italic += 1,
            ("i" | "em", true) => self.italic = self.italic.saturating_sub(1),
            ("pre", false) => {
                self.block();
                self.pre += 1;
            }
            ("pre", true) => {
                self.pre = self.pre.saturating_sub(1);
                self.block();
            }
            ("a", false) => {
                if let Some(h) = attr(raw, "href") {
                    self.end_link();
                    self.link = Some((String::new(), h));
                }
            }
            ("a", true) => self.end_link(),
            ("img", _) => {
                let alt = attr(raw, "alt").filter(|x| !x.trim().is_empty());
                let src = attr(raw, "src").unwrap_or_default();
                let name = alt.unwrap_or_else(|| src.rsplit(['/', '\\']).next().unwrap_or("").trim_start_matches("cid:").to_string());
                self.end_link_keep();
                self.runs.push(Run::Image { name, src });
                self.line_start = false;
                self.space = false;
            }
            _ => {}
        }
    }
    fn end_link(&mut self) {
        if let Some((t, h)) = self.link.take() {
            if !t.is_empty() {
                self.runs.push(Run::Link { text: t, href: h });
            }
        }
    }
    /// An image inside a link: the link's text so far written, the link kept open.
    fn end_link_keep(&mut self) {
        if let Some((t, h)) = self.link.take() {
            if !t.is_empty() {
                self.runs.push(Run::Link { text: t, href: h.clone() });
            }
            self.link = Some((String::new(), h));
        }
    }
}

/// The runs of an HTML document.
pub fn render(html: &str) -> Vec<Run> {
    let mut r = R { space: true, line_start: true, ..Default::default() };
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(c) = rest.strip_prefix("<!--") {
            rest = c.find("-->").map_or("", |i| &c[i + 3..]);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            rest = rest.find('>').map_or("", |i| &rest[i + 1..]);
            continue;
        }
        if rest.starts_with('<') && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') {
            let end = rest.find('>').map_or(rest.len(), |i| i + 1);
            r.tag(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let end = rest[1..].find('<').map_or(rest.len(), |i| i + 1);
        if r.skip.is_none() {
            r.text(&rest[..end]);
        }
        rest = &rest[end..];
    }
    r.end_link();
    while matches!(r.runs.last(), Some(Run::Break)) {
        r.runs.pop();
    }
    while matches!(r.runs.first(), Some(Run::Break)) {
        r.runs.remove(0);
    }
    r.runs
}

/// The rendered text alone (links as "text <address>", images as "[image: name]").
pub fn plain(html: &str) -> String {
    let mut s = String::new();
    for run in render(html) {
        match run {
            Run::Text { text, .. } => s += &text,
            Run::Link { text, href } => {
                if text.trim() == href.trim() {
                    s += &text;
                } else {
                    s += &format!("{text} <{href}>");
                }
            }
            Run::Image { name, .. } => s += &format!("[image: {name}]"),
            Run::Break => s += "\n",
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable() {
        let h = "<html><head><style>p{}</style></head><body><h1>Title</h1><p>Hello&nbsp;<b>there</b>,\n  see <a href=\"https://x.example/a?b=1&amp;c=2\">this</a>.</p><img src=\"cid:pic.png\"><ul><li>one</li><li>two</li></ul><table><tr><td>a</td><td>b</td></tr></table></body></html>";
        assert_eq!(plain(h), "Title\nHello there, see this <https://x.example/a?b=1&c=2>.\n[image: pic.png]\n• one\n• two\na\tb");
    }
}
