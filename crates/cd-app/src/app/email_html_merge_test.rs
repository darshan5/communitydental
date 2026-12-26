//! HTML email and letter merges in the windows: an HTML template inserted in the compose window shows its
//! translation, the Edit HTML window edits the markup and saves it into the message, Edit Text goes back to the
//! text, a received HTML message shows as HTML in the inbox preview; the Letter button's Merge opens the letter list,
//! a letter is added with its fields, Create Data writes the data file as the merge makes it, and Preview opens the
//! template and records the letter in the commlog. Own rows only (patient 9846, emailaddress/emailtemplate/
//! emailmessage 98461, a letter merge category, the letter and its fields, the commlog), the LetterMergePath
//! preference set to a scratch folder and put back exactly; all removed afterwards, also on failure.
use super::printing::{HOOK, OPENED, TEST_TURN};
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const PAT: i64 = 9846;
const NUM: i64 = 98461;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-email-html-merge");
    app.connect(settings());
    let mut h = Harness::builder().with_size([1360.0, 900.0]).with_step_dt(0.02).build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Log on").click();
    h.run_steps(4);
    h
}
fn main(h: &mut Ui) -> &mut Main {
    match &mut h.state_mut().screen {
        Screen::Main(m) => m,
        _ => panic!("not logged on"),
    }
}
fn press(h: &mut Ui, label: &str) {
    h.run_steps(6);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click();
    h.run_steps(6);
}

const RAW: &str = "From: Sender <sender@zz.example>\r\nTo: kit3@zz.example\r\nSubject: Html\r\nContent-Type: multipart/alternative; boundary=\"b1\"\r\n\r\n--b1\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello text\r\n--b1\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><body><p>Hello <b>HTML</b> world</p></body></html>\r\n--b1--\r\n";

struct Guard {
    max_sig: i64,
    max_commlog: i64,
    def_num: i64,
    old_path: Option<String>,
    dir: std::path::PathBuf,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let one = |d: &mut Db, q: &str| d.rows(q, ()).unwrap()[0][0].as_i64();
        let max_sig = one(&mut d, "SELECT IFNULL(MAX(SignalNum),0) FROM signalod");
        let max_commlog = one(&mut d, "SELECT IFNULL(MAX(CommlogNum),0) FROM commlog");
        let old_path = d.pref("LetterMergePath").unwrap();
        let dir = std::env::temp_dir().join("cd-test-em-merge");
        let mut g = Guard { max_sig, max_commlog, def_num: 0, old_path, dir };
        g.clean();
        std::fs::create_dir_all(&g.dir).unwrap();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,Birthdate,PriProv,ClinicNum,PatStatus) VALUES (9846,'Zzkitmerge','Pat',9846,'1990-02-03',1,0,0)",
            "INSERT INTO emailaddress (EmailAddressNum,SMTPserver,EmailUsername,SenderAddress,Pop3ServerIncoming,UserNum) VALUES (98461,'','kit3@zz.example','','',0)",
            "INSERT INTO emailtemplate (EmailTemplateNum,Subject,BodyText,Description,TemplateType) VALUES (98461,'Html subject','Hello <b>world</b>\n{|\n!Width=\"100\"|Head\n|-\n|cell\n|}','Zz kit html template',1)",
        ] {
            d.execute(sql, ()).unwrap();
        }
        d.execute(
            "INSERT INTO emailmessage (EmailMessageNum,PatNum,ToAddress,FromAddress,Subject,BodyText,MsgDateTime,SentOrReceived,RecipientAddress,RawEmailIn,CcAddress,BccAddress,HideIn,MsgType) VALUES (98461,0,'kit3@zz.example','sender@zz.example','Html','x',NOW(),2,'kit3@zz.example',?,'','',0,'Manual')",
            (RAW,),
        )
        .unwrap();
        d.execute("INSERT INTO definition (Category,ItemOrder,ItemName,ItemValue,ItemColor,IsHidden) VALUES (24,0,'Zz kit merge cat','',0,0)", ()).unwrap();
        g.def_num = one(&mut d, "SELECT LAST_INSERT_ID()");
        let path = format!("{}\\", g.dir.to_string_lossy());
        d.execute("UPDATE preference SET ValueString=? WHERE PrefName='LetterMergePath'", (path,)).unwrap();
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        let letters: Vec<i64> = d.rows("SELECT LetterMergeNum FROM lettermerge WHERE Description='Zz kit letter'", ()).unwrap().iter().map(|r| r[0].as_i64()).collect();
        for n in letters {
            let _ = d.execute("DELETE FROM lettermergefield WHERE LetterMergeNum=?", (n,));
            let _ = d.execute("DELETE FROM lettermerge WHERE LetterMergeNum=?", (n,));
        }
        for sql in [
            "DELETE FROM emailmessage WHERE EmailMessageNum=98461",
            "DELETE FROM emailtemplate WHERE EmailTemplateNum=98461",
            "DELETE FROM emailaddress WHERE EmailAddressNum=98461",
            "DELETE FROM patient WHERE PatNum=9846",
        ] {
            let _ = d.execute(sql, ());
        }
        let _ = d.execute(&format!("DELETE FROM commlog WHERE CommlogNum>{} AND PatNum=9846 AND Note='Letter sent: Zz kit letter. '", self.max_commlog), ());
        if self.def_num != 0 {
            let _ = d.execute("DELETE FROM definition WHERE DefNum=? AND Category=24 AND ItemName='Zz kit merge cat'", (self.def_num,));
        }
        let _ = d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (15,25) AND FKey=0 AND FKeyType='Undefined'", self.max_sig), ());
        if let Some(p) = &self.old_path {
            let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName='LetterMergePath'", (p,));
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn email_html_and_letter_merge() {
    let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _turn = TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    *HOOK.lock().unwrap() = Some(vec![]);
    OPENED.lock().unwrap().clear();
    let g = Guard::new();
    let mut h = started();

    // Email: Compose from the kit address, insert the HTML template.
    main(&mut h).open_email().unwrap();
    h.run_steps(4);
    {
        let m = main(&mut h);
        let st = m.email.as_mut().unwrap();
        let i = st.v.addresses.iter().position(|a| a.address.email_address_num == NUM).expect("the kit address is listed");
        m.session.inbox_set_address(&mut st.v, i).unwrap();
    }
    h.run_steps(4);
    press(&mut h, "Compose");
    {
        let m = main(&mut h);
        let cs = m.email.as_mut().unwrap().compose.as_mut().expect("the compose window opened");
        cs.template = cs.c.templates.iter().position(|t| t.email_template_num == NUM);
        assert!(cs.template.is_some(), "the HTML template is listed");
    }
    h.run_steps(4);
    let ins = h.get_all_by_role_and_label(Role::Button, "Insert").next().expect("template Insert");
    ins.click();
    h.run_steps(6);
    {
        let cs = main(&mut h).email.as_ref().unwrap().compose.as_ref().unwrap();
        assert!(cs.notice.is_none(), "{:?}", cs.notice);
        assert!(cs.c.is_html && !cs.c.is_raw_html, "an Html template shows as HTML");
        assert!(cs.c.html_text.contains("<b>world</b>") && cs.c.html_text.contains("<th Width=\"100\">"), "{}", cs.c.html_text);
        assert!(cs.c.html_text.starts_with("<!DOCTYPE"), "inside the master template");
    }
    // The HTML view shows the text.
    assert!(h.query_by_label("world").is_some(), "the HTML view draws the message");

    // Edit HTML: new markup, previewed, saved into the message.
    press(&mut h, "Edit HTML");
    {
        let cs = main(&mut h).email.as_mut().unwrap().compose.as_mut().unwrap();
        let eh = cs.edit_html.as_mut().expect("the Edit HTML window opened");
        assert!(eh.e.markup.contains("{|\n!Width=\"100\"|Head"), "{}", eh.e.markup);
        eh.e.markup = "Dear <i>patient</i>\n*one\n*two".into();
    }
    h.run_steps(6);
    {
        let cs = main(&mut h).email.as_ref().unwrap().compose.as_ref().unwrap();
        let p = cs.edit_html.as_ref().unwrap().e.preview.clone().expect("the preview refreshed");
        assert!(p.contains("<i>patient</i>") && p.contains("<span class=\"ListItemContent\">two</span>"), "{p}");
    }
    let save = h.get_all_by_role_and_label(Role::Button, "Save").next().expect("Edit HTML Save");
    save.click();
    h.run_steps(6);
    {
        let cs = main(&mut h).email.as_ref().unwrap().compose.as_ref().unwrap();
        assert!(cs.edit_html.is_none(), "{:?}", cs.edit_html.as_ref().and_then(|x| x.notice.clone()));
        assert_eq!(cs.c.msg.body_text, "Dear <i>patient</i>\n*one\n*two");
        assert!(cs.c.is_html && cs.c.html_text.contains("<i>patient</i>"));
    }
    // Invalid markup is refused with 24.3's message.
    press(&mut h, "Edit HTML");
    main(&mut h).email.as_mut().unwrap().compose.as_mut().unwrap().edit_html.as_mut().unwrap().e.markup = "<b>open".into();
    h.run_steps(4);
    let save = h.get_all_by_role_and_label(Role::Button, "Save").next().unwrap();
    save.click();
    h.run_steps(6);
    {
        let cs = main(&mut h).email.as_mut().unwrap().compose.as_mut().unwrap();
        let eh = cs.edit_html.as_mut().expect("still open");
        assert_eq!(eh.notice.as_deref(), Some("The 'b' start tag on line 1 position 8 does not match the end tag of 'body'. Line 1, position 16."));
        cs.edit_html = None;
    }
    h.run_steps(4);
    press(&mut h, "Edit Text");
    assert!(!main(&mut h).email.as_ref().unwrap().compose.as_ref().unwrap().c.is_html, "Edit Text shows the text");
    press(&mut h, "Cancel");
    assert!(main(&mut h).email.as_ref().unwrap().compose.is_none());

    // The inbox preview of a received HTML message.
    {
        let m = main(&mut h);
        let st = m.email.as_mut().unwrap();
        let p = m.session.inbox_open_message(&mut st.v, NUM).unwrap().unwrap();
        let d = m.session.email_display(&p.0);
        assert_eq!(d.html.as_deref(), Some("<html><body><p>Hello <b>HTML</b> world</p></body></html>\r\n"));
    }
    main(&mut h).email = None;
    h.run_steps(4);

    // Letter merge from the Letter button's menu.
    main(&mut h).select_patient_num(PAT).unwrap();
    h.run_steps(6);
    // The Letter button's menu: the "v" just right of Letter (Select Patient and E-mail have menus too).
    let letter = h.get_all_by_role_and_label(Role::Button, "Letter").next().expect("the Letter button").rect();
    h.get_all_by_role_and_label(Role::Button, "v")
        .filter(|n| n.rect().min.x >= letter.max.x - 1.0)
        .min_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x))
        .expect("the Letter menu")
        .click();
    h.run_steps(4);
    h.get_by_label("Merge").click();
    h.run_steps(6);
    {
        let st = main(&mut h).letter_merges.as_mut().expect("the Letter Merge window opened");
        st.v.cat = st.v.categories.iter().position(|d| d.def_num == g.def_num);
        assert!(st.v.cat.is_some(), "the kit category is listed");
    }
    press(&mut h, "Add");
    {
        let st = main(&mut h).letter_merges.as_mut().unwrap();
        let e = st.edit.as_mut().expect("the edit window opened");
        assert_eq!(e.categories[e.category.unwrap()].def_num, g.def_num);
        e.letter.description = "Zz kit letter".into();
        e.letter.template_name = "kit template.docx".into();
        e.letter.data_file_name = "kitdata.txt".into();
        let pf = cd_core::letter_merge::pat_fields();
        for n in ["LName", "FName", "Birthdate", "PatNum", "Guarantor"] {
            e.pat_sel[pf.iter().position(|x| *x == n).unwrap()] = true;
        }
        e.other_sel[cd_core::letter_merge::OTHER_FIELDS.iter().position(|x| *x == "Age").unwrap()] = true;
    }
    press(&mut h, "Save");
    let letter_num = {
        let m = main(&mut h);
        let st = m.letter_merges.as_mut().unwrap();
        assert!(st.edit.is_none(), "{:?}", st.notice);
        assert!(st.v.letter.is_none(), "no letter selected after Add, as 24.3");
        let n = m.session.db.rows("SELECT LetterMergeNum FROM lettermerge WHERE Description='Zz kit letter'", ()).unwrap()[0][0].as_i64();
        let fields: Vec<String> = m.session.db.rows("SELECT FieldName FROM lettermergefield WHERE LetterMergeNum=? ORDER BY FieldNum", (n,)).unwrap().iter().map(|r| r[0].as_str().to_string()).collect();
        assert_eq!(fields, vec!["PatNum", "LName", "FName", "Birthdate", "Guarantor", "Age"], "saved in the lists' order");
        n
    };
    h.get_by_label("Zz kit letter").click();
    h.run_steps(4);
    press(&mut h, "Create Data");
    {
        let m = main(&mut h);
        let st = m.letter_merges.as_mut().unwrap();
        assert_eq!(st.notice.as_deref(), Some("done"));
        st.notice = None;
        let bytes = std::fs::read(g.dir.join("kitdata.txt")).expect("the data file");
        let text = String::from_utf8(bytes).unwrap();
        let today = chrono::Local::now().date_naive();
        let age = cd_core::format::age_string(chrono::NaiveDate::from_ymd_opt(1990, 2, 3).unwrap(), chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap(), today);
        assert_eq!(text, format!("Age\tBirthdate\tFName\tGuarantor\tLName\tPatNum\r\n{age}\t2/3/1990\tPat\tPat Zzkitmerge\tZzkitmerge\t9846\r\n"));
        assert_eq!(text.as_bytes(), m.session.letter_merge_data(PAT, letter_num).unwrap().as_slice());
    }
    h.run_steps(4);
    // Preview without the template: 24.3's message; with it, the template opened and the letter recorded.
    press(&mut h, "Preview");
    {
        let st = main(&mut h).letter_merges.as_mut().unwrap();
        assert_eq!(st.notice.as_deref(), Some("Template file does not exist."));
        st.notice = None;
    }
    std::fs::write(g.dir.join("kit template.docx"), b"kit").unwrap();
    h.run_steps(4);
    press(&mut h, "Preview");
    {
        let m = main(&mut h);
        assert!(m.letter_merges.is_none(), "the window closes after Preview");
        let opened = OPENED.lock().unwrap().clone();
        assert_eq!(opened, vec![format!("{}\\kit template.docx", g.dir.to_string_lossy())]);
        let rows = m.session.db.rows(&format!("SELECT Mode_,SentOrReceived,PatNum FROM commlog WHERE CommlogNum>{} AND Note='Letter sent: Zz kit letter. '", g.max_commlog), ()).unwrap();
        assert_eq!(rows.len(), 1, "one commlog entry");
        assert_eq!((rows[0][0].as_i64(), rows[0][1].as_i64(), rows[0][2].as_i64()), (2, 1, PAT));
        let sig = m.session.db.rows(&format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=25", g.max_sig), ()).unwrap()[0][0].as_i64();
        assert_eq!(sig, 1, "the letter list change signalled");
    }
    *HOOK.lock().unwrap() = None;
    drop(h);
    drop(g);
}
