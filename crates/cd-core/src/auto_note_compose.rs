//! FrmAutoNoteCompose: an auto note's text with its prompts answered one by one (FrmAutoNotePromptText for "Text"
//! prompts, FrmAutoNotePromptList for "OneResponse" and "MultiResponse" ones), a nested auto note when a one-response
//! answer names one ("text : {Auto Note Name}"), Back to the previous prompt, and the category tree to insert more
//! notes. 24.3 runs the prompts as a recursive loop of modal windows (PromptForAutoNotes); here the same loop is a
//! state machine the window drives one answer at a time, with the same text positions, start locations and lengths,
//! including its quirks (a nested note's length counts only its answers; Back restores the previous prompt's tag).
use crate::{Result, Session};
use cd_model::*;

/// Which prompt window asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    One,
    Multi,
}

/// The prompt the window shows now.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// The prompt's Descript (the name in [Prompt:"..."]).
    pub descript: String,
    /// ControlLabel.
    pub label: String,
    pub kind: Kind,
    /// The list's options (ControlOptions split on CR LF, blank lines left out).
    pub options: Vec<String>,
    /// The text box's starting text (Text prompts): the previous answer when going back to it, else ControlOptions.
    pub text: String,
    /// The options selected at the start (the previous answer when going back to it).
    pub selected: Vec<usize>,
    /// Back is shown (not on the first prompt).
    pub can_back: bool,
    /// Remove Prompt is enabled (off when ProcNoteSigsBlockedAutoNoteIncomplete is on).
    pub can_remove: bool,
}

/// The prompt window's answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Text prompt's Next or OK with the box's text; a list's Preview OK with its edited text.
    Text(String),
    /// Remove Prompt: the prompt goes away with no text.
    Remove,
    /// Text prompt's Skip For Now; a list's Next with nothing selected: the prompt stays in the text.
    Skip,
    /// A list's double-click, Enter or Next with these options (indexes into Ask::options, in list order).
    Pick(Vec<usize>),
    Back,
    /// Exit (after "Abort autonote entry?"): every prompt left as it is.
    Exit,
}

#[derive(Clone, Debug)]
struct Item {
    prompt: String,
    resp: String,
    start: i64,
    end: i64,
}

#[derive(Clone, Debug, Default)]
struct Frame {
    matches: Vec<String>,
    i: i64,
    start_loc: i64,
    stack: Vec<i64>,
    items: Vec<Item>,
    ret_val: i64,
    /// The current prompt's position (idxMatch).
    cur: i64,
    /// Waiting for a nested auto note: the position after the response text (idxMatch moved past it).
    nested: Option<i64>,
}

/// A tree row: a category with its children, or an auto note.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Cat(Def, Vec<Node>),
    Note(AutoNote),
}

/// The compose window.
#[derive(Clone, Debug, Default)]
pub struct Compose {
    /// textRichMain, as UTF-16-like code points (24.3 indexes the string).
    text: Vec<char>,
    frames: Vec<Frame>,
    controls: Vec<AutoNoteControl>,
    notes: Vec<AutoNote>,
    /// The prompt being asked, if any.
    pub ask: Option<Ask>,
    /// The cursor (SelectionStart); ResetTextMain puts it at the end.
    selection: i64,
    block_remove: bool,
    pub tree: Vec<Node>,
    /// Expanded category DefNums.
    pub expanded: Vec<i64>,
    pref: Option<UserOdPref>,
}

fn prompt_regex() -> regex::Regex {
    regex::Regex::new(r#"\[Prompt:"[a-zA-Z_0-9 ]+"\]"#).unwrap()
}

/// Whether a text holds an auto note prompt (the check before FormSheetFillEdit opens the compose window).
pub fn has_prompt(text: &str) -> bool {
    prompt_regex().is_match(text)
}

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

fn index_of(hay: &[char], needle: &[char], from: i64) -> i64 {
    if from < 0 || from as usize > hay.len() || needle.is_empty() {
        return -1;
    }
    let from = from as usize;
    if needle.len() > hay.len() {
        return -1;
    }
    (from..=hay.len() - needle.len()).find(|&k| hay[k..k + needle.len()] == *needle).map_or(-1, |k| k as i64)
}

fn slice(v: &[char], a: i64, b: i64) -> Vec<char> {
    let a = a.clamp(0, v.len() as i64) as usize;
    let b = b.clamp(a as i64, v.len() as i64) as usize;
    v[a..b].to_vec()
}

impl Compose {
    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    /// The user typed in the box.
    pub fn set_text(&mut self, t: &str) {
        self.text = chars(t);
        self.selection = self.text.len() as i64;
    }

    /// The Save button shows when there is text.
    pub fn can_save(&self) -> bool {
        !self.text().trim().is_empty()
    }

    fn control(&self, descript: &str) -> Option<&AutoNoteControl> {
        self.controls.iter().find(|c| c.descript == descript)
    }

    /// GetAutoNoteName: the first "{name}" in the answer that names an auto note.
    fn auto_note_name(&self, resp: &[char]) -> String {
        let mut stack: Vec<usize> = vec![];
        for (pos, &c) in resp.iter().enumerate() {
            if c == '{' {
                stack.push(pos);
                continue;
            }
            if c != '}' || stack.is_empty() {
                continue;
            }
            let open = *stack.last().unwrap();
            let len = pos - open;
            if len < 1 {
                stack.pop();
                continue;
            }
            let name: String = resp[open + 1..open + len].iter().collect();
            if !name.is_empty() && self.notes.iter().any(|n| n.auto_note_name == name) {
                return name;
            }
            stack.pop();
        }
        String::new()
    }

    /// PromptForAutoNotes' start: the note goes in at the cursor, then its prompts are asked.
    pub fn insert_note(&mut self, note: &str) {
        let n = chars(note);
        let sel = self.selection;
        let len = self.text.len() as i64;
        if sel == 0 {
            let mut t = n.clone();
            t.extend(self.text.iter());
            self.text = t;
        } else if sel == len - 1 || sel == -1 || sel > len - 1 {
            self.text.extend(n.iter());
        } else {
            let mut t = slice(&self.text, 0, sel);
            t.extend(n.iter());
            t.extend(slice(&self.text, sel, len));
            self.text = t;
        }
        let re = prompt_regex();
        let matches: Vec<String> = re
            .find_iter(note)
            .map(|m| m.as_str().to_string())
            .filter(|m| {
                let d = &m[9..m.len() - 2];
                self.control(d).is_some()
            })
            .collect();
        self.frames.push(Frame { matches, i: 0, start_loc: 0, stack: vec![0], ..Default::default() });
        self.advance();
    }

    fn reset_text(&mut self) {
        self.selection = self.text.len() as i64;
    }

    /// The loop: the next prompt found in the text from the start location, or the end of a level.
    fn advance(&mut self) {
        loop {
            let Some(fr) = self.frames.last_mut() else {
                self.ask = None;
                return;
            };
            if fr.i < 0 {
                fr.i = 0;
            }
            if fr.i as usize >= fr.matches.len() {
                let ret = fr.ret_val;
                self.frames.pop();
                self.reset_text();
                if self.frames.is_empty() {
                    self.ask = None;
                    return;
                }
                self.resume_nested(ret);
                continue;
            }
            let m = chars(&fr.matches[fr.i as usize]);
            let idx = index_of(&self.text, &m, fr.start_loc);
            if idx == -1 || idx > self.text.len() as i64 {
                fr.i += 1;
                continue;
            }
            fr.start_loc = idx + 1;
            fr.cur = idx;
            let descript: String = m[9..m.len() - 2].iter().collect();
            let prev = fr.items.get(fr.i as usize).map(|x| x.resp.clone());
            let can_back = fr.i > 0;
            let Some(c) = self.control(&descript).cloned() else {
                self.frames.last_mut().unwrap().i += 1;
                continue;
            };
            let kind = match c.control_type.as_str() {
                "Text" => Kind::Text,
                "OneResponse" => Kind::One,
                "MultiResponse" => Kind::Multi,
                _ => {
                    // An unknown type answers nothing: the loop's tail runs with an empty response.
                    self.finish(String::new(), false);
                    continue;
                }
            };
            let options: Vec<String> = c.control_options.split("\r\n").filter(|s| !s.is_empty()).map(|s| s.to_string()).collect();
            let prev_s = prev.clone().unwrap_or_default();
            let selected: Vec<usize> = match kind {
                Kind::Multi => {
                    let lines: Vec<&str> = prev_s.split(", ").filter(|s| !s.is_empty()).collect();
                    (0..options.len()).filter(|&k| lines.contains(&options[k].as_str())).collect()
                }
                Kind::One => (0..options.len()).filter(|&k| options[k] == prev_s).collect(),
                Kind::Text => vec![],
            };
            let text = if kind == Kind::Text {
                if prev_s.is_empty() {
                    c.control_options.clone()
                } else {
                    prev_s
                }
            } else {
                String::new()
            };
            self.ask = Some(Ask { descript, label: c.control_label.clone(), kind, options, text, selected, can_back, can_remove: !self.block_remove });
            return;
        }
    }

    /// GoBack: the previous answer taken out and its prompt put back, then that prompt asked again.
    fn go_back(&mut self) {
        let fr = self.frames.last_mut().unwrap();
        let pos = fr.i as usize;
        if pos >= 1 && pos - 1 < fr.items.len() {
            let it = &mut fr.items[pos - 1];
            let mut t = slice(&self.text, 0, it.start);
            t.extend(chars(&it.prompt));
            t.extend(slice(&self.text, it.start + it.end, self.text.len() as i64));
            self.text = t;
            if it.resp == it.prompt {
                it.resp.clear();
            }
        }
        fr.stack.pop();
        fr.start_loc = *fr.stack.last().unwrap_or(&0);
        // i -= 2, then the loop's i++.
        fr.i -= 1;
    }

    /// The answer added to the level's items (or replacing the item when it came back to this prompt).
    fn record(&mut self, resp: &str) {
        let fr = self.frames.last_mut().unwrap();
        let i = fr.i as usize;
        let len = resp.chars().count() as i64;
        let prompt = fr.matches[i].clone();
        if fr.items.len() > i {
            fr.ret_val -= fr.items[i].end;
            fr.ret_val += len;
            fr.items[i] = Item { prompt: fr.items[i].prompt.clone(), resp: resp.to_string(), start: fr.cur, end: len };
        } else {
            fr.ret_val += len;
            fr.items.push(Item { prompt, resp: resp.to_string(), start: fr.cur, end: len });
        }
    }

    /// The loop's tail: the answer replaces the prompt in the text, the start location stack, then the next prompt.
    fn finish(&mut self, resp: String, is_auto_note: bool) {
        let fr = self.frames.last_mut().unwrap();
        let idx = fr.cur;
        let plen = fr.matches[fr.i as usize].chars().count() as i64;
        let r = chars(&resp);
        let rlen = r.len() as i64;
        let len = self.text.len() as i64;
        let mut t = slice(&self.text, 0, idx);
        t.extend(r.iter());
        if !is_auto_note && len > idx + plen {
            t.extend(slice(&self.text, idx + plen, len));
        } else if is_auto_note && len > idx + rlen {
            t.extend(slice(&self.text, idx + rlen, len));
            fr.start_loc += rlen - 1;
        }
        self.text = t;
        let fr = self.frames.last_mut().unwrap();
        if resp.is_empty() {
            fr.start_loc = *fr.stack.last().unwrap_or(&0);
        }
        let s = fr.start_loc;
        fr.stack.push(s);
        fr.i += 1;
        self.reset_text();
    }

    /// Back from a nested auto note with the length of what it added (its answers' lengths).
    fn resume_nested(&mut self, added: i64) {
        let fr = self.frames.last_mut().unwrap();
        let idx = fr.nested.take().unwrap_or(fr.cur);
        fr.cur = idx;
        let resp: String = slice(&self.text, idx, idx + added).iter().collect();
        let len = resp.chars().count() as i64;
        let i = fr.i as usize;
        fr.ret_val += len;
        if fr.items.len() > i {
            fr.ret_val -= fr.items[i].end;
            fr.items[i].resp = resp.clone();
            fr.items[i].start = idx;
            fr.items[i].end = len;
        } else {
            let prompt = fr.matches[i].clone();
            fr.items.push(Item { prompt, resp: resp.clone(), start: idx, end: len });
        }
        self.finish(resp, true);
    }

    /// The prompt window closed with this answer.
    pub fn answer(&mut self, a: Answer) {
        let Some(ask) = self.ask.take() else { return };
        let tag = format!("[Prompt:\"{}\"]", ask.descript);
        match a {
            Answer::Exit => {
                // return -1 all the way up: the text stays as it is.
                self.frames.clear();
                self.reset_text();
                return;
            }
            Answer::Back => {
                self.go_back();
                self.advance();
                return;
            }
            _ => {}
        }
        let resp = match (&a, ask.kind) {
            (Answer::Text(t), _) => t.clone(),
            (Answer::Remove, _) => String::new(),
            (Answer::Skip, _) => tag.clone(),
            (Answer::Pick(v), _) if v.is_empty() => tag.clone(),
            (Answer::Pick(v), _) => v.iter().filter_map(|&k| ask.options.get(k).cloned()).collect::<Vec<_>>().join(", "),
            _ => String::new(),
        };
        if ask.kind == Kind::One {
            let name = self.auto_note_name(&chars(&resp));
            if !name.is_empty() {
                let note = self.notes.iter().find(|n| n.auto_note_name == name).map(|n| n.main_text.clone()).unwrap_or_default();
                let note = note.trim_end_matches('\n').trim_end_matches('\r').to_string();
                // The response comes out of the text; only its text left of ':' (with CR LF) stays.
                let colon = resp.find(':');
                let resp_text: Vec<char> = colon.map_or(vec![], |c| chars(&format!("{}\r\n", &resp[..c])));
                let fr = self.frames.last_mut().unwrap();
                let idx = fr.cur;
                let plen = fr.matches[fr.i as usize].chars().count() as i64;
                let len = self.text.len() as i64;
                let mut t = slice(&self.text, 0, idx);
                t.extend(resp_text.iter());
                if len > idx + plen {
                    t.extend(slice(&self.text, idx + plen, len));
                }
                let idx = idx + resp_text.len() as i64;
                fr.nested = Some(idx);
                self.text = t;
                self.selection = idx;
                self.insert_note(&note);
                return;
            }
        }
        self.record(&resp);
        self.finish(resp, false);
        self.advance();
    }
}

impl Session {
    /// The compose window's Load: the categories and notes for the tree, the expanded categories from the user's
    /// preference; then the note's prompts when it was opened with one (FrmAutoNoteCompose_Shown).
    pub fn auto_note_compose_open(&mut self, note: &str) -> Result<Compose> {
        let defs = self.db.select::<Def>("WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder", (DefCat::AutoNoteCats.0,))?;
        let notes = self.db.select::<AutoNote>("ORDER BY AutoNoteName", ())?;
        let controls = self.db.select::<AutoNoteControl>("ORDER BY Descript", ())?;
        let pref = self
            .db
            .select::<UserOdPref>("WHERE UserNum = ? AND FkeyType = ? ORDER BY UserOdPrefNum", (self.user.user_num, UserOdFkeyType::AutoNoteExpandedCats.0))?
            .into_iter()
            .next();
        let expanded: Vec<i64> = pref.as_ref().map_or(vec![], |p| p.value_string.split(',').filter(|x| !x.is_empty() && *x != "0").map(|x| x.trim().parse().unwrap_or(0)).collect());
        let block_remove = self.db.pref("ProcNoteSigsBlockedAutoNoteIncomplete")?.as_deref() == Some("1");
        let cat_nums: Vec<i64> = defs.iter().map(|d| d.def_num).collect();
        fn node(d: &Def, defs: &[Def], notes: &[AutoNote]) -> Node {
            let mut kids: Vec<Node> = defs.iter().filter(|x| x.item_value == d.def_num.to_string()).map(|x| node(x, defs, notes)).collect();
            kids.extend(notes.iter().filter(|n| n.category == d.def_num).map(|n| Node::Note(n.clone())));
            // OrderBy(Tag is AutoNote): folders first, each group as it was (ThenBy the item's empty Name).
            kids.sort_by_key(|k| matches!(k, Node::Note(_)));
            Node::Cat(d.clone(), kids)
        }
        let mut tree: Vec<Node> = defs
            .iter()
            .filter(|d| d.item_value.trim().is_empty() || !cat_nums.contains(&d.item_value.trim().parse::<i64>().unwrap_or(0)))
            .map(|d| node(d, &defs, &notes))
            .collect();
        tree.extend(notes.iter().filter(|n| n.category == 0 || !cat_nums.contains(&n.category)).map(|n| Node::Note(n.clone())));
        let mut c = Compose { notes, controls, tree, expanded, pref, block_remove, ..Default::default() };
        if !note.is_empty() {
            c.insert_note(note);
        }
        Ok(c)
    }

    /// The window closing (FormClosing, Save or not): the expanded categories saved for the user, in the tree's
    /// order, with the UserOdPrefs signal when the row is new or changed.
    /// Returns the signal it inserted, if any.
    pub fn auto_note_compose_close(&mut self, c: &Compose) -> Result<Option<i64>> {
        fn cats(nodes: &[Node], out: &mut Vec<i64>) {
            for n in nodes {
                if let Node::Cat(d, kids) = n {
                    out.push(d.def_num);
                    cats(kids, out);
                }
            }
        }
        let mut all = vec![];
        cats(&c.tree, &mut all);
        let value = all.iter().filter(|n| c.expanded.contains(n)).map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let signal = |s: &mut Session| -> Result<Option<i64>> {
            let mut sig = Signalod { i_type: InvalidType::UserOdPrefs, f_key: s.user.user_num, f_key_type: "UserOd".into(), ..Default::default() };
            s.db.insert(&mut sig)?;
            Ok(Some(sig.signal_num))
        };
        match &c.pref {
            None => {
                let mut p = UserOdPref { user_num: self.user.user_num, fkey_type: UserOdFkeyType::AutoNoteExpandedCats, value_string: value, ..Default::default() };
                self.db.insert(&mut p)?;
                signal(self)
            }
            Some(old) => {
                let mut p = old.clone();
                p.value_string = value;
                if self.db.update(&p, old)? {
                    signal(self)
                } else {
                    Ok(None)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compose(controls: Vec<(&str, &str, &str, &str)>, notes: Vec<(&str, &str)>) -> Compose {
        Compose {
            controls: controls
                .into_iter()
                .map(|(d, t, l, o)| AutoNoteControl { descript: d.into(), control_type: t.into(), control_label: l.into(), control_options: o.into(), ..Default::default() })
                .collect(),
            notes: notes.into_iter().map(|(n, m)| AutoNote { auto_note_name: n.into(), main_text: m.into(), ..Default::default() }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn text_one_and_multi_prompts() {
        let mut c = compose(
            vec![("Anes", "OneResponse", "Anesthetic?", "Lido\r\nSepto\r\n"), ("Tooth", "Text", "Which tooth?", "3"), ("Mat", "MultiResponse", "Materials", "A\r\nB\r\nC")],
            vec![],
        );
        c.insert_note("Used [Prompt:\"Anes\"] on [Prompt:\"Tooth\"] with [Prompt:\"Mat\"]. [Prompt:\"Missing\"]");
        let a = c.ask.clone().unwrap();
        assert_eq!((a.kind, a.options.len(), a.can_back), (Kind::One, 2, false));
        c.answer(Answer::Pick(vec![1]));
        assert_eq!(c.ask.as_ref().unwrap().text, "3");
        c.answer(Answer::Text("14".into()));
        c.answer(Answer::Pick(vec![0, 2]));
        assert!(c.ask.is_none());
        assert_eq!(c.text(), "Used Septo on 14 with A, C. [Prompt:\"Missing\"]");
    }

    #[test]
    fn skip_remove_back_and_exit() {
        let mut c = compose(vec![("P1", "Text", "1", ""), ("P2", "Text", "2", "")], vec![]);
        c.insert_note("[Prompt:\"P1\"]-[Prompt:\"P2\"]");
        c.answer(Answer::Text("one".into()));
        assert!(c.ask.as_ref().unwrap().can_back);
        c.answer(Answer::Back);
        // Back to P1 with its previous answer in the box, and P1's tag back in the text.
        assert_eq!(c.ask.as_ref().unwrap().descript, "P1");
        assert_eq!(c.ask.as_ref().unwrap().text, "one");
        assert_eq!(c.text(), "[Prompt:\"P1\"]-[Prompt:\"P2\"]");
        c.answer(Answer::Remove);
        c.answer(Answer::Skip);
        assert_eq!(c.text(), "-[Prompt:\"P2\"]");
        let mut d = compose(vec![("P1", "Text", "1", ""), ("P2", "Text", "2", "")], vec![]);
        d.insert_note("[Prompt:\"P1\"]-[Prompt:\"P2\"]");
        d.answer(Answer::Text("x".into()));
        d.answer(Answer::Exit);
        assert!(d.ask.is_none());
        assert_eq!(d.text(), "x-[Prompt:\"P2\"]");
    }

    #[test]
    fn nested_auto_note() {
        let mut c = compose(
            vec![("Which", "OneResponse", "Which?", "Extraction : {Ext}\r\nNone"), ("Tooth", "Text", "Tooth?", "")],
            vec![("Ext", "Extracted [Prompt:\"Tooth\"].\r\n")],
        );
        c.insert_note("Start [Prompt:\"Which\"] end");
        c.answer(Answer::Pick(vec![0]));
        assert_eq!(c.ask.as_ref().unwrap().descript, "Tooth");
        c.answer(Answer::Text("5".into()));
        assert!(c.ask.is_none());
        // GetAutoNoteResponseText keeps everything left of the colon, the space included.
        assert_eq!(c.text(), "Start Extraction \r\nExtracted 5. end");
    }
}
