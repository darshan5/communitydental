//! The Edit HTML window's helper windows and Show Images: Setup edits the email master template (written back with a
//! Prefs signal), Image refuses images kept in the database as 24.3 does and the picker (over a scratch folder)
//! imports, asks for a new name when one is taken, and inserts the image tag; Table edits the table at the cursor and
//! adds a new one elsewhere, Delete removes it, typing inside a table is refused; a received message's Show Images
//! shows its inline picture and warns about the part that is not one. Own rows only (emailaddress/emailmessage
//! 98481), EmailMasterTemplate put back exactly, own signals removed; all removed afterwards, also on failure.
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui;
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const NUM: i64 = 98481;
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

const PNG_BYTES: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 100, 248, 207, 80, 15, 0, 3, 134, 1, 128, 90, 52, 125, 107, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-email-html-tools");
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
fn eh(h: &mut Ui) -> &mut super::email::EditHtmlState {
    main(h).email.as_mut().unwrap().compose.as_mut().unwrap().edit_html.as_mut().expect("the Edit HTML window is open")
}

fn raw() -> String {
    format!(
        "From: Sender <sender@zz.example>\r\nTo: kit4@zz.example\r\nSubject: Zz kit images\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=\"b1\"\r\n\r\n\
--b1\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><body><p>Look <img src=\"cid:pic1@zz\"> here</p></body></html>\r\n\
--b1\r\nContent-Type: image/png; name=\"dot.png\"\r\nContent-Transfer-Encoding: base64\r\nContent-ID: <pic1@zz>\r\nContent-Disposition: inline; filename=\"dot.png\"\r\n\r\n{PNG}\r\n\
--b1\r\nContent-Type: application/octet-stream; name=\"run.exe\"\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"run.exe\"\r\n\r\nTVqQAA==\r\n--b1--\r\n"
    )
}

struct Guard {
    max_sig: i64,
    master: Option<String>,
    dir: std::path::PathBuf,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let max_sig = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        let master = d.pref("EmailMasterTemplate").unwrap();
        let dir = std::env::temp_dir().join("cd-test-em-tools");
        let g = Guard { max_sig, master, dir };
        g.clean();
        std::fs::create_dir_all(g.dir.join("images")).unwrap();
        std::fs::create_dir_all(g.dir.join("src")).unwrap();
        d.execute("INSERT INTO emailaddress (EmailAddressNum,SMTPserver,EmailUsername,SenderAddress,Pop3ServerIncoming,UserNum) VALUES (98481,'','kit4@zz.example','','',0)", ()).unwrap();
        d.execute(
            "INSERT INTO emailmessage (EmailMessageNum,PatNum,ToAddress,FromAddress,Subject,BodyText,MsgDateTime,SentOrReceived,RecipientAddress,RawEmailIn,CcAddress,BccAddress,HideIn,MsgType) VALUES (98481,0,'kit4@zz.example','sender@zz.example','Zz kit images','x',NOW(),2,'kit4@zz.example',?,'','',0,'Manual')",
            (raw(),),
        )
        .unwrap();
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in ["DELETE FROM emailattach WHERE EmailMessageNum=98481", "DELETE FROM emailmessage WHERE EmailMessageNum=98481", "DELETE FROM emailaddress WHERE EmailAddressNum=98481"] {
            let _ = d.execute(sql, ());
        }
        if let Some(m) = &self.master {
            let _ = d.execute("UPDATE preference SET ValueString=? WHERE PrefName='EmailMasterTemplate'", (m,));
        }
        let _ = d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (5,15) AND FKey=0 AND FKeyType='Undefined'", self.max_sig), ());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn edit_html_tools_and_show_images() {
    let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let g = Guard::new();
    let mut h = started();
    main(&mut h).open_email().unwrap();
    h.run_steps(4);
    {
        let m = main(&mut h);
        let st = m.email.as_mut().unwrap();
        let i = st.v.addresses.iter().position(|a| a.address.email_address_num == NUM).expect("the kit address is listed");
        m.session.inbox_set_address(&mut st.v, i).unwrap();
    }
    h.run_steps(4);

    // Show Images on the received message: the inline picture by its file name, the .exe part refused.
    h.get_all_by_label("Zz kit images").next().expect("the message is listed").click();
    h.run_steps(6);
    press(&mut h, "Show Images");
    {
        let st = main(&mut h).email.as_mut().unwrap();
        assert_eq!(st.notice.as_deref(), Some(cd_core::email::UNSAFE_PARTS));
        st.notice = None;
        let html = st.display.as_ref().unwrap().html.clone().unwrap();
        assert!(html.contains("<img src=\"dot.png\">"), "{html}");
        assert!(st.imgs.has("dot.png"), "the picture is ready to draw");
    }
    h.run_steps(4);
    assert!(h.query_all_by_role_and_label(Role::Button, "Show Images").next().is_none(), "the button goes away once pressed");

    // Compose, then Edit HTML.
    press(&mut h, "Compose");
    press(&mut h, "Edit HTML");
    eh(&mut h);

    // Setup: the master template, saved with a Prefs signal.
    // The main menu and the inbox have a Setup too, higher up: the Edit HTML window's is the lowest.
    h.get_all_by_role_and_label(Role::Button, "Setup").max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y)).unwrap().click();
    h.run_steps(6);
    let master = g.master.clone().unwrap_or_default();
    {
        let m = eh(&mut h).master.as_mut().expect("the master template window opened");
        assert_eq!(m.text, master);
        m.text = format!("{master}<!-- kit -->");
    }
    h.run_steps(4);
    press(&mut h, "Save");
    assert!(eh(&mut h).master.is_none(), "{:?}", eh(&mut h).notice);
    {
        let d = &mut main(&mut h).session.db;
        assert_eq!(d.pref("EmailMasterTemplate").unwrap().unwrap(), format!("{master}<!-- kit -->"));
        let sigs = d.rows(&format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=5", g.max_sig), ()).unwrap()[0][0].as_i64();
        assert_eq!(sigs, 1);
        d.execute("UPDATE preference SET ValueString=? WHERE PrefName='EmailMasterTemplate'", (&master,)).unwrap();
    }

    // Image: cdtest keeps images in the database.
    press(&mut h, "Image");
    assert_eq!(eh(&mut h).notice.as_deref(), Some("Unable to find Email Images folder\r\nMust be using AtoZ folders."));
    eh(&mut h).notice = None;

    // The picker over a scratch folder: import, a taken name renamed, pick, inserted.
    let images = g.dir.join("images").to_string_lossy().into_owned();
    let src = g.dir.join("src").join("dot.png");
    std::fs::write(&src, PNG_BYTES).unwrap();
    std::fs::write(g.dir.join("images").join("notes.txt"), "x").unwrap();
    eh(&mut h).picker = Some(super::email_tools::PickerState::new(images.clone()).unwrap());
    h.run_steps(4);
    assert!(eh(&mut h).picker.as_ref().unwrap().list.is_empty(), "only image files are listed");
    let srcs = src.to_string_lossy().into_owned();
    eh(&mut h).picker.as_mut().unwrap().import(vec![srcs.clone()]);
    h.run_steps(6);
    assert_eq!(eh(&mut h).picker.as_ref().unwrap().list.len(), 1);
    eh(&mut h).picker.as_mut().unwrap().import(vec![srcs]);
    h.run_steps(6);
    assert_eq!(eh(&mut h).picker.as_ref().unwrap().rename.as_ref().map(|r| r.1.clone()).as_deref(), Some("dot.png"), "a taken name asks for a new one");
    press(&mut h, "OK");
    assert_eq!(eh(&mut h).picker.as_ref().unwrap().notice.as_deref(), Some("File name cannot be blank or in use."));
    eh(&mut h).picker.as_mut().unwrap().notice = None;
    eh(&mut h).picker.as_mut().unwrap().rename.as_mut().unwrap().1 = "dot2.png".into();
    press(&mut h, "OK");
    h.run_steps(4);
    assert!(std::path::Path::new(&images).join("dot2.png").is_file());
    assert_eq!(eh(&mut h).picker.as_ref().unwrap().list.len(), 2);
    h.get_all_by_label("dot2.png").next().expect("listed").click();
    h.run_steps(4);
    assert!(h.query_by_label("Image Size: 1 x 1").is_some(), "the preview shows its size");
    press(&mut h, "OK");
    assert!(eh(&mut h).picker.is_none());
    assert!(eh(&mut h).e.markup.contains("[[img:dot2.png]]"), "{}", eh(&mut h).e.markup);

    // Table: the table at the cursor edited, then a row added and saved.
    let table = cd_core::markup::NEW_TABLE;
    {
        let e = eh(&mut h);
        e.e.markup = format!("Hi\n{table}\nBye");
        e.put_cursor = Some(6);
    }
    h.run_steps(6);
    press(&mut h, "Table");
    {
        let t = eh(&mut h).table.as_mut().expect("the table editor opened on the table");
        assert_eq!(t.at, Some((3, table.chars().count())));
        assert_eq!(t.t.rows.len(), 2);
        t.t.rows[0][0] = "Z1".into();
    }
    press(&mut h, "Up");
    assert_eq!(eh(&mut h).table.as_ref().unwrap().notice.as_deref(), Some("Please select a row first."));
    eh(&mut h).table.as_mut().unwrap().notice = None;
    press(&mut h, "Add Row");
    assert_eq!(eh(&mut h).table.as_ref().unwrap().t.rows.len(), 3);
    press(&mut h, "Save");
    {
        let e = eh(&mut h);
        assert!(e.table.is_none());
        assert_eq!(e.e.markup, "Hi\n{|\n!Width=\"100\"|Heading1!!Width=\"100\"|Heading2!!Width=\"100\"|Heading3\n|-\n|Z1||||\n|-\n|||||\n|-\n|||||\n|}\nBye");
    }

    // Typing inside the table is refused.
    let at = eh(&mut h).e.markup.find("Z1").unwrap();
    eh(&mut h).put_cursor = Some(at + 1);
    h.run_steps(6);
    let before = eh(&mut h).e.markup.clone();
    h.event(egui::Event::Text("x".into()));
    h.run_steps(4);
    assert_eq!(eh(&mut h).notice.as_deref(), Some(cd_core::markup_table::NO_DIRECT_EDIT));
    assert_eq!(eh(&mut h).e.markup, before);
    eh(&mut h).notice = None;
    h.run_steps(2);

    // Delete removes the table.
    eh(&mut h).put_cursor = Some(at);
    h.run_steps(6);
    press(&mut h, "Table");
    assert!(eh(&mut h).table.is_some());
    // The table's Delete is the lowest of the three (Column, Row, table).
    h.get_all_by_role_and_label(Role::Button, "Delete").max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y)).unwrap().click();
    h.run_steps(6);
    press(&mut h, "OK");
    assert_eq!(eh(&mut h).e.markup, "Hi\n\nBye");

    // Outside a table, Table starts a new one.
    eh(&mut h).put_cursor = Some(0);
    h.run_steps(6);
    press(&mut h, "Table");
    assert_eq!(eh(&mut h).table.as_ref().unwrap().at, None);
    press(&mut h, "Save");
    assert!(eh(&mut h).e.markup.starts_with("{|\n!Width=\"100\"|Heading1"), "{}", eh(&mut h).e.markup);

    main(&mut h).email = None;
    h.run_steps(2);
    drop(g);
}
