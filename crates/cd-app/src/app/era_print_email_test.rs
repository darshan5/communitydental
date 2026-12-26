//! ERA Print / Preview from the ERA window (the ERA sheet through the print hook, and the PDF the preview opens),
//! and the email compose window: Reply from the inbox with 24.3's addresses, subject and quoting, Send stopping at
//! the missing SMTP server, a template inserted after the replace question, and Save of a patient's draft with an
//! attachment. Own rows only (etrans/etransmessagetext 98421, emailaddress/emailmessage/emailtemplate 98431, patient
//! 9842), removed afterwards, also on failure.
use super::printing::{HOOK, OPENED, TEST_TURN};
use super::shell::Main;
use super::{App, Screen};
use cd_db::{Db, Settings};
use eframe::egui::accesskit::Role;
use egui_kittest::{kittest::Queryable, Harness};

type Ui = Harness<'static, App>;
const ETRANS: i64 = 98421;
const PAT: i64 = 9842;

fn settings() -> Settings {
    Settings { server: "127.0.0.1".into(), database: "cdtest".into(), user: "root".into(), password: String::new() }
}
fn started() -> Ui {
    let mut app = App::new(None);
    app.folder = std::env::temp_dir().join("cd-test-era-email");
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

const ERA: &str = "ISA*00*          *00*          *ZZ*PAYERSENDER    *ZZ*OFFICERECV     *261224*1000*^*00501*000000921*0*P*:~GS*HP*PAYER*OFFICE*20261224*1000*921*X*005010X221A1~ST*835*0001~BPR*I*150*C*CHK************20261220~TRN*1*EEKCHK*1999999999~DTM*405*20261220~N1*PR*Zz Kit Print Insurance~N3*PO BOX 1~N4*CHICAGO*IL*60677~N1*PE*COMMUNITY DENTAL TEST*XX*1234567893~LX*1~CLP*9921/9921*1*270*150*30*12*PCNK*11*1~NM1*QC*1*ZZKITPRINT*ERIN****MI*ZZ0021~DTM*232*20261201~DTM*233*20261201~SVC*AD:T4528*100*70**1~DTM*472*20261201~CAS*PR*1*10~CAS*CO*45*20~LQ*HE*N130~SVC*AD:T4538*170*80**1~DTM*472*20261201~CAS*PR*2*20~CAS*CO*45*70~SE*20*0001~GE*1*921~IEA*1*000000921~";

struct Guard {
    max_log: i64,
    max_sig: i64,
}
impl Guard {
    fn new() -> Guard {
        let mut d = Db::connect(&settings()).unwrap();
        let max_log = d.rows("SELECT IFNULL(MAX(SecurityLogNum),0) FROM securitylog", ()).unwrap()[0][0].as_i64();
        let max_sig = d.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ()).unwrap()[0][0].as_i64();
        let g = Guard { max_log, max_sig };
        g.clean();
        d.execute("INSERT INTO etransmessagetext (EtransMessageTextNum,MessageText) VALUES (?,?)", (ETRANS, ERA)).unwrap();
        d.execute(
            "INSERT INTO etrans (EtransNum,DateTimeTrans,ClearingHouseNum,Etype,EtransMessageTextNum,CarrierNameRaw,TranSetId835,Note,PatientNameRaw,UserNum,AckCode) VALUES (?,'2026-12-24 10:00:00',2,27,?,'Zz Kit Print Insurance','','','',0,'')",
            (ETRANS, ETRANS),
        )
        .unwrap();
        for sql in [
            "INSERT INTO patient (PatNum,LName,FName,Guarantor,Birthdate,PriProv,ClinicNum,PatStatus) VALUES (9842,'Zzkitmail','Pat',9842,'1990-01-01',1,0,0)",
            "INSERT INTO emailaddress (EmailAddressNum,SMTPserver,EmailUsername,SenderAddress,Pop3ServerIncoming,UserNum) VALUES (98431,'','kit@zz.example','','',0)",
            "INSERT INTO emailmessage (EmailMessageNum,PatNum,ToAddress,FromAddress,Subject,BodyText,MsgDateTime,SentOrReceived,RecipientAddress,RawEmailIn,CcAddress,BccAddress,HideIn,MsgType) VALUES (98431,0,'kit@zz.example','pat@zz.example','Question','Line one\r\nLine two',NOW(),2,'kit@zz.example','','','',0,'Manual')",
            "INSERT INTO emailtemplate (EmailTemplateNum,Subject,BodyText,Description,TemplateType) VALUES (98431,'Template [OfficeName]','Hello from [OfficeName]','Zz kit template',0)",
        ] {
            d.execute(sql, ()).unwrap();
        }
        g
    }
    fn clean(&self) {
        let mut d = Db::connect(&settings()).unwrap();
        for sql in [
            "DELETE FROM etrans835 WHERE EtransNum=98421",
            "DELETE FROM etrans WHERE EtransNum=98421",
            "DELETE FROM etransmessagetext WHERE EtransMessageTextNum=98421",
            "DELETE FROM emailattach WHERE EmailMessageNum IN (SELECT EmailMessageNum FROM emailmessage WHERE PatNum=9842 OR EmailMessageNum=98431)",
            "DELETE FROM emailmessage WHERE PatNum=9842 OR EmailMessageNum=98431",
            "DELETE FROM emailtemplate WHERE EmailTemplateNum=98431",
            "DELETE FROM emailaddress WHERE EmailAddressNum=98431",
            "DELETE FROM patient WHERE PatNum=9842",
        ] {
            let _ = d.execute(sql, ());
        }
        let _ = d.execute(&format!("DELETE l, h FROM securitylog l LEFT JOIN securityloghash h ON h.SecurityLogNum=l.SecurityLogNum WHERE l.SecurityLogNum>{} AND l.LogText LIKE 'ERA sheet from %'", self.max_log), ());
        let _ = d.execute(&format!("DELETE FROM signalod WHERE SignalNum>{} AND IType IN (15,76) AND FKey=0 AND FKeyType='Undefined'", self.max_sig), ());
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.clean();
    }
}

#[test]
fn era_print_and_email_compose() {
    // The email setup test changes the same email address rows: take turns (lock order: Preferences, then printing).
    let _prefs = crate::app::setup_prefs::prefs_test::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let _turn = TEST_TURN.lock().unwrap_or_else(|e| e.into_inner());
    *HOOK.lock().unwrap() = Some(vec![]);
    OPENED.lock().unwrap().clear();
    let g = Guard::new();
    let mut h = started();

    // ERA window: Print goes to the printer for the ERA situation, logged as 24.3 logs a sheet.
    main(&mut h).era_view_from(ETRANS).unwrap();
    h.run_steps(6);
    press(&mut h, "Print");
    {
        let m = main(&mut h);
        assert!(m.eras.as_ref().unwrap().notice.is_none(), "{:?}", m.eras.as_ref().unwrap().notice);
        let jobs = HOOK.lock().unwrap().clone().unwrap();
        assert_eq!(jobs.len(), 1, "one print job");
        assert!(jobs[0].title.starts_with("ERA sheet from ") && jobs[0].title.ends_with(" printed"), "{}", jobs[0].title);
        assert_eq!(jobs[0].pages, 1);
        let n = m.session.db.rows(&format!("SELECT COUNT(*) FROM securitylog WHERE SecurityLogNum>{} AND LogText LIKE 'ERA sheet from %'", g.max_log), ()).unwrap()[0][0].as_i64();
        assert_eq!(n, 1, "the Printing audit entry");
    }
    // Preview: the PDF opened.
    press(&mut h, "Preview");
    {
        let opened = OPENED.lock().unwrap().clone();
        assert_eq!(opened.len(), 1);
        let bytes = std::fs::read(&opened[0]).unwrap();
        assert!(bytes.starts_with(b"%PDF"), "a PDF file");
        let _ = std::fs::remove_file(&opened[0]);
    }
    main(&mut h).eras = None;
    h.run_steps(4);

    // Email: Reply to the received message.
    main(&mut h).open_email().unwrap();
    h.run_steps(4);
    {
        let m = main(&mut h);
        let st = m.email.as_mut().unwrap();
        let i = st.v.addresses.iter().position(|a| a.address.email_address_num == 98431).expect("the kit address is listed");
        m.session.inbox_set_address(&mut st.v, i).unwrap();
        st.selected = vec![98431];
    }
    h.run_steps(4);
    press(&mut h, "Reply");
    {
        let cs = main(&mut h).email.as_ref().unwrap().compose.as_ref().expect("the compose window opened");
        assert_eq!(cs.c.msg.to_address, "pat@zz.example");
        assert_eq!(cs.c.msg.from_address, "kit@zz.example");
        assert_eq!(cs.c.msg.subject, "RE: Question");
        assert!(cs.c.msg.body_text.ends_with(" pat@zz.example sent:\r\n>Line one\r\n>Line two"), "{:?}", cs.c.msg.body_text);
        assert_eq!(cs.c.msg.msg_type, "Reply");
        assert!(!cs.c.can_save(), "Save is for a patient's email");
    }
    press(&mut h, "Send");
    assert_eq!(main(&mut h).email.as_ref().unwrap().compose.as_ref().unwrap().notice.as_deref(), Some("The email address in email setup must have an SMTP server."));
    press(&mut h, "OK");
    // Insert the template: the replace question, then the fields filled in.
    {
        let cs = main(&mut h).email.as_mut().unwrap().compose.as_mut().unwrap();
        cs.template = cs.c.templates.iter().position(|t| t.email_template_num == 98431);
        assert!(cs.template.is_some());
    }
    // The template list's Insert (the autograph list has the other).
    h.get_all_by_role_and_label(Role::Button, "Insert").next().unwrap().click();
    h.run_steps(6);
    press(&mut h, "OK");
    {
        let m = main(&mut h);
        let title = m.session.db.pref("PracticeTitle").unwrap().unwrap_or_default();
        let cs = m.email.as_ref().unwrap().compose.as_ref().unwrap();
        assert_eq!(cs.c.msg.subject, format!("Template {title}"));
        assert_eq!(cs.c.msg.body_text, format!("Hello from {title}"));
    }
    press(&mut h, "Cancel");
    assert!(main(&mut h).email.as_ref().unwrap().compose.is_none(), "closed without saving");
    // A patient's draft saved, with an attachment: SentOrReceived stays Neither.
    {
        let m = main(&mut h);
        let addr = m.session.db.select_one::<cd_model::EmailAddress>(98431i64).unwrap().unwrap();
        let mut c = m.session.compose_new(&addr, PAT).unwrap();
        c.msg.to_address = "pat@zz.example".into();
        c.msg.subject = "Draft".into();
        let file = std::env::temp_dir().join("cd-kit-attach.txt");
        std::fs::write(&file, b"kit").unwrap();
        m.session.compose_add_file(&mut c, &file.to_string_lossy()).unwrap();
        let _ = std::fs::remove_file(&file);
        m.email.as_mut().unwrap().compose = Some(Box::new(super::email::ComposeState::new_for_test(c)));
    }
    h.run_steps(4);
    press(&mut h, "Save");
    {
        let m = main(&mut h);
        assert!(m.email.as_ref().unwrap().compose.is_none());
        let r = m.session.db.rows("SELECT EmailMessageNum,SentOrReceived,Subject,MsgType,UserNum FROM emailmessage WHERE PatNum=?", (PAT,)).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!((r[0][1].as_i64(), r[0][2].as_str(), r[0][3].as_str(), r[0][4].as_i64()), (0, "Draft".to_string(), "Manual".to_string(), m.session.user.user_num));
        let a = m.session.db.rows("SELECT DisplayedFileName,ActualFileName FROM emailattach WHERE EmailMessageNum=?", (r[0][0].as_i64(),)).unwrap();
        assert_eq!(a.len(), 1);
        assert_eq!(a[0][0].as_str(), "cd-kit-attach.txt");
        let att = cd_model::EmailAttach { actual_file_name: a[0][1].as_str(), ..Default::default() };
        let path = m.session.attach_file_path(&att).unwrap();
        assert!(std::path::Path::new(&path).exists());
        let _ = std::fs::remove_file(&path);
        let n = m.session.db.rows(&format!("SELECT COUNT(*) FROM signalod WHERE SignalNum>{} AND IType=76", g.max_sig), ()).unwrap()[0][0].as_i64();
        assert!(n >= 1, "the EmailMessages signal");
    }
    *HOOK.lock().unwrap() = None;
}
