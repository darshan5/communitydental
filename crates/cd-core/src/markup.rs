//! The email side of 24.3's markup editor (MarkupEdit, MarkupL): HTML emails are written in the same markup as wiki
//! pages (tables, images, colour and font as [[...]] tags, * and # lists, XHTML tags) and translated to XHTML inside
//! the email master template (PrefName.EmailMasterTemplate). TranslateToXhtml's email path is ported string for
//! string, including the XmlDocument round trip that re-indents the result the way .NET's XmlWriter does.
use regex::Regex;

/// The image folder for [[img:name]] tags that are not web addresses (ImageStore.GetEmailImagePath), or its error.
pub type ImagePath<'a> = &'a mut dyn FnMut() -> Result<String, String>;

const ODWIKI_IMAGE: &str = r"\[\[(img:).+?\]\]";
const ODWIKI_COLOR: &str = r"(?s)\[\[(color:).*?\]\]";
const ODWIKI_FONT: &str = r"(?s)\[\[(font:).*?\]\]";
const ODWIKI_TABLE: &str = r"(?s)\{\|\n.+?\n\|\}";

/// .NET String.Split(string[] separators, options): at each position the first separator that matches wins.
fn net_split(s: &str, seps: &[&str], remove_empty: bool) -> Vec<String> {
    let mut out = vec![];
    let mut start = 0;
    let mut i = 0;
    let b = s.as_bytes();
    while i < b.len() {
        if let Some(sep) = seps.iter().find(|x| !x.is_empty() && s[i..].starts_with(**x)) {
            out.push(s[start..i].to_string());
            i += sep.len();
            start = i;
            continue;
        }
        i += s[i..].chars().next().map_or(1, |c| c.len_utf8());
    }
    out.push(s[start..].to_string());
    if remove_empty {
        out.retain(|x| !x.is_empty());
    }
    out
}

/// MiscUtils.IsValidHttpUri: an absolute http or https address (Uri.TryCreate's host rules approximated).
pub fn is_valid_http_uri(uri: &str) -> bool {
    let u = uri.trim();
    if u.is_empty() {
        return false;
    }
    let low = u.to_lowercase();
    let rest = if let Some(r) = low.strip_prefix("http://") {
        r
    } else if let Some(r) = low.strip_prefix("https://") {
        r
    } else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    !host.is_empty() && host.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '[' | ']'))
}

/// POut.String (MySQL escaping), which 24.3 applies to image names before joining them to the folder.
fn pout_string(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\'' => o += "\\'",
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\r' => o += "\\r",
            '\n' => o += "\\n",
            '\t' => o += "\\t",
            _ => o.push(c),
        }
    }
    o
}

/// MarkupEdit.GetImageNames.
pub fn image_names(markup: &str) -> Vec<String> {
    let re = Regex::new(ODWIKI_IMAGE).unwrap();
    re.find_iter(markup)
        .map(|m| {
            let v = m.as_str();
            v[v.find(':').map_or(0, |i| i + 1)..].trim_end_matches(']').to_string()
        })
        .collect()
}

/// MarkupEdit.TranslateEmailImages.
fn translate_email_images(mut s: String, image_path: ImagePath) -> Result<String, String> {
    for name in image_names(&s) {
        let full = if is_valid_http_uri(&name) { name.clone() } else { crate::images::combine(&[&image_path()?, &pout_string(&name)]) };
        s = s.replace(&format!("[[img:{name}]]"), &format!("<img src=\"{full}\"></img>"));
    }
    Ok(s)
}

/// MarkupEdit.GetHtmlTagRegex().IsMatch: `<\s*([^ >]+)[^>]*>.*?<\s*/\s*\1\s*>`, with the back-reference and the
/// backtracking into the tag name done by hand (the regex crate has neither).
pub fn has_html_tag(text: &str) -> bool {
    let c: Vec<char> = text.chars().collect();
    let n = c.len();
    for p in 0..n {
        if c[p] != '<' {
            continue;
        }
        // \s* (any length that leaves a name after it), then the name [^ >]+ of any length.
        let mut ws_end = p + 1;
        while ws_end < n && c[ws_end].is_whitespace() {
            ws_end += 1;
        }
        for name_start in p + 1..=ws_end {
            if name_start > p + 1 && !c[name_start - 1].is_whitespace() {
                break;
            }
            let mut run = name_start;
            while run < n && c[run] != ' ' && c[run] != '>' {
                run += 1;
            }
            for name_end in (name_start + 1..=run).rev() {
                // [^>]*> : the first '>' at or after the name's end.
                let Some(gt) = (name_end..n).find(|&i| c[i] == '>') else { continue };
                let name: &[char] = &c[name_start..name_end];
                // .*? up to the line's end, then <\s*/\s*name\s*>.
                let mut q = gt + 1;
                loop {
                    if closing_at(&c, q, name) {
                        return true;
                    }
                    if q >= n || c[q] == '\n' {
                        break;
                    }
                    q += 1;
                }
            }
        }
    }
    false
}

fn closing_at(c: &[char], mut i: usize, name: &[char]) -> bool {
    let n = c.len();
    if i >= n || c[i] != '<' {
        return false;
    }
    i += 1;
    while i < n && c[i].is_whitespace() {
        i += 1;
    }
    if i >= n || c[i] != '/' {
        return false;
    }
    i += 1;
    while i < n && c[i].is_whitespace() {
        i += 1;
    }
    if i + name.len() > n || c[i..i + name.len()] != *name {
        return false;
    }
    i += name.len();
    while i < n && c[i].is_whitespace() {
        i += 1;
    }
    i < n && c[i] == '>'
}

/// MarkupEdit.ContainsOdMarkupForEmail.
pub fn contains_od_markup_for_email(text: &str) -> bool {
    let img = Regex::new(&format!("(?s){ODWIKI_IMAGE}")).unwrap();
    [&img, &Regex::new(ODWIKI_COLOR).unwrap(), &Regex::new(ODWIKI_FONT).unwrap(), &Regex::new(ODWIKI_TABLE).unwrap()].iter().any(|r| r.is_match(text))
        || process_list(text, "#").map(|x| x != text).unwrap_or(true)
        || process_list(text, "*").map(|x| x != text).unwrap_or(true)
}

/// MarkupEdit.ContainsOdHtmlTags.
pub fn contains_od_html_tags(text: &str) -> bool {
    has_html_tag(text) || contains_od_markup_for_email(text)
}

/// MarkupEdit.ProcessList: lines starting with the prefix (* or #) become list items, also inside table cells.
pub fn process_list(s: &str, prefix: &str) -> Result<String, String> {
    let (tag, other) = match prefix {
        "#" => ("ol", "*"),
        "*" => ("ul", "#"),
        _ => ("", ""),
    };
    let re = Regex::new(r#"<td Width="\d+">(<p>(.+)</p>)</td>"#).unwrap();
    let mut lines: Vec<String> = s.split('\n').map(String::from).collect();
    let mut within = false;
    for i in 0..lines.len() {
        if !lines[i].contains(prefix) {
            continue;
        }
        lines[i] = lines[i].replace('\r', "");
        if let Some(m) = re.captures(&lines[i]) {
            let g2 = m[2].to_string();
            let mut cell = g2.replace("<br/>", "\n");
            cell = process_list(&cell, prefix)?;
            if cell.contains(other) {
                cell = process_list(&cell, other)?;
            }
            cell = cell.replace('\n', "<br/>");
            cell = reduce_tag_groupings_by_one(&cell, "<br/>")?;
            lines[i] = lines[i].replace(&g2, &cell);
        } else {
            let mut line = lines[i].clone();
            let mut add_start = false;
            let mut add_end = false;
            if let Some(x) = line.strip_prefix("<body>") {
                line = x.to_string();
                add_start = true;
            }
            if let Some(x) = line.strip_suffix("</body>") {
                line = x.to_string();
                add_end = true;
            }
            if !line.starts_with(prefix) {
                continue;
            }
            line = format!("<li><span class=\"ListItemContent\">{}</span></li>", &line[prefix.len()..]);
            if i == 0 || !within {
                line = format!("<{tag}>{line}");
                within = true;
            }
            if i == lines.len() - 1 || !lines[i + 1].starts_with(prefix) {
                line = format!("{line}</{tag}>");
                within = false;
            }
            if add_start {
                line = format!("<body>{line}");
            }
            if add_end {
                line += "</body>";
            }
            lines[i] = line;
        }
    }
    Ok(lines.join("\n"))
}

/// MarkupEdit.ReduceTagGroupingsByOne. Errors where 24.3's Substring throws.
fn reduce_tag_groupings_by_one(content: &str, tag: &str) -> Result<String, String> {
    if content.is_empty() || !content.contains(tag) || (!content.contains("<ol>") && !content.contains("<ul>") && !content.contains("</ol>") && !content.contains("</ul>")) {
        return Ok(content.to_string());
    }
    let mut start: i64 = content.find("<ol>").map_or(-1, |x| x as i64);
    if let Some(u) = content.find("<ul>") {
        if start == -1 || (u as i64) < start {
            start = u as i64;
        }
    }
    let mut end: i64 = content.rfind("</ol>").map_or(-1, |x| x as i64);
    if let Some(u) = content.rfind("</ul>") {
        if u as i64 > end {
            end = u as i64;
        }
    }
    let len = end + 5 - start;
    if start < 0 || len < 0 || (start + len) as usize > content.len() {
        return Err("Index and length must refer to a location within the string.\r\nParameter name: length".into());
    }
    let in_list = &content[start as usize..(start + len) as usize];
    let parts: Vec<String> = net_split(in_list, &[tag], false).into_iter().map(|x| if x.is_empty() { tag.to_string() } else { x }).collect();
    Ok(content.replace(in_list, &parts.concat()))
}

/// MarkupEdit.ProcessParagraph: wrapped in p tags, returns as br tags, leading spaces kept.
fn process_paragraph(paragraph: &str, starts_with_cr: bool, remove_trailing_cr: bool) -> String {
    let mut p = paragraph.to_string();
    if p.starts_with('\n') && !starts_with_cr {
        p.remove(0);
    }
    if p.is_empty() {
        return String::new();
    }
    if p.ends_with('\n') && remove_trailing_cr {
        p.pop();
    }
    let mut strp = String::new();
    if p.starts_with("<img") && (p.contains("transform:rotate(90") || p.contains("transform:rotate(270")) {
        strp += "<p style=\"";
        for x in p.split(' ').filter(|x| x.starts_with("height") || x.starts_with("width")) {
            let mut x = x.replace('=', ":").replace('"', "");
            x = if x.starts_with("height") { x.replace("height", "width") } else { x.replace("width", "height") };
            strp += &x;
            strp += ";";
        }
        strp += "\">";
    } else {
        strp += "<p>";
    }
    if p.starts_with(' ') && p.trim_start_matches(' ').starts_with('<') {
        p = format!("{{{{nbsp}}}}{}", &p[1..]);
    }
    p = p.replace('\n', "<br/>");
    p = format!("{strp}{p}</p>");
    p = p.replace("<p> ", "<p>{{nbsp}}");
    p = p.replace("<br/> ", "<br/>{{nbsp}}");
    p.replace("<br/></p>", "<br/>{{nbsp}}</p>")
}

/// The [[ ]] check: tags opened and not closed. Positions are counted in characters.
fn unclosed_brackets(markup: &str) -> Option<String> {
    let c: Vec<char> = markup.chars().collect();
    let mut stack = vec![];
    let mut i = 0;
    while i + 1 < c.len() {
        if c[i] == '[' && c[i + 1] == '[' {
            stack.push(i);
            i += 2;
            continue;
        }
        if c[i] == ']' && c[i + 1] == ']' {
            stack.pop();
            i += 2;
            continue;
        }
        i += 1;
    }
    let mut end = c.len();
    let mut found = vec![];
    while let Some(start) = stack.pop() {
        let mut s: String = c[start..end].iter().collect();
        if s.chars().count() > 50 {
            s = s.chars().take(50).collect::<String>() + "...";
        }
        found.push(s);
        end = start;
    }
    if found.is_empty() {
        return None;
    }
    let mut msg = String::new();
    for (n, s) in found.iter().rev().enumerate() {
        msg += &format!("\r\n{}: \"{}\"", n + 1, s);
    }
    Some(format!("Invalid markup syntax detected. The following have unclosed brackets:{msg}"))
}

/// The [[color:x|text]] and [[font:x|text]] tags as spans.
fn translate_spans(mut s: String, pattern: &str, style: &str) -> String {
    let re = Regex::new(pattern).unwrap();
    let matches: Vec<String> = re.find_iter(&s).map(|m| m.as_str().to_string()).collect();
    for m in matches {
        let tokens: Vec<&str> = m.split('|').collect();
        if tokens.len() < 2 {
            continue;
        }
        let head: Vec<&str> = tokens[0].split(':').collect();
        if head.len() != 2 {
            continue;
        }
        let mut t = format!("<span style=\"{style}:{};\">{}", head[1], tokens[1..].join("|"));
        t = t.trim_end_matches(']').to_string();
        t += "</span>";
        s = s.replace(&m, &t);
    }
    s
}

/// The {| ... |} tables as HTML tables.
fn translate_tables(mut s: String) -> Result<String, String> {
    let re = Regex::new(ODWIKI_TABLE).unwrap();
    let width_re = Regex::new(r#"(Width=")\d+"\|"#).unwrap();
    let matches: Vec<String> = re.find_iter(&s).map(|m| m.as_str().to_string()).collect();
    for orig in matches {
        let mut t = String::from("<table>\r\n");
        let mut widths: Vec<String> = vec![];
        for line in net_split(&orig, &["{|\n", "\n|-\n", "\n|}"], true) {
            if let Some(head) = line.strip_prefix('!') {
                t += "<tr>\r\n";
                widths.clear();
                for cell in net_split(head, &["!!"], false) {
                    if width_re.is_match(&cell) {
                        t += "<th ";
                        let w: String = cell.chars().skip(7).collect();
                        let q = w.find('"').ok_or("Length cannot be less than zero.\r\nParameter name: length")?;
                        let w = w[..q].to_string();
                        t += &format!("Width=\"{w}\">");
                        widths.push(w);
                        let bar = cell.find('|').map_or(0, |i| i + 1);
                        t += &process_paragraph(&cell[bar..], false, true);
                        t += "</th>\r\n";
                    } else {
                        t += "<th>";
                        t += &process_paragraph(&cell, false, true);
                        t += "</th>\r\n";
                    }
                }
                t += "</tr>\r\n";
            } else if line.trim() == "|-" {
            } else {
                t += "<tr>\r\n";
                let body: String = line.chars().skip(1).collect();
                for (c, cell) in net_split(&body, &["||"], false).iter().enumerate() {
                    let w = widths.get(c).ok_or("Index was out of range. Must be non-negative and less than the size of the collection.\r\nParameter name: index")?;
                    t += &format!("<td Width=\"{w}\">");
                    t += &process_paragraph(cell, true, false);
                    t += "</td>\r\n";
                }
                t += "</tr>\r\n";
            }
        }
        t += "</table>";
        s = s.replace(&orig, &t);
    }
    Ok(s)
}

/// The paragraph grouping: text and inline tags gathered into p elements, block tags left as siblings.
fn group_paragraphs(mut s: String) -> Result<String, String> {
    let mut out = String::from("<body>");
    s = s[6..].to_string();
    let mut starts_with_cr = s.starts_with('\n');
    let mut scan = 0usize;
    let tag_re = Regex::new(r"^<.*?>").unwrap();
    loop {
        let Some(i) = s[scan..].find('<').map(|x| x + scan) else { return Err("No tags found.".into()) };
        scan = i;
        if s[scan..].starts_with("</body>") {
            out += &process_paragraph(&s[..scan], starts_with_cr, true);
            break;
        }
        let m = tag_re.find(&s[scan..]).map(|m| m.as_str().to_string()).unwrap_or_default();
        if m.trim_matches(['<', '>']).ends_with('/') {
            return Err(format!("All elements must have a beginning and ending tag. Unexpected tag: {}", &s[scan..]));
        }
        let tag = net_split(&m, &["<", " ", ">"], true).into_iter().next().ok_or("Index was outside the bounds of the array.")?;
        let close = format!("</{tag}>");
        if !s.contains(&close) {
            return Err(format!("No ending tag: {}", &s[scan..]));
        }
        match tag.as_str() {
            "h1" | "h2" | "h3" | "ol" | "ul" | "table" | "img" => {
                if scan != 0 {
                    out += &process_paragraph(&s[..scan], starts_with_cr, true);
                    starts_with_cr = false;
                    s = s[scan..].to_string();
                    scan = 0;
                }
                let sib = s.find(&close).unwrap() + 3 + tag.len();
                if tag == "img" {
                    out += &process_paragraph(&s[..sib], starts_with_cr, true);
                } else {
                    out += &s[..sib];
                }
                s = s[sib..].to_string();
            }
            // a, b, div, i, span, and in emails any other tag: the paragraph goes on past its end.
            _ => {
                scan = s[scan..].find(&close).map(|x| x + scan).ok_or("No ending tag")? + 3 + tag.len();
            }
        }
    }
    out += "</body>";
    Ok(out)
}

/// MarkupEdit.TranslateToXhtml for email (isEmail true). `master` is the email master template when aggregating
/// (canAggregate), None to return the body alone.
pub fn translate_to_xhtml_email(markup: &str, master: Option<&str>, image_path: ImagePath) -> Result<String, String> {
    let mut s = markup.replace('&', "&amp;").replace("&amp;<", "&lt;").replace("&amp;>", "&gt;");
    s = format!("<body>{s}</body>");
    xml::parse(&s)?;
    if let Some(e) = unclosed_brackets(markup) {
        return Err(e);
    }
    s = translate_email_images(s, image_path)?;
    s = translate_spans(s, ODWIKI_COLOR, "color");
    s = translate_spans(s, ODWIKI_FONT, "font-family");
    s = translate_tables(s)?;
    s = process_list(&s, "*")?;
    s = process_list(&s, "#")?;
    let grouped = group_paragraphs(s)?;
    let doc = xml::parse(&grouped)?;
    let mut out = xml::write(&doc);
    out = out.replace("  ", "&nbsp;&nbsp;");
    out = out.replace("<td></td>", "<td>&nbsp;</td>");
    out = out.replace("<th></th>", "<th>&nbsp;</th>");
    out = out.replace("{{nbsp}}", "&nbsp;");
    out = out.replace("<p></p>", "<p>&nbsp;</p>");
    Ok(match master {
        Some(m) => m.replace("@@@body@@@", &out),
        None => out,
    })
}

/// MarkupL.ValidateMarkup for email (isEmail true): the checks Save in the Edit HTML window makes, with 24.3's
/// messages. `image_exists` answers whether an image file (folder joined with the name) exists; `list_exists` whether
/// a wiki list exists.
pub fn validate_markup_email(text: &str, for_saving: bool, image_path: ImagePath, image_exists: &mut dyn FnMut(&str) -> bool, list_exists: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
    let line_of = |idx: usize| text[..idx.min(text.len())].matches('\n').count();
    let mut s = text.replace('&', "&amp;").replace("&amp;<", "&lt;").replace("&amp;>", "&gt;");
    s = format!("<body>{s}</body>");
    xml::parse(&s)?;
    // Tag definitions on one line: (?<!&)<.*?> (single line mode).
    let b = text.as_bytes();
    let mut pos = 0;
    while let Some(i) = text[pos..].find('<').map(|x| x + pos) {
        if i > 0 && b[i - 1] == b'&' {
            pos = i + 1;
            continue;
        }
        let Some(j) = text[i + 1..].find('>').map(|x| x + i + 1) else { break };
        let v = &text[i..=j];
        if v.contains('\n') {
            return Err(format!("Error at line: {} - Tag definitions cannot contain a return line: {}", line_of(i), v.replace('\n', "")));
        }
        pos = j + 1;
    }
    let tag_re = |p: &str| Regex::new(p).unwrap();
    if for_saving {
        let folder = image_path().unwrap_or_default();
        for m in tag_re(r"\[\[(img:).*?\]\]").find_iter(text) {
            let name: String = m.as_str().chars().skip(6).collect::<String>().trim_matches(']').to_string();
            if is_valid_http_uri(&name) {
                continue;
            }
            let path = crate::images::combine(&[&folder, &name]);
            if !image_exists(&path) {
                return Err(format!("Error at line: {} - Not allowed to save because image does not exist:  {path}", line_of(m.start())));
            }
        }
    }
    for m in tag_re(r"\[\[(list:).*?\]\]").find_iter(text) {
        let name: String = m.as_str().chars().skip(7).collect::<String>().trim_matches(']').to_string();
        if !list_exists(&name) {
            return Err(format!("Error at line: {} - Wiki list does not exist in database: {name}", line_of(m.start())));
        }
    }
    for (i, line) in text.split('\n').enumerate() {
        let t = line.trim();
        for (ch, what) in [('*', "Stars"), ('#', "Hashes")] {
            if t.starts_with(ch) {
                if !line.starts_with(ch) {
                    return Err(format!("Error at line: {} - {what} used for lists may not have a space before them.", i + 1));
                }
                if t.starts_with(&format!("{ch} ")) {
                    return Err(format!("Error at line: {} - {what} used for lists may not have a space after them.", i + 1));
                }
            }
        }
    }
    for m in tag_re(r"\[\[.*?\]\]").find_iter(text) {
        let v = m.as_str();
        if v.contains('"') && !v.starts_with("[[color:") && !v.starts_with("[[font:") {
            return Err(format!("Error at line: {} - Link cannot contain double quotes: {v}", line_of(m.start())));
        }
        if ["[[img:", "[[keywords:", "[[file:", "[[folder:", "[[list:", "[[color:", "[[font:"].iter().any(|p| v.starts_with(p)) {
            continue;
        }
        if v.contains('|') {
            return Err(format!("Error at line: {} - Internal link cannot contain a pipe character: {v}", line_of(m.start())));
        }
    }
    let head_re = tag_re(r#"^(Width=")\d+"\|"#);
    for m in tag_re(ODWIKI_TABLE).find_iter(&s) {
        let lines = net_split(m.as_str(), &["{|\n", "\n|-\n", "\n|}"], true);
        let at = line_of(m.start());
        let first = lines.first().cloned().unwrap_or_default();
        if !first.starts_with('!') {
            return Err(format!("Error at line: {at} - The second line of a table markup section must start with ! to indicate column headers."));
        }
        if first.starts_with("! ") {
            return Err(format!("Error at line: {at} - In the table, at line 2, there cannot be a space after the first !"));
        }
        for cell in net_split(&first[1..], &["!!"], false) {
            if !head_re.is_match(&cell) {
                return Err(format!("Error at line: {at} - In the table markup, each header must be formatted like this: Width=\"#\"|..."));
            }
        }
        for (i, l) in lines.iter().enumerate().skip(1) {
            if !l.starts_with('|') {
                return Err(format!("Table rows must start with |.  At line {}, this was found instead:{l}", i + 1));
            }
        }
    }
    Ok(())
}

/// MarkupL.AddTag: the selection (character positions) wrapped in the tags; returns the text and the cursor
/// position after (between the tags when nothing was selected, after the closing tag otherwise).
pub fn add_tag(text: &str, start: usize, len: usize, open: &str, close: &str) -> (String, usize) {
    let c: Vec<char> = text.chars().collect();
    let start = start.min(c.len());
    let end = (start + len).min(c.len());
    let sel: String = c[start..end].iter().collect();
    let ins = format!("{open}{sel}{close}");
    let out: String = c[..start].iter().collect::<String>() + &ins + &c[end..].iter().collect::<String>();
    let cursor = if end == start { start + open.chars().count() } else { start + ins.chars().count() };
    (out, cursor)
}

/// The table FormEmailEdit's Table button starts a new table with (FormMarkupTableEdit's default).
pub const NEW_TABLE: &str = "{|\n!Width=\"100\"|Heading1!!Width=\"100\"|Heading2!!Width=\"100\"|Heading3\n|-\n|||||\n|-\n|||||\n|}";

/// The XmlDocument round trip: a strict XML 1.0 reader (as XmlDocument.Load with whitespace not preserved) and a
/// writer that indents as XmlWriter does with Indent (tab, "\n" new lines, no declaration).
pub mod xml {
    #[derive(Clone, Debug, PartialEq)]
    pub enum Node {
        Element { name: String, attrs: Vec<(String, String)>, children: Vec<Node>, empty: bool },
        Text(String),
        CData(String),
        Comment(String),
        Pi(String, String),
    }

    struct P<'a> {
        c: Vec<char>,
        i: usize,
        src: &'a str,
    }

    fn is_name_start(c: char) -> bool {
        c.is_alphabetic() || c == '_' || c == ':' || ('\u{C0}'..='\u{2FF}').contains(&c) && c != '\u{D7}' && c != '\u{F7}'
    }
    fn is_name_char(c: char) -> bool {
        is_name_start(c) || c.is_numeric() || matches!(c, '-' | '.' | '\u{B7}') || ('\u{300}'..='\u{36F}').contains(&c) || ('\u{203F}'..='\u{2040}').contains(&c)
    }
    fn is_xml_char(c: char) -> bool {
        matches!(c, '\t' | '\n' | '\r') || (c >= ' ' && c != '\u{FFFE}' && c != '\u{FFFF}')
    }

    impl P<'_> {
        /// Line and position (1-based) of a character index, as XmlException reports them.
        fn at(&self, i: usize) -> String {
            let line = self.c[..i.min(self.c.len())].iter().filter(|&&x| x == '\n').count() + 1;
            let start = self.c[..i.min(self.c.len())].iter().rposition(|&x| x == '\n').map_or(0, |p| p + 1);
            format!("Line {line}, position {}.", i - start + 1)
        }
        fn err<T>(&self, msg: &str, i: usize) -> Result<T, String> {
            let _ = self.src;
            Err(format!("{msg} {}", self.at(i)))
        }
        fn peek(&self) -> Option<char> {
            self.c.get(self.i).copied()
        }
        fn starts(&self, s: &str) -> bool {
            s.chars().enumerate().all(|(k, ch)| self.c.get(self.i + k) == Some(&ch))
        }
        fn ws(&mut self) -> bool {
            let s = self.i;
            while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
                self.i += 1;
            }
            self.i > s
        }
        fn name(&mut self) -> Result<String, String> {
            let s = self.i;
            match self.peek() {
                Some(c) if is_name_start(c) => self.i += 1,
                Some(c) => return self.err(&format!("Name cannot begin with the '{c}' character, hexadecimal value 0x{:X}.", c as u32), s),
                None => return self.err("Unexpected end of file has occurred.", s),
            }
            while matches!(self.peek(), Some(c) if is_name_char(c)) {
                self.i += 1;
            }
            Ok(self.c[s..self.i].iter().collect())
        }
        fn reference(&mut self) -> Result<char, String> {
            let s = self.i;
            self.i += 1;
            let mut body = String::new();
            while let Some(c) = self.peek() {
                if c == ';' {
                    break;
                }
                if body.len() > 12 || c.is_whitespace() || c == '<' || c == '&' {
                    return self.err("An error occurred while parsing EntityName.", self.i);
                }
                body.push(c);
                self.i += 1;
            }
            if self.peek() != Some(';') {
                return self.err("Unexpected end of file while parsing Name has occurred.", self.i);
            }
            self.i += 1;
            let ch = match body.as_str() {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                b if b.starts_with("#x") => u32::from_str_radix(&b[2..], 16).ok().and_then(char::from_u32),
                b if b.starts_with('#') => b[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => return self.err(&format!("Reference to undeclared entity '{body}'."), s),
            };
            match ch {
                Some(c) if is_xml_char(c) => Ok(c),
                _ => self.err("Invalid character reference.", s),
            }
        }
        fn element(&mut self, ns: &mut Vec<Vec<String>>) -> Result<Node, String> {
            let open_at = self.i;
            self.i += 1;
            let name = self.name()?;
            let mut attrs: Vec<(String, String)> = vec![];
            let empty;
            loop {
                let had_ws = self.ws();
                match self.peek() {
                    Some('>') => {
                        self.i += 1;
                        empty = false;
                        break;
                    }
                    Some('/') if self.starts("/>") => {
                        self.i += 2;
                        empty = true;
                        break;
                    }
                    None => return self.err("Unexpected end of file has occurred.", self.i),
                    Some(_) if !had_ws => return self.err("'\"' is an unexpected token. Expecting white space.", self.i),
                    Some(_) => {
                        let an_at = self.i;
                        let an = self.name()?;
                        self.ws();
                        if self.peek() != Some('=') {
                            return self.err(&format!("'{}' is an unexpected token. The expected token is '='.", self.peek().unwrap_or(' ')), self.i);
                        }
                        self.i += 1;
                        self.ws();
                        let q = match self.peek() {
                            Some(q @ ('"' | '\'')) => q,
                            Some(c) => return self.err(&format!("'{c}' is an unexpected token. The expected token is '\"' or '''."), self.i),
                            None => return self.err("Unexpected end of file has occurred.", self.i),
                        };
                        self.i += 1;
                        let mut v = String::new();
                        loop {
                            match self.peek() {
                                None => return self.err("Unexpected end of file has occurred.", self.i),
                                Some(c) if c == q => {
                                    self.i += 1;
                                    break;
                                }
                                Some('<') => return self.err("'<', hexadecimal value 0x3C, is an invalid attribute character.", self.i),
                                Some('&') => v.push(self.reference()?),
                                Some('\t' | '\n' | '\r') => {
                                    v.push(' ');
                                    self.i += 1;
                                }
                                Some(c) if !is_xml_char(c) => return self.err(&format!("'{}', hexadecimal value 0x{:02X}, is an invalid character.", c, c as u32), self.i),
                                Some(c) => {
                                    v.push(c);
                                    self.i += 1;
                                }
                            }
                        }
                        if attrs.iter().any(|a| a.0 == an) {
                            return self.err(&format!("'{an}' is a duplicate attribute name."), an_at);
                        }
                        attrs.push((an, v));
                    }
                }
            }
            // Namespaces: a prefix must be declared on the element or above it.
            let declared: Vec<String> = attrs.iter().filter_map(|a| a.0.strip_prefix("xmlns:").map(String::from)).collect();
            ns.push(declared);
            let check = |n: &str, is_attr: bool| -> Option<String> {
                let parts: Vec<&str> = n.split(':').collect();
                if parts.len() > 2 || parts.iter().any(|x| x.is_empty()) {
                    return Some(format!("The '{}' character, hexadecimal value 0x3A, cannot be included in a name.", ':'));
                }
                if parts.len() == 2 {
                    let p = parts[0];
                    if p == "xml" || (is_attr && p == "xmlns") || ns.iter().any(|d| d.iter().any(|x| x == p)) {
                        return None;
                    }
                    return Some(format!("'{p}' is an undeclared prefix."));
                }
                None
            };
            if let Some(e) = check(&name, false) {
                return self.err(&e, open_at + 1);
            }
            for a in &attrs {
                if let Some(e) = check(&a.0, true) {
                    return self.err(&e, open_at + 1);
                }
            }
            let mut children = vec![];
            if !empty {
                loop {
                    let Some(c) = self.peek() else {
                        return self.err(&format!("Unexpected end of file has occurred. The following elements are not closed: {name}."), self.i);
                    };
                    if c == '<' {
                        if self.starts("</") {
                            let at = self.i;
                            self.i += 2;
                            let end = self.name()?;
                            self.ws();
                            if self.peek() != Some('>') {
                                return self.err("'>' expected.", self.i);
                            }
                            self.i += 1;
                            if end != name {
                                let (l, p) = {
                                    let a = self.at(open_at + 1);
                                    (a.clone(), a)
                                };
                                let _ = p;
                                let line_pos = l.trim_end_matches('.').replace("Line ", "line ").replace(", position", " position");
                                return self.err(&format!("The '{name}' start tag on {line_pos} does not match the end tag of '{end}'."), at + 2);
                            }
                            break;
                        } else if self.starts("<!--") {
                            let s = self.i + 4;
                            self.i = s;
                            while !self.starts("-->") {
                                if self.peek().is_none() {
                                    return self.err("Unexpected end of file while parsing Comment has occurred.", self.i);
                                }
                                if self.starts("--") {
                                    return self.err("An XML comment cannot contain '--', and '-' cannot be the last character.", self.i);
                                }
                                self.i += 1;
                            }
                            children.push(Node::Comment(self.c[s..self.i].iter().collect()));
                            self.i += 3;
                        } else if self.starts("<![CDATA[") {
                            let s = self.i + 9;
                            self.i = s;
                            while !self.starts("]]>") {
                                if self.peek().is_none() {
                                    return self.err("Unexpected end of file while parsing CDATA has occurred.", self.i);
                                }
                                self.i += 1;
                            }
                            children.push(Node::CData(self.c[s..self.i].iter().collect()));
                            self.i += 3;
                        } else if self.starts("<?") {
                            let at = self.i;
                            self.i += 2;
                            let target = self.name()?;
                            if target.eq_ignore_ascii_case("xml") {
                                return self.err("Unexpected XML declaration. The XML declaration must be the first node in the document, and no white space characters are allowed to appear before it.", at + 2);
                            }
                            self.ws();
                            let s = self.i;
                            while !self.starts("?>") {
                                if self.peek().is_none() {
                                    return self.err("Unexpected end of file while parsing PI has occurred.", self.i);
                                }
                                self.i += 1;
                            }
                            children.push(Node::Pi(target, self.c[s..self.i].iter().collect()));
                            self.i += 2;
                        } else if self.starts("<!") {
                            return self.err("Unexpected DTD declaration.", self.i);
                        } else {
                            children.push(self.element(ns)?);
                        }
                    } else {
                        let mut t = String::new();
                        while let Some(c) = self.peek() {
                            if c == '<' {
                                break;
                            }
                            if c == '&' {
                                t.push(self.reference()?);
                                continue;
                            }
                            if !is_xml_char(c) {
                                return self.err(&format!("'{}', hexadecimal value 0x{:02X}, is an invalid character.", c.escape_default(), c as u32), self.i);
                            }
                            t.push(c);
                            self.i += 1;
                        }
                        // Whitespace-only text is dropped (XmlDocument.PreserveWhitespace is false).
                        if !t.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r')) {
                            match children.last_mut() {
                                Some(Node::Text(prev)) => prev.push_str(&t),
                                _ => children.push(Node::Text(t)),
                            }
                        }
                    }
                }
            }
            ns.pop();
            Ok(Node::Element { name, attrs, children, empty })
        }
    }

    /// XmlDocument.Load: the root element, or XmlException's message. Line ends are normalized first.
    pub fn parse(src: &str) -> Result<Node, String> {
        let norm = src.replace("\r\n", "\n").replace('\r', "\n");
        let mut p = P { c: norm.chars().collect(), i: 0, src };
        p.ws();
        if p.peek() != Some('<') || p.starts("</") || p.starts("<!") || p.starts("<?") {
            return p.err("Data at the root level is invalid.", p.i);
        }
        let root = p.element(&mut vec![])?;
        p.ws();
        if p.i < p.c.len() {
            if p.peek() == Some('<') {
                return p.err("There are multiple root elements.", p.i + 1);
            }
            return p.err("Data at the root level is invalid.", p.i);
        }
        Ok(root)
    }

    struct W {
        out: String,
        level: usize,
        mixed: bool,
        stack: Vec<bool>,
        text_pos: usize,
        content_pos: usize,
    }

    impl W {
        fn indent(&mut self) {
            self.out.push('\n');
            for _ in 0..self.level {
                self.out.push('\t');
            }
        }
        fn node(&mut self, n: &Node) {
            match n {
                Node::Element { name, attrs, children, empty } => {
                    if !self.mixed && self.text_pos != self.out.len() {
                        self.indent();
                    }
                    self.level += 1;
                    self.stack.push(self.mixed);
                    self.out.push('<');
                    self.out += name;
                    for (k, v) in attrs {
                        self.out += &format!(" {k}=\"");
                        for c in v.chars() {
                            match c {
                                '&' => self.out += "&amp;",
                                '<' => self.out += "&lt;",
                                '>' => self.out += "&gt;",
                                '"' => self.out += "&quot;",
                                '\t' => self.out += "&#x9;",
                                '\n' => self.out += "&#xA;",
                                '\r' => self.out += "&#xD;",
                                c => self.out.push(c),
                            }
                        }
                        self.out.push('"');
                    }
                    self.mixed = if self.level == 1 { false } else { *self.stack.last().unwrap() };
                    self.out.push('>');
                    self.content_pos = self.out.len();
                    for c in children {
                        self.node(c);
                    }
                    self.level -= 1;
                    if *empty && children.is_empty() {
                        self.mixed = self.stack.pop().unwrap();
                        self.out.pop();
                        self.out += " />";
                    } else {
                        if !self.mixed && self.content_pos != self.out.len() && self.text_pos != self.out.len() {
                            self.indent();
                        }
                        self.mixed = self.stack.pop().unwrap();
                        self.out += &format!("</{name}>");
                    }
                }
                Node::Text(t) => {
                    self.mixed = true;
                    for c in t.chars() {
                        match c {
                            '&' => self.out += "&amp;",
                            '<' => self.out += "&lt;",
                            '>' => self.out += "&gt;",
                            c => self.out.push(c),
                        }
                    }
                    self.text_pos = self.out.len();
                }
                Node::CData(t) => {
                    self.mixed = true;
                    self.out += &format!("<![CDATA[{t}]]>");
                    self.text_pos = self.out.len();
                }
                Node::Comment(t) => {
                    if !self.mixed && self.text_pos != self.out.len() {
                        self.indent();
                    }
                    self.out += &format!("<!--{t}-->");
                }
                Node::Pi(n, t) => {
                    if !self.mixed && self.text_pos != self.out.len() {
                        self.indent();
                    }
                    self.out += &format!("<?{n} {t}?>");
                }
            }
        }
    }

    /// doc.WriteTo(XmlWriter) with Indent, IndentChars "\t", NewLineChars "\n", OmitXmlDeclaration.
    pub fn write(root: &Node) -> String {
        let mut w = W { out: String::new(), level: 0, mixed: false, stack: vec![], text_pos: 0, content_pos: 0 };
        w.node(root);
        w.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(s: &str) -> Result<String, String> {
        translate_to_xhtml_email(s, None, &mut || Err("Must be using AtoZ folders.".to_string()))
    }

    #[test]
    fn plain_and_indent() {
        assert_eq!(tr("Hello").unwrap(), "<body>\n\t<p>Hello</p>\n</body>");
        assert_eq!(tr("<b>x</b><br/>").is_err(), true);
        assert_eq!(tr("a\nb").unwrap(), "<body>\n\t<p>a<br />b</p>\n</body>");
        assert_eq!(tr("<b>x</b>\ny").unwrap(), "<body>\n\t<p>\n\t\t<b>x</b>\n\t\t<br />y</p>\n</body>");
    }

    #[test]
    fn html_tag_regex() {
        assert!(has_html_tag("<b>x</b>"));
        assert!(has_html_tag("<ab>x</a>"));
        assert!(!has_html_tag("<b>x\n</b>"));
        assert!(!has_html_tag("a < b > c"));
    }
}
