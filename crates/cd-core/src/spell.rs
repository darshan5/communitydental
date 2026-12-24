//! Spell checking as 24.3's note boxes do it (ODtextBox): the words are runs of non-space characters with leading and
//! trailing punctuation removed, at least two letters, and only letters, apostrophes and hyphens; a word is right if
//! the dictionary has it as typed or in lower case, or the office's custom word list has it (any case). Suggestions
//! (the first five are offered), Add to Dictionary and Disable Spell Check.
use crate::{Result, Session};
use cd_model::DictCustom;
use std::collections::HashMap;
use std::sync::OnceLock;

const AFF: &str = include_str!("../assets/spell/en_US.aff");
const DIC: &str = include_str!("../assets/spell/en_US.dic");

fn dictionary() -> &'static spellbook::Dictionary {
    static D: OnceLock<spellbook::Dictionary> = OnceLock::new();
    D.get_or_init(|| spellbook::Dictionary::new(AFF, DIC).expect("the bundled en_US dictionary parses"))
}

/// A word in a text: where it starts (in bytes), and the word.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub start: usize,
    pub text: String,
}

/// ODtextBox.GetWords.
pub fn words(input: &str) -> Vec<Word> {
    let mut out = vec![];
    let mut i = 0;
    let b = input.as_bytes();
    while i < input.len() {
        let c = input[i..].chars().next().unwrap();
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        let start = i;
        while i < input.len() {
            let c = input[i..].chars().next().unwrap();
            if c.is_whitespace() {
                break;
            }
            i += c.len_utf8();
        }
        let _ = b;
        let token = &input[start..i];
        if token.chars().count() < 2 {
            continue;
        }
        let mut w = token;
        let mut s = start;
        while w.chars().count() > 1 && !w.chars().next().unwrap().is_alphanumeric() {
            let n = w.chars().next().unwrap().len_utf8();
            w = &w[n..];
            s += n;
        }
        while w.chars().count() > 1 && !w.chars().last().unwrap().is_alphanumeric() {
            let n = w.chars().last().unwrap().len_utf8();
            w = &w[..w.len() - n];
        }
        if w.chars().count() > 1 && w.chars().all(|c| c.is_ascii_alphabetic() || c == '\'' || c == '-') {
            out.push(Word { start: s, text: w.to_string() });
        }
    }
    out
}

/// The checker for one session: the custom words and what has been looked up.
#[derive(Clone, Debug, Default)]
pub struct Speller {
    pub enabled: bool,
    custom: Vec<String>,
    known: HashMap<String, bool>,
}

impl Speller {
    pub fn new(enabled: bool, custom: Vec<String>) -> Speller {
        Speller { enabled, custom, known: HashMap::new() }
    }

    /// Whether a word is spelled right (dictionary as typed, in lower case, or a custom word).
    pub fn is_right(&mut self, word: &str) -> bool {
        if let Some(r) = self.known.get(word) {
            return *r;
        }
        let d = dictionary();
        let lower = word.to_lowercase();
        let right = d.check(word) || d.check(&lower) || self.custom.iter().any(|c| c.to_lowercase() == lower);
        self.known.insert(word.to_string(), right);
        right
    }

    /// The misspelled words of a text.
    pub fn misspelled(&mut self, text: &str) -> Vec<Word> {
        if !self.enabled {
            return vec![];
        }
        words(text).into_iter().filter(|w| !self.is_right(&w.text)).collect()
    }

    /// Up to five suggestions, as the right-click menu shows them.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        let mut out = vec![];
        dictionary().suggest(word, &mut out);
        out.truncate(5);
        out
    }
}

impl Session {
    /// The SpellCheckIsEnabled preference and the custom words.
    pub fn speller(&mut self) -> Result<Speller> {
        let enabled = self.db.pref("SpellCheckIsEnabled")?.as_deref() != Some("0");
        let custom = self.db.select::<DictCustom>("", ())?.into_iter().map(|d| d.word_text).collect();
        Ok(Speller { enabled, custom, known: HashMap::new() })
    }

    /// Add to Dictionary: the word into the custom list.
    pub fn spell_add_word(&mut self, sp: &mut Speller, word: &str) -> Result<()> {
        let mut d = DictCustom { word_text: word.to_string(), ..Default::default() };
        self.db.insert(&mut d)?;
        sp.custom.push(word.to_string());
        sp.known.retain(|k, _| k.to_lowercase() != word.to_lowercase());
        let mut sig = cd_model::Signalod { i_type: cd_model::InvalidType::DictCustoms, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// Disable Spell Check (after OK): the preference turned off for everyone.
    pub fn spell_disable(&mut self, sp: &mut Speller) -> Result<()> {
        self.db.execute("UPDATE preference SET ValueString='0' WHERE PrefName='SpellCheckIsEnabled'", ())?;
        sp.enabled = false;
        let mut sig = cd_model::Signalod { i_type: cd_model::InvalidType::Prefs, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }
}

/// Setup > Spell Check (FormSpellCheck): the enable box (off and locked when IME composition compatibility is on)
/// and the custom words.
#[derive(Clone, Debug, Default)]
pub struct SpellSetup {
    pub enabled: bool,
    pub locked: bool,
    pub words: Vec<DictCustom>,
    pub new_word: String,
}

/// 24.3's clean-up of a typed word: no spaces, and no punctuation or symbols except ' and -.
pub fn clean_word(t: &str) -> String {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"[\s]|[\p{P}\p{S}&&[^'\-]]").unwrap()).replace_all(t, "").into_owned()
}

impl Session {
    pub fn spell_setup_open(&mut self) -> Result<SpellSetup> {
        let locked = self.db.pref("ImeCompositionCompatibility")?.as_deref() == Some("1");
        let enabled = !locked && self.db.pref("SpellCheckIsEnabled")?.as_deref() == Some("1");
        Ok(SpellSetup { enabled, locked, words: self.db.select::<DictCustom>("ORDER BY WordText", ())?, new_word: String::new() })
    }

    fn dict_signal(&mut self) -> Result<()> {
        let mut sig = cd_model::Signalod { i_type: cd_model::InvalidType::DictCustoms, f_key_type: "Undefined".into(), ..Default::default() };
        self.db.insert(&mut sig)?;
        Ok(())
    }

    /// Add: the typed word cleaned up, refused when empty or already listed (any case).
    pub fn spell_setup_add(&mut self, v: &mut SpellSetup) -> Result<()> {
        if v.new_word.is_empty() {
            return crate::fail("Please enter a custom word first.");
        }
        let w = clean_word(&v.new_word);
        if v.words.iter().any(|d| d.word_text.to_lowercase() == w.to_lowercase()) {
            v.new_word.clear();
            return crate::fail(format!("The word {w} is already in the custom word list."));
        }
        let mut d = DictCustom { word_text: w, ..Default::default() };
        self.db.insert(&mut d)?;
        self.dict_signal()?;
        v.new_word.clear();
        v.words = self.db.select::<DictCustom>("ORDER BY WordText", ())?;
        Ok(())
    }

    /// The edit box after OK: unchanged does nothing, empty deletes, else the cleaned word (refused if listed exactly).
    pub fn spell_setup_edit(&mut self, v: &mut SpellSetup, i: usize, text: &str) -> Result<()> {
        let Some(orig) = v.words.get(i).cloned() else { return Ok(()) };
        if text == orig.word_text {
            return Ok(());
        }
        if text.is_empty() {
            self.db.execute("DELETE FROM dictcustom WHERE DictCustomNum=?", (orig.dict_custom_num,))?;
        } else {
            let w = clean_word(text);
            if v.words.iter().any(|d| d.word_text == w) {
                return crate::fail(format!("The word {w} is already in the custom word list."));
            }
            let mut n = orig.clone();
            n.word_text = w;
            self.db.update(&n, &orig)?;
        }
        self.dict_signal()?;
        v.words = self.db.select::<DictCustom>("ORDER BY WordText", ())?;
        Ok(())
    }

    pub fn spell_setup_delete(&mut self, v: &mut SpellSetup, i: Option<usize>) -> Result<()> {
        let Some(d) = i.and_then(|i| v.words.get(i).cloned()) else { return crate::fail("Select a word to delete first.") };
        self.db.execute("DELETE FROM dictcustom WHERE DictCustomNum=?", (d.dict_custom_num,))?;
        self.dict_signal()?;
        v.words = self.db.select::<DictCustom>("ORDER BY WordText", ())?;
        Ok(())
    }

    /// Closing: the enable box saved when it changed.
    pub fn spell_setup_close(&mut self, v: &SpellSetup) -> Result<()> {
        let cur = self.db.pref("SpellCheckIsEnabled")?.as_deref() == Some("1");
        if cur != v.enabled {
            self.db.execute(&format!("UPDATE preference SET ValueString='{}' WHERE PrefName='SpellCheckIsEnabled'", if v.enabled { 1 } else { 0 }), ())?;
            let mut sig = cd_model::Signalod { i_type: cd_model::InvalidType::Prefs, f_key_type: "Undefined".into(), ..Default::default() };
            self.db.insert(&mut sig)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn clean_word_keeps_apostrophes_and_hyphens() {
        assert_eq!(super::clean_word("re-ch eck's!@#$%(x)"), "re-check'sx");
    }

    use super::*;

    #[test]
    fn words_as_24_3_splits_them() {
        let w: Vec<String> = words("Pt's tooth #3, (re-check) a x2 \"Gooogle\" e-mail. ok").into_iter().map(|w| w.text).collect();
        assert_eq!(w, ["Pt's", "tooth", "re-check", "Gooogle", "e-mail", "ok"]);
    }

    #[test]
    fn checks_and_suggests() {
        let mut s = Speller { enabled: true, custom: vec!["Prophy".into()], known: HashMap::new() };
        assert!(s.is_right("tooth"));
        assert!(s.is_right("Tooth"));
        assert!(s.is_right("prophy"), "custom words in any case");
        assert!(!s.is_right("toth"));
        assert!(s.suggest("toth").iter().any(|x| x == "tooth"));
        assert_eq!(s.misspelled("the patiant was seen").iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["patiant"]);
    }
}
