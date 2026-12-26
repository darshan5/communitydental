//! The Images module: where a patient's files are kept (the A to Z folders or the database, ImageStore), the list of
//! documents and mounts by category (Documents.GetTreeListTableForPatient), files found in the patient's folder
//! added (AddMissingFilesToDatabase), importing files and pasted pictures, the document window (FrmDocInfo), moving
//! to another category, rotate, flip, crop and brightness/contrast as 24.3 stores them in the document row, export,
//! and deleting documents and mounts with 24.3's checks and audit entries. Cloud A to Z storage, scanning, sensors
//! and the web parts are not built; DICOM files are read through dicom.rs.
use crate::format::short_date_raw;
use crate::{fail, security_log, Error, Result, Session};
use cd_model::*;
use chrono::NaiveDateTime;
use std::path::Path;

/// Where the files are (PrefC.AtoZfolderUsed with FileAtoZ.GetPreferredAtoZpath).
#[derive(Clone, Debug, PartialEq)]
pub enum Storage {
    /// Files kept in the document rows (RawBase64).
    InDatabase,
    /// The A to Z folders at this path (None when no valid path was found).
    LocalAtoZ(Option<String>),
}

/// A row of the image selector: a document or a mount.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeRow {
    pub doc_num: i64,
    pub mount_num: i64,
    pub doc_category: i64,
    pub date_created: chrono::NaiveDate,
    /// The category's place among the visible image categories.
    pub idx_category: i32,
    pub description: String,
    pub img_type: i64,
}

/// The module for one patient.
#[derive(Clone, Debug, Default)]
pub struct ImagesView {
    pub patient: Patient,
    pub storage: Option<Storage>,
    /// The patient's folder ("" when files are in the database).
    pub pat_folder: String,
    /// Visible image categories in order.
    pub categories: Vec<Def>,
    pub rows: Vec<TreeRow>,
}

/// The rotate and flip buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    Left,
    Right,
    Half,
    Flip,
}

/// The document window's boxes.
#[derive(Clone, Debug, Default)]
pub struct DocInfo {
    pub doc: Document,
    pub old: Document,
    pub is_create: bool,
    pub is_mount_item: bool,
    pub can_save: bool,
    pub category_index: usize,
    pub date: String,
    pub time: String,
    pub prov_num: i64,
    pub provs: Vec<(i64, String)>,
    pub img_type: i64,
    pub teeth: String,
    pub description: String,
    pub print_heading: bool,
    pub file_name: String,
    pub size: String,
}

pub const IMAGE_TYPES: [&str; 5] = ["Document", "Radiograph", "Photo", "File", "Attachment"];

/// ODFileUtils.CombinePaths: pieces joined with one backslash, no trailing separator kept on each piece.
pub fn combine(parts: &[&str]) -> String {
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        let mut p = p.trim_end_matches(['\\', '/']).to_string();
        if i < parts.len() - 1 && !p.is_empty() {
            p.push('\\');
        }
        out += &p;
    }
    out
}

/// ImageStore.GetImageFolderName: the letters of last and first name, then the patient number.
pub fn image_folder_name(p: &Patient) -> String {
    let name: String = format!("{}{}", p.l_name, p.f_name).chars().filter(|c| c.is_alphabetic()).collect();
    format!("{name}{}", p.pat_num)
}

/// Documents.GenerateUniqueFileName.
pub fn unique_file_name(ext: &str, p: &Patient, unique: &str) -> String {
    let name: String = format!("{}{}", p.l_name, p.f_name).chars().filter(|c| c.is_alphabetic()).collect();
    format!("{name}{unique}{ext}")
}

/// Path.GetExtension: from the last dot, "" when none.
pub fn extension(name: &str) -> String {
    let file = name.rsplit(['\\', '/']).next().unwrap_or(name);
    match file.rfind('.') {
        Some(i) if i + 1 < file.len() => file[i..].to_string(),
        _ => String::new(),
    }
}

/// ImageStore.HasImageExtension.
pub fn has_image_extension(name: &str) -> bool {
    let e = extension(name).to_lowercase();
    [".jpg", ".jpeg", ".tga", ".bmp", ".tif", ".tiff", ".gif", ".emf", ".exif", ".ico", ".png", ".wmf", ".tig"].contains(&e.as_str())
}

/// Documents.IsAcceptableFileName.
fn acceptable_file_name(name: &str) -> bool {
    !name.to_lowercase().ends_with("thumbs.db") && !name.starts_with('.')
}

/// The EXIF orientation of a JPEG (tag 0x0112), if it has one.
pub fn jpeg_orientation(bytes: &[u8]) -> Option<u16> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 4 <= bytes.len() {
        if bytes[i] != 0xFF {
            return None;
        }
        let marker = bytes[i + 1];
        let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        let seg = bytes.get(i + 4..i + 2 + len)?;
        if marker == 0xE1 && seg.starts_with(b"Exif\0\0") {
            let t = &seg[6..];
            let le = t.get(0..2)? == b"II";
            let u16_at = |o: usize| -> Option<u16> { let b = t.get(o..o + 2)?; Some(if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }) };
            let u32_at = |o: usize| -> Option<u32> { let b = t.get(o..o + 4)?; Some(if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) }) };
            let ifd = u32_at(4)? as usize;
            let n = u16_at(ifd)? as usize;
            for k in 0..n {
                let e = ifd + 2 + k * 12;
                if u16_at(e)? == 0x0112 {
                    return u16_at(e + 8);
                }
            }
            return None;
        }
        i += 2 + len;
    }
    None
}

impl Session {
    /// PrefC.AtoZfolderUsed and the A to Z path: this computer's own path first (ComputerPref.AtoZpath), then the
    /// first of the DocPath entries that has an "A" folder.
    pub fn image_storage(&mut self) -> Result<Storage> {
        let used: i64 = self.db.pref("AtoZfolderUsed")?.and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        match used {
            0 => Ok(Storage::InDatabase),
            1 => {
                let host = std::env::var("COMPUTERNAME").unwrap_or_default();
                let local = self.db.rows("SELECT AtoZpath FROM computerpref WHERE ComputerName=?", (host,))?.first().map(|r| r[0].as_str()).unwrap_or_default();
                if !local.is_empty() {
                    return Ok(Storage::LocalAtoZ(Some(local.trim().to_string())));
                }
                let doc_path = self.db.pref("DocPath")?.unwrap_or_default();
                for p in doc_path.split(';') {
                    if Path::new(&combine(&[p, "A"])).is_dir() {
                        return Ok(Storage::LocalAtoZ(Some(p.trim().to_string())));
                    }
                }
                Ok(Storage::LocalAtoZ(None))
            }
            _ => fail("Images kept in cloud storage (Dropbox or SFTP) are not built yet in this program."),
        }
    }

    /// ImageStore.GetPatientFolder: "" for the database; for A to Z the patient's folder, created when missing, and the
    /// patient's ImageFolder name saved when it was blank.
    pub fn image_patient_folder(&mut self, pat: &mut Patient, storage: &Storage) -> Result<String> {
        let Storage::LocalAtoZ(path) = storage else { return Ok(String::new()) };
        let old = pat.clone();
        if pat.image_folder.is_empty() {
            pat.image_folder = image_folder_name(pat);
        }
        let atoz = path.clone().unwrap_or_default();
        let first = pat.image_folder.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
        let folder = combine(&[&atoz, &first, &pat.image_folder]);
        if atoz.is_empty() {
            return fail(format!("Error.  Could not create folder for patient: {folder}"));
        }
        if !Path::new(&folder).is_dir() && std::fs::create_dir_all(&folder).is_err() {
            return fail(format!("Error.  Could not create folder for patient: {folder}"));
        }
        if old.image_folder.is_empty() {
            self.db.update(&*pat, &old)?;
        }
        Ok(folder)
    }

    /// ModuleSelected (RefreshModuleData): the family's patient, the folder, the ImagingModule entry once per patient
    /// shown (`log` false when the same patient is shown again), files found in the folder added, then the list.
    pub fn images_open(&mut self, pat_num: i64, log: bool) -> Result<ImagesView> {
        let mut patient = self.db.select_one::<Patient>(pat_num)?.ok_or_else(|| Error("The patient was not found.".into()))?;
        let storage = self.image_storage()?;
        let pat_folder = self.image_patient_folder(&mut patient, &storage)?;
        if log {
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::ImagingModule, pat_num, "", 0)?;
        }
        let mut v = ImagesView { patient, storage: Some(storage), pat_folder, ..Default::default() };
        self.images_add_missing(&mut v)?;
        self.images_refresh(&mut v)?;
        Ok(v)
    }

    pub fn image_cats(&mut self, all: bool) -> Result<Vec<Def>> {
        let sql = if all { "WHERE Category = ? ORDER BY ItemOrder" } else { "WHERE Category = ? AND IsHidden = 0 ORDER BY ItemOrder" };
        Ok(self.db.select::<Def>(sql, (DefCat::ImageCats.0,))?)
    }

    /// FillImageSelector: the categories and Documents.GetTreeListTableForPatient (documents in no category moved to
    /// the first one; mount items left out; by category, then date created, as 24.3 sorts them).
    pub fn images_refresh(&mut self, v: &mut ImagesView) -> Result<()> {
        v.categories = self.image_cats(false)?;
        v.rows = self.images_tree(v.patient.pat_num)?;
        Ok(())
    }

    pub fn images_tree(&mut self, pat_num: i64) -> Result<Vec<TreeRow>> {
        let all = self.image_cats(true)?;
        let shown = self.image_cats(false)?;
        let first = shown.first().map_or(0, |d| d.def_num);
        let order = |cat: i64| shown.iter().position(|d| d.def_num == cat).map_or(-1, |i| i as i32);
        let list = all.iter().map(|d| d.def_num.to_string()).collect::<Vec<_>>().join(",");
        let stray: Vec<i64> = self
            .db
            .rows(&format!("SELECT DocNum FROM document WHERE PatNum={pat_num} AND (DocCategory NOT IN ({}) OR DocCategory < 0)", if list.is_empty() { "0".into() } else { list }), ())?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        if !stray.is_empty() {
            let ors = stray.iter().map(|n| format!("DocNum='{n}' ")).collect::<Vec<_>>().join("OR ");
            self.db.execute(&format!("UPDATE document SET DocCategory='{first}' WHERE PatNum='{pat_num}' AND ({ors})"), ())?;
        }
        let mut rows: Vec<TreeRow> = vec![];
        for r in self.db.rows(&format!("SELECT DocNum,DocCategory,DateCreated,Description,ImgType,MountItemNum FROM document WHERE PatNum='{pat_num}'"), ())? {
            let cat = r[1].as_i64();
            if order(cat) < 0 || r[5].as_i64() != 0 {
                continue;
            }
            rows.push(TreeRow { doc_num: r[0].as_i64(), mount_num: 0, doc_category: cat, date_created: r[2].as_date(), idx_category: order(cat), description: r[3].as_str(), img_type: r[4].as_i64() });
        }
        let stray: Vec<i64> = self.db.rows(&format!("SELECT MountNum FROM mount WHERE PatNum='{pat_num}' AND DocCategory<0"), ())?.iter().map(|r| r[0].as_i64()).collect();
        if !stray.is_empty() {
            let ors = stray.iter().map(|n| format!("MountNum='{n}' ")).collect::<Vec<_>>().join("OR ");
            self.db.execute(&format!("UPDATE mount SET DocCategory='{first}' WHERE PatNum='{pat_num}' AND ({ors})"), ())?;
        }
        for r in self.db.rows(&format!("SELECT MountNum,DocCategory,DateCreated,Description FROM mount WHERE PatNum='{pat_num}'"), ())? {
            let cat = r[1].as_i64();
            if order(cat) < 0 {
                continue;
            }
            rows.push(TreeRow { doc_num: 0, mount_num: r[0].as_i64(), doc_category: cat, date_created: r[2].as_date(), idx_category: order(cat), description: r[3].as_str(), img_type: 0 });
        }
        let desc = self.db.pref("ImagingOrderDescending")?.as_deref() == Some("1");
        crate::dotnet_sort::sort_by(&mut rows, |a, b| a.idx_category.cmp(&b.idx_category).then(if desc { b.date_created.cmp(&a.date_created) } else { a.date_created.cmp(&b.date_created) }));
        Ok(rows)
    }

    /// The text of 24.3's document entries (ImageStore.LogDocument).
    fn log_document(&mut self, start: &str, perm: EnumPermType, d: &Document, previous: NaiveDateTime) -> Result<()> {
        let mut msg = format!("{start}{}", d.file_name);
        if !d.description.is_empty() {
            msg += &format!(" with description {}", d.description.chars().take(50).collect::<String>());
        }
        msg += &format!(" with category {}", self.cat_name(d.doc_category)?);
        let user = self.user.clone();
        security_log::write_full(&mut self.db, &user, perm, d.pat_num, &msg, d.doc_num, previous)
    }

    pub(crate) fn cat_name(&mut self, def_num: i64) -> Result<String> {
        Ok(self.db.select_one::<Def>(def_num)?.map(|d| d.item_name).unwrap_or_default())
    }

    /// Documents.Insert: the row, then a file name made from the patient's name and the new number when only an
    /// extension was given ("x" put in front while another of the patient's files has that name).
    fn document_insert(&mut self, d: &mut Document, p: &Patient) -> Result<()> {
        self.db.insert(d)?;
        if d.file_name != extension(&d.file_name) {
            return Ok(());
        }
        let old = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_default();
        d.file_name = unique_file_name(&d.file_name, p, &d.doc_num.to_string());
        let used: Vec<String> = self.db.rows("SELECT FileName FROM document WHERE PatNum=?", (d.pat_num,))?.iter().map(|r| r[0].as_str()).collect();
        while used.contains(&d.file_name) {
            d.file_name = format!("x{}", d.file_name);
        }
        // Crud update of every column.
        self.db.update(&*d, &old)?;
        *d = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_default();
        Ok(())
    }

    /// ImageStore.AddMissingFilesToDatabase (Documents.InsertMissing): files in the patient's folder with no row get
    /// one in the first category (or the category of a "_123_" prefix, which is taken off the name).
    pub fn images_add_missing(&mut self, v: &mut ImagesView) -> Result<usize> {
        if !matches!(v.storage, Some(Storage::LocalAtoZ(_))) || v.pat_folder.is_empty() {
            return Ok(0);
        }
        let Ok(dir) = std::fs::read_dir(&v.pat_folder) else { return Ok(0) };
        let mut files: Vec<String> = vec![];
        for e in dir.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 2 != 0 {
                    continue;
                }
            }
            files.push(e.file_name().to_string_lossy().into_owned());
        }
        // DirectoryInfo.GetFiles lists in NTFS order: by the upper-cased name.
        files.sort_by_key(|f| f.to_uppercase());
        let cats: Vec<i64> = self.image_cats(true)?.iter().map(|d| d.def_num).collect();
        let first = self.image_cats(false)?.first().map_or(0, |d| d.def_num);
        let have: Vec<String> = self.db.rows("SELECT FileName FROM document WHERE PatNum=? ORDER BY FileName", (v.patient.pat_num,))?.iter().map(|r| r[0].as_str()).collect();
        let mut added = 0;
        for f in files {
            let mut name = f.clone();
            if !acceptable_file_name(&name) || have.contains(&name) {
                continue;
            }
            let mut prefix = String::new();
            let digits = name.strip_prefix('_').map(|r| r.chars().take_while(|c| c.is_ascii_digit()).count());
            if let Some(n) = digits {
                if name[1 + n..].starts_with('_') {
                    prefix = name[..n + 2].to_string();
                    name = name[n + 2..].to_string();
                    while Path::new(&combine(&[&v.pat_folder, &name])).exists() {
                        name = format!("x{name}");
                    }
                    let _ = std::fs::rename(combine(&[&v.pat_folder, &f]), combine(&[&v.pat_folder, &name]));
                }
            }
            let pre: i64 = prefix.trim_matches('_').parse().unwrap_or(0);
            let dicom_win = if name.to_lowercase().ends_with(".dcm") {
                // DICOM pictures come with their own windowing, worked out from the file.
                let bytes = std::fs::read(combine(&[&v.pat_folder, &name])).map_err(|e| Error(e.to_string()))?;
                let Some(mut b) = crate::dicom::read(&bytes) else { return fail(format!("Unable to read the DICOM file {name}.")) };
                crate::dicom::calculate_windowing_on_import(&mut b);
                Some((b.windowing_min, b.windowing_max))
            } else {
                None
            };
            let mut d = Document {
                doc_category: if cats.contains(&pre) { pre } else { first },
                date_created: crate::tasks_edit::client_now(),
                description: name.clone(),
                file_name: name.clone(),
                pat_num: v.patient.pat_num,
                ..Default::default()
            };
            if let Some((lo, hi)) = dicom_win {
                d.img_type = ImageType::Radiograph;
                d.print_heading = true;
                d.windowing_min = lo;
                d.windowing_max = hi;
            }
            let p = v.patient.clone();
            self.document_insert(&mut d, &p)?;
            added += 1;
            let cat = self.cat_name(d.doc_category)?;
            let text = format!("Document Created: A file, {}, placed into the patient's AtoZ images folder from outside of the program was detected and a record automatically inserted into the first image category, {cat}", d.file_name);
            let user = self.user.clone();
            security_log::write(&mut self.db, &user, EnumPermType::ImageEdit, d.pat_num, &text, d.doc_num)?;
        }
        Ok(added)
    }

    /// The file's bytes (from the folder or the row).
    pub fn image_bytes(&mut self, v: &ImagesView, d: &Document) -> Result<Vec<u8>> {
        match &v.storage {
            Some(Storage::InDatabase) => {
                use base64::Engine;
                let raw = if d.raw_base64.is_empty() { self.db.select_one::<Document>(d.doc_num)?.map(|x| x.raw_base64).unwrap_or_default() } else { d.raw_base64.clone() };
                // Convert.FromBase64String ignores white space (MySQL's TO_BASE64 breaks lines).
                let clean: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
                base64::engine::general_purpose::STANDARD.decode(clean).map_err(|e| Error(e.to_string()))
            }
            _ => std::fs::read(combine(&[&v.pat_folder, &d.file_name])).map_err(|e| Error(format!("Unable to open {}: {e}", d.file_name))),
        }
    }

    /// The path of the file in the patient's folder, for opening it in its own program ("" in the database).
    pub fn image_path(v: &ImagesView, d: &Document) -> String {
        if v.pat_folder.is_empty() {
            String::new()
        } else {
            combine(&[&v.pat_folder, &d.file_name])
        }
    }

    /// ImageStore.SaveDocument: the bytes into the folder or the row, then 24.3's "... Created" entry.
    fn save_document(&mut self, v: &ImagesView, d: &mut Document, bytes: &[u8]) -> Result<()> {
        match &v.storage {
            Some(Storage::InDatabase) => {
                use base64::Engine;
                d.raw_base64 = base64::engine::general_purpose::STANDARD.encode(bytes);
            }
            _ => {
                let path = combine(&[&v.pat_folder, &d.file_name]);
                if Path::new(&path).exists() {
                    return fail(format!("The file '{path}' already exists."));
                }
                std::fs::write(&path, bytes).map_err(|e| Error(e.to_string()))?;
            }
        }
        let start = format!("{} Created: ", ImageType(d.img_type.0).name());
        self.log_document(&start, EnumPermType::ImageCreate, d, cd_model::table::MIN_DATETIME)
    }

    /// Import (ImageStore.Import from a file): the type by extension (a JPEG's EXIF orientation as its rotation), the
    /// date the file was last written, a new row with its file name, then the file saved. ImageCreate permission.
    pub fn image_import_file(&mut self, v: &mut ImagesView, path: &str, category: i64) -> Result<Document> {
        self.require(EnumPermType::ImageCreate)?;
        let bytes = std::fs::read(path).map_err(|e| Error(format!("Unable to copy file, May be in use: {e}: {path}")))?;
        let ext = extension(path);
        let mut d = Document { pat_num: v.patient.pat_num, doc_category: category, ..Default::default() };
        d.file_name = if ext.is_empty() {
            let is_image = bytes.starts_with(&[0xFF, 0xD8]) || bytes.starts_with(b"\x89PNG") || bytes.starts_with(b"BM") || bytes.starts_with(b"GIF8") || bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*");
            if is_image { ".jpg".into() } else { ".txt".into() }
        } else {
            ext.clone()
        };
        let modified: chrono::DateTime<chrono::Local> = std::fs::metadata(path).and_then(|m| m.modified()).map(chrono::DateTime::from).unwrap_or_else(|_| chrono::Local::now());
        let t = modified.naive_local();
        d.date_created = t.with_nanosecond(0).unwrap_or(t);
        if has_image_extension(&d.file_name) {
            d.img_type = ImageType::Photo;
            let low = path.to_lowercase();
            if low.ends_with("jpg") || low.ends_with("jpeg") {
                d.degrees_rotated = match jpeg_orientation(&bytes) {
                    Some(6) => 90.0,
                    Some(3) => 180.0,
                    Some(8) => 270.0,
                    _ => 0.0,
                };
            }
        } else if d.file_name.to_lowercase().ends_with(".dcm") {
            d.img_type = ImageType::Radiograph;
            let Some(mut b) = crate::dicom::read(&bytes) else { return fail(format!("Unable to read the DICOM file {path}.")) };
            crate::dicom::calculate_windowing_on_import(&mut b);
            d.print_heading = true;
            d.windowing_min = b.windowing_min;
            d.windowing_max = b.windowing_max;
        } else {
            d.img_type = ImageType::Document;
        }
        let p = v.patient.clone();
        self.document_insert(&mut d, &p)?;
        if let Err(e) = self.save_document(v, &mut d, &bytes) {
            self.db.execute("UPDATE securitylog SET FKey=0 WHERE FKey=? AND PermType IN (44,89)", (d.doc_num,))?;
            self.db.execute("DELETE FROM document WHERE DocNum=?", (d.doc_num,))?;
            return Err(e);
        }
        if matches!(v.storage, Some(Storage::InDatabase)) {
            let old = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_default();
            self.db.update(&d, &old)?;
        }
        self.images_refresh(v)?;
        Ok(d)
    }

    /// The folder and storage for a patient's documents without opening the Images module (ImageStore's
    /// GetPatientFolder, as an import from another window does).
    pub fn images_view_for(&mut self, p: &Patient) -> Result<ImagesView> {
        let mut patient = p.clone();
        let storage = self.image_storage()?;
        let pat_folder = self.image_patient_folder(&mut patient, &storage)?;
        Ok(ImagesView { patient, storage: Some(storage), pat_folder, ..Default::default() })
    }

    /// ImageStore.Import of a file this program just wrote (a statement's PDF): `name` gives the extension, the date
    /// created is now, no permission is asked.
    pub fn image_import_named(&mut self, v: &mut ImagesView, bytes: &[u8], name: &str, category: i64) -> Result<Document> {
        let ext = extension(name);
        let mut d = Document { pat_num: v.patient.pat_num, doc_category: category, file_name: ext.clone(), date_created: crate::tasks_edit::client_now(), ..Default::default() };
        d.img_type = if has_image_extension(&ext) { ImageType::Photo } else { ImageType::Document };
        let p = v.patient.clone();
        self.document_insert(&mut d, &p)?;
        if let Err(e) = self.save_document(v, &mut d, bytes) {
            self.db.execute("UPDATE securitylog SET FKey=0 WHERE FKey=? AND PermType IN (44,89)", (d.doc_num,))?;
            self.db.execute("DELETE FROM document WHERE DocNum=?", (d.doc_num,))?;
            return Err(e);
        }
        if matches!(v.storage, Some(Storage::InDatabase)) {
            let old = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_default();
            self.db.update(&d, &old)?;
        }
        Ok(d)
    }

    /// Paste of a picture (ImageStore.Import of a bitmap): a JPEG made by the caller, saved as a new Photo dated now.
    pub fn image_import_bytes(&mut self, v: &mut ImagesView, bytes: &[u8], ext: &str, img_type: ImageType, category: i64) -> Result<Document> {
        self.require(EnumPermType::ImageCreate)?;
        let mut d = Document { img_type, file_name: ext.into(), date_created: crate::tasks_edit::client_now(), pat_num: v.patient.pat_num, doc_category: category, ..Default::default() };
        let p = v.patient.clone();
        self.document_insert(&mut d, &p)?;
        if let Err(e) = self.save_document(v, &mut d, bytes) {
            self.db.execute("DELETE FROM document WHERE DocNum=?", (d.doc_num,))?;
            return Err(e);
        }
        if matches!(v.storage, Some(Storage::InDatabase)) {
            let old = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_default();
            self.db.update(&d, &old)?;
        }
        self.images_refresh(v)?;
        Ok(d)
    }

    /// ImageStore.Import of a bitmap where 24.3 checks no permission (such as the perio chart's Save to Images).
    pub(crate) fn image_import_unchecked(&mut self, v: &mut ImagesView, bytes: &[u8], ext: &str, img_type: ImageType, category: i64) -> Result<Document> {
        let mut d = Document { img_type, file_name: ext.into(), date_created: crate::tasks_edit::client_now(), pat_num: v.patient.pat_num, doc_category: category, ..Default::default() };
        let p = v.patient.clone();
        self.document_insert(&mut d, &p)?;
        if let Err(e) = self.save_document(v, &mut d, bytes) {
            self.db.execute("DELETE FROM document WHERE DocNum=?", (d.doc_num,))?;
            return Err(e);
        }
        if matches!(v.storage, Some(Storage::InDatabase)) {
            let old = self.db.select_one::<Document>(d.doc_num)?.unwrap_or_default();
            self.db.update(&d, &old)?;
        }
        Ok(d)
    }

    /// The checks before Delete (DeleteDocument): ImageDelete for the document's date, then a task attachment or lab
    /// order stops it. Returns the question to ask.
    pub fn image_delete_check(&mut self, d: &Document, in_mount: bool) -> Result<&'static str> {
        self.require_dated(EnumPermType::ImageDelete, d.date_created.date(), 0, -1.0)?;
        self.image_delete_blockers(d)?;
        Ok(if in_mount {
            "Delete item from within the mount?"
        } else if d.img_type == ImageType::Document || d.img_type == ImageType::File {
            "Delete document?"
        } else {
            "Delete image?"
        })
    }

    fn image_delete_blockers(&mut self, d: &Document) -> Result<()> {
        if let Some(r) = self.db.rows("SELECT TaskNum FROM taskattachment WHERE DocNum = ?", (d.doc_num,))?.first() {
            return fail(format!("This document is attached to task {}. Detach document from this task before deleting the document.", r[0].as_i64()));
        }
        if let Some(r) = self.db.rows("SELECT ehrlab.ObservationDateTimeStart FROM ehrlabimage JOIN ehrlab ON ehrlab.EhrLabNum=ehrlabimage.EhrLabNum WHERE ehrlabimage.DocNum=? LIMIT 1", (d.doc_num,))?.first() {
            let s = format!("{:0<8}", r[0].as_str());
            let date = chrono::NaiveDate::parse_from_str(&s[..8], "%Y%m%d").map(short_date_raw).unwrap_or_default();
            return fail(format!("This image is attached to a lab order for this patient on {date}. Detach image from this lab order before deleting the image."));
        }
        Ok(())
    }

    /// Delete after OK (or a cancelled import): statements let go of it, then ImageStore.DeleteDocuments.
    pub fn image_delete(&mut self, v: &mut ImagesView, d: &Document) -> Result<()> {
        self.db.execute("UPDATE statement SET DocNum=0 WHERE DocNum=?", (d.doc_num,))?;
        self.delete_documents(v, std::slice::from_ref(d))?;
        self.images_refresh(v)
    }

    /// ImageStore.DeleteDocuments: refused while a sheet shows the image; the file removed (with the "Document Deleted"
    /// entry) and the row and its captures, drawings and AI requests deleted.
    pub(crate) fn delete_documents(&mut self, v: &ImagesView, docs: &[Document]) -> Result<()> {
        for d in docs {
            let sheets = self.db.rows(
                &format!(
                    "SELECT sheet.DateTimeSheet FROM sheetfield LEFT JOIN sheet ON sheet.SheetNum = sheetfield.SheetNum WHERE IsDeleted=0 AND FieldType = 10 AND FieldValue = '{0}' GROUP BY sheet.SheetNum \
                    UNION SELECT sheet.DateTimeSheet FROM sheet WHERE sheet.SheetType={1} AND sheet.IsDeleted=0 AND sheet.DocNum={0}",
                    d.doc_num,
                    SheetTypeEnum::ReferralLetter.0
                ),
                (),
            )?;
            if !sheets.is_empty() {
                let mut msg = "Cannot delete image, it is referenced by sheets with the following dates:".to_string();
                for s in sheets {
                    msg += &format!("\r\n{}", short_date_raw(s[0].as_date()));
                }
                return fail(msg);
            }
            if matches!(v.storage, Some(Storage::LocalAtoZ(_))) {
                let path = combine(&[&v.pat_folder, &d.file_name]);
                if Path::new(&path).exists() {
                    if std::fs::remove_file(&path).is_err() {
                        return fail("Could not delete file.  It may be in use by another program, flagged as read-only, or you might not have sufficient permissions.");
                    }
                    self.log_document("Document Deleted: ", EnumPermType::ImageDelete, d, d.date_t_stamp)?;
                }
            }
            // DocumentCrud.Delete clears the FKey of the document's audit entries.
            self.db.execute("UPDATE securitylog SET FKey=0 WHERE FKey=? AND PermType IN (44,89)", (d.doc_num,))?;
            self.db.execute("DELETE FROM document WHERE DocNum=?", (d.doc_num,))?;
            for t in ["eclipboardimagecapture", "imagedraw", "pearlrequest"] {
                self.db.execute(&format!("DELETE FROM {t} WHERE DocNum=?"), (d.doc_num,))?;
            }
        }
        Ok(())
    }

    /// ImageStore.DeleteThumbnailImage: the cached thumbnail goes after an edit.
    fn delete_thumbnail(v: &ImagesView, d: &Document) {
        if matches!(v.storage, Some(Storage::LocalAtoZ(_))) {
            let _ = std::fs::remove_file(combine(&[&v.pat_folder, "Thumbnails", &d.file_name]));
        }
    }

    /// Dragging a document or mount onto another category.
    pub fn image_move(&mut self, v: &mut ImagesView, doc_num: i64, mount_num: i64, category: i64) -> Result<()> {
        let user = self.user.clone();
        if doc_num != 0 {
            let Some(d) = self.db.select_one::<Document>(doc_num)? else { return fail("Document was previously deleted.") };
            let mut text = format!("Document moved: {}", d.file_name);
            if !d.description.is_empty() {
                text += &format!(" with description {}", d.description.chars().take(50).collect::<String>());
            }
            text += &format!(" from category {} to category {}", self.cat_name(d.doc_category)?, self.cat_name(category)?);
            security_log::write_full(&mut self.db, &user, EnumPermType::ImageEdit, d.pat_num, &text, d.doc_num, d.date_t_stamp)?;
            let mut n = d.clone();
            n.doc_category = category;
            self.db.update(&n, &d)?;
        } else if mount_num != 0 {
            let Some(m) = self.db.select_one::<Mount>(mount_num)? else { return Ok(()) };
            let text = format!("Mount moved from {} to {}", self.cat_name(m.doc_category)?, self.cat_name(category)?);
            security_log::write(&mut self.db, &user, EnumPermType::ImageEdit, m.pat_num, &text, 0)?;
            let mut n = m.clone();
            n.doc_category = category;
            self.db.update(&n, &m)?;
            // Documents.UpdateDocCategoryForMountItems.
            for (_, d) in self.mount_documents(mount_num)? {
                if let Some(d) = d {
                    let mut nd = d.clone();
                    nd.doc_category = category;
                    self.db.update(&nd, &d)?;
                }
            }
        }
        self.images_refresh(v)
    }

    /// Rotate Left / Right / 180 and Flip, for a document or an item of a mount (`mount` gives its description for
    /// the entry): ImageEdit for the document's date; refused while cropped off center.
    pub fn image_turn(&mut self, v: &ImagesView, doc_num: i64, turn: Turn, mount: Option<&Mount>) -> Result<Document> {
        let Some(old) = self.db.select_one::<Document>(doc_num)? else { return fail("Document was previously deleted.") };
        self.require_dated(EnumPermType::ImageEdit, old.date_created.date(), 0, -1.0)?;
        let mut d = old.clone();
        if turn != Turn::Flip && d.crop_w > 0 && d.crop_x != 0 && d.crop_y != 0 {
            return fail("Remove crop before attempting to change rotation.");
        }
        let what = match turn {
            Turn::Flip => {
                d.is_flipped = !d.is_flipped;
                if d.degrees_rotated == 90.0 {
                    d.degrees_rotated = 270.0;
                } else if d.degrees_rotated == 270.0 {
                    d.degrees_rotated = 90.0;
                }
                "flipped horizontally"
            }
            Turn::Left | Turn::Right => {
                if mount.is_some() && d.crop_w != 0 {
                    std::mem::swap(&mut d.crop_w, &mut d.crop_h);
                }
                if turn == Turn::Left {
                    d.degrees_rotated -= 90.0;
                    while d.degrees_rotated < 0.0 {
                        d.degrees_rotated += 360.0;
                    }
                    "rotated left 90 degrees"
                } else {
                    d.degrees_rotated = (d.degrees_rotated + 90.0) % 360.0;
                    "rotated right 90 degrees"
                }
            }
            Turn::Half => {
                if d.degrees_rotated >= 180.0 {
                    d.degrees_rotated -= 180.0;
                } else {
                    d.degrees_rotated += 180.0;
                }
                "rotated 180 degrees"
            }
        };
        self.db.update(&d, &old)?;
        Self::delete_thumbnail(v, &d);
        let cat = self.cat_name(d.doc_category)?;
        let text = match mount {
            Some(m) => format!("Document Edited: {} within mount {} with category {cat} {what}", d.file_name, m.description),
            None => format!("Document Edited: {} with category {cat} {what}", d.file_name),
        };
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::ImageEdit, v.patient.pat_num, &text, 0)?;
        Ok(d)
    }

    /// Crop to Rectangle (after OK): the center and size in the shown image's coordinates (Y up from the center).
    pub fn image_crop(&mut self, v: &ImagesView, doc_num: i64, x: i32, y: i32, w: i32, h: i32) -> Result<Document> {
        let Some(old) = self.db.select_one::<Document>(doc_num)? else { return fail("Document was previously deleted.") };
        let mut d = old.clone();
        d.crop_x = x;
        d.crop_y = y;
        d.crop_w = w;
        d.crop_h = h;
        self.db.update(&d, &old)?;
        Self::delete_thumbnail(v, &d);
        let text = format!("Document Edited: {} with category {} was changed using the Crop button", d.file_name, self.cat_name(d.doc_category)?);
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::ImageEdit, v.patient.pat_num, &text, 0)?;
        Ok(d)
    }

    /// The brightness/contrast slider let go: the document saved with its new windowing (no entry, as in 24.3).
    pub fn image_windowing(&mut self, v: &ImagesView, doc_num: i64, min: i32, max: i32) -> Result<Document> {
        let Some(old) = self.db.select_one::<Document>(doc_num)? else { return fail("Document was previously deleted.") };
        let mut d = old.clone();
        d.windowing_min = min;
        d.windowing_max = max;
        self.db.update(&d, &old)?;
        Self::delete_thumbnail(v, &d);
        Ok(d)
    }

    /// FrmDocInfo_Load.
    pub fn doc_info_open(&mut self, v: &ImagesView, doc_num: i64, is_create: bool, is_mount_item: bool) -> Result<DocInfo> {
        let Some(d) = self.db.select_one::<Document>(doc_num)? else { return fail("Document was previously deleted.") };
        let can_save = is_create || self.require_dated(EnumPermType::ImageEdit, d.date_created.date(), 0, -1.0).is_ok();
        let cats = self.image_cats(false)?;
        let category_index = cats.iter().position(|c| c.def_num == d.doc_category).unwrap_or(0);
        let mut provs = vec![(0, "None".to_string())];
        provs.extend(self.db.select::<Provider>("WHERE IsHidden = 0 ORDER BY ItemOrder", ())?.into_iter().map(|p| (p.prov_num, p.abbr)));
        let (file_name, size) = match &v.storage {
            Some(Storage::InDatabase) => (String::new(), group_thousands(d.raw_base64.len() as u64)),
            _ => {
                let f = combine(&[&v.pat_folder, &d.file_name]);
                let size = std::fs::metadata(&f).map(|m| group_thousands(m.len())).unwrap_or_default();
                (f, size)
            }
        };
        let (pm, h) = chrono::Timelike::hour12(&d.date_created);
        let time = format!("{}:{:02}:{:02} {}", h, chrono::Timelike::minute(&d.date_created), chrono::Timelike::second(&d.date_created), if pm { "PM" } else { "AM" });
        Ok(DocInfo {
            category_index,
            date: short_date_raw(d.date_created.date()),
            time,
            prov_num: d.prov_num,
            provs,
            img_type: d.img_type.0,
            teeth: crate::treat_plan::display_range(&d.tooth_numbers),
            description: d.description.clone(),
            print_heading: d.print_heading,
            file_name,
            size,
            is_create,
            is_mount_item,
            can_save,
            old: d.clone(),
            doc: d,
        })
    }

    /// FrmDocInfo Save: the date and time checked (a later date needs ImageDelete for the old date), the tooth range
    /// parsed, then the document saved with its "Document Edited" entry when something changed.
    pub fn doc_info_save(&mut self, v: &mut ImagesView, e: &mut DocInfo) -> Result<()> {
        let Some(date) = crate::format::parse_short_date(&e.date) else {
            return fail(if e.date.trim().is_empty() { "Please enter a date." } else { "Please fix data entry errors first." });
        };
        if e.time.trim().is_empty() {
            return fail("Please enter a time.");
        }
        let Some(time) = parse_time(&e.time) else { return fail("Please enter a valid time.") };
        let entered = date.and_time(time);
        if entered > e.doc.date_created && self.require_dated(EnumPermType::ImageDelete, e.doc.date_created.date(), 0, -1.0).is_err() {
            return fail(format!(
                "Not allowed to future date this image from: \r\n{} to {}\r\n\r\nA user with the SecurityAdmin permission must grant you access for:\r\nImage Delete",
                crate::format::date_time(e.doc.date_created),
                crate::format::date_time(entered)
            ));
        }
        let teeth = parse_tooth_range(&e.teeth)?;
        let cats = self.image_cats(false)?;
        let mut d = e.doc.clone();
        d.tooth_numbers = teeth;
        d.doc_category = cats.get(e.category_index).map_or(d.doc_category, |c| c.def_num);
        d.date_created = entered;
        d.prov_num = e.prov_num;
        d.description = e.description.clone();
        d.img_type = ImageType(e.img_type);
        d.print_heading = e.print_heading;
        if self.db.update(&d, &e.old)? {
            let prev = e.old.date_t_stamp;
            self.log_document("Document Edited: ", EnumPermType::ImageEdit, &d, prev)?;
        }
        e.doc = d;
        self.images_refresh(v)
    }

    /// Export, after the file is written by the caller (images are drawn with their crop and rotation; other files
    /// copied with [`Session::image_bytes`]): ImageExport for the document's date was checked first with
    /// [`Session::image_export_check`].
    pub fn image_export_log(&mut self, d: &Document, path: &str) -> Result<()> {
        let dir = Path::new(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let text = format!("Document Exported: {} with category {} to {dir}", d.file_name, self.cat_name(d.doc_category)?);
        let user = self.user.clone();
        security_log::write_full(&mut self.db, &user, EnumPermType::ImageExport, d.pat_num, &text, d.doc_num, d.date_t_stamp)
    }

    pub fn image_export_check(&mut self, d: &Document) -> Result<()> {
        self.require_dated(EnumPermType::ImageExport, d.date_created.date(), 0, -1.0)
    }

    /// The items of a mount in order, each with its document if one has been taken.
    pub fn mount_documents(&mut self, mount_num: i64) -> Result<Vec<(MountItem, Option<Document>)>> {
        // MountItems.GetItemsForMount as 24.3 sends it (plain text), so items with the same order come back as there.
        let items = self.db.query_text::<MountItem>(&format!("SELECT * FROM mountitem WHERE MountNum='{mount_num}' ORDER BY ItemOrder"))?;
        let mut out = vec![];
        for it in items {
            let d = self.db.select::<Document>("WHERE MountItemNum = ?", (it.mount_item_num,))?.pop();
            out.push((it, d));
        }
        Ok(out)
    }

    /// Deleting a whole mount: ImageDelete for its date when it has images (the question first), the images, then the
    /// mount with its "Mount Deleted" entry.
    pub fn mount_delete(&mut self, v: &mut ImagesView, mount_num: i64) -> Result<()> {
        let Some(m) = self.db.select_one::<Mount>(mount_num)? else { return Ok(()) };
        let docs: Vec<Document> = self.mount_documents(mount_num)?.into_iter().filter_map(|x| x.1).collect();
        if !docs.is_empty() {
            for d in &docs {
                self.db.execute("UPDATE statement SET DocNum=0 WHERE DocNum=?", (d.doc_num,))?;
            }
            self.delete_documents(v, &docs)?;
        }
        self.db.execute("DELETE FROM mount WHERE MountNum=?", (mount_num,))?;
        self.db.execute("DELETE FROM mountitem WHERE MountNum=?", (mount_num,))?;
        let text = format!("Mount Deleted: {} with category {}", m.description, self.cat_name(m.doc_category)?);
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::ImageDelete, v.patient.pat_num, &text, 0)?;
        self.images_refresh(v)
    }

    /// The check before deleting a mount with images: ImageDelete for the mount's date.
    pub fn mount_delete_check(&mut self, mount_num: i64) -> Result<bool> {
        let Some(m) = self.db.select_one::<Mount>(mount_num)? else { return Ok(false) };
        let has = self.mount_documents(mount_num)?.iter().any(|x| x.1.is_some());
        if has {
            self.require_dated(EnumPermType::ImageDelete, m.date_created.date(), 0, -1.0)?;
        }
        Ok(has)
    }
}

/// "n0": 1,234,567.
fn group_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// DateTime.TryParse of a time: 9:05:03 AM, 9:05 PM, 21:05, 21:05:03.
fn parse_time(t: &str) -> Option<chrono::NaiveTime> {
    let t = t.trim().to_uppercase();
    for f in ["%I:%M:%S %p", "%I:%M %p", "%H:%M:%S", "%H:%M"] {
        if let Ok(x) = chrono::NaiveTime::parse_from_str(&t, f) {
            return Some(x);
        }
    }
    None
}

/// Tooth.ParseRange for universal numbering: 1-32, A-T and supernumeraries 51-82 / AS-TS, ranges with dashes;
/// returned sorted and comma separated.
pub fn parse_tooth_range(text: &str) -> Result<String> {
    let t = text.replace(' ', "");
    if t.is_empty() {
        return Ok(String::new());
    }
    let valid = |s: &str| -> bool {
        if let Ok(n) = s.parse::<i32>() {
            return !s.starts_with('0') && ((1..=32).contains(&n) || (51..=82).contains(&n));
        }
        let b = s.as_bytes();
        (b.len() == 1 && (b'A'..=b'T').contains(&b[0])) || (b.len() == 2 && (b'A'..=b'T').contains(&b[0]) && b[1] == b'S')
    };
    // Tooth.ToOrdinal: 1-32 permanent, A-T primary after them, supernumeraries after those.
    let ordinal = |s: &str| -> i32 {
        if let Ok(n) = s.parse::<i32>() {
            return if n > 50 { n - 50 + 52 } else { n };
        }
        let c = s.as_bytes()[0] as i32 - b'A' as i32 + 1;
        if s.len() == 2 { 84 + c } else { 32 + c }
    };
    let from_ordinal = |o: i32| -> String {
        if o <= 32 {
            o.to_string()
        } else if o <= 52 {
            ((b'A' + (o - 33) as u8) as char).to_string()
        } else if o <= 84 {
            (o - 52 + 50).to_string()
        } else {
            format!("{}S", (b'A' + (o - 85) as u8) as char)
        }
    };
    let mut teeth: Vec<String> = vec![];
    for part in t.split(',') {
        if let Some((a, b)) = part.split_once('-') {
            let (a, b) = (a.to_uppercase(), b.to_uppercase());
            if !valid(&a) {
                return fail(format!("{a} is not a valid tooth number."));
            }
            if !valid(&b) {
                return fail(format!("{b} is not a valid tooth number."));
            }
            let (s, e) = (ordinal(&a), ordinal(&b));
            if e < s {
                return fail("Range specified is impossible.");
            }
            for o in s..=e {
                teeth.push(from_ordinal(o));
            }
        } else {
            let p = part.to_uppercase();
            if !valid(&p) {
                return fail(format!("{p} is not a valid tooth number."));
            }
            teeth.push(p);
        }
    }
    teeth.sort_by_key(|s| ordinal(s));
    Ok(teeth.join(","))
}

use chrono::Timelike;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_ranges() {
        let p = Patient { pat_num: 15, l_name: "O'Smith-Jr".into(), f_name: "John 2".into(), ..Default::default() };
        assert_eq!(image_folder_name(&p), "OSmithJrJohn15");
        assert_eq!(unique_file_name(".jpg", &p, "77"), "OSmithJrJohn77.jpg");
        assert_eq!(combine(&["C:\\Images\\", "S", "Smith15"]), "C:\\Images\\S\\Smith15");
        assert_eq!(extension("a.b\\c.JPG"), ".JPG");
        assert_eq!(extension("noext"), "");
        assert_eq!(parse_tooth_range("3-5, 8").unwrap(), "3,4,5,8");
        assert_eq!(parse_tooth_range("a,2").unwrap(), "2,A");
        assert!(parse_tooth_range("33").is_err());
        assert_eq!(group_thousands(1234567), "1,234,567");
    }
}

/// ImageHelper.CalcSizeFit without a canvas: the size of the rectangle holding the image turned by the angle.
pub fn calc_size_fit(w: i32, h: i32, degrees: f32) -> (i32, i32) {
    let (s, c) = (degrees as f64).to_radians().sin_cos();
    let (s, c) = (s as f32, c as f32);
    let (ulx, uly) = (-(w as f32) / 2.0, -(h as f32) / 2.0);
    let (llx, lly) = (-(w as f32) / 2.0, h as f32 / 2.0);
    let rot = |x: f32, y: f32| (x * c - y * s, x * s + y * c);
    let (a, b) = (rot(ulx, uly), rot(llx, lly));
    let wr = (a.0.abs() * 2.0).max(b.0.abs() * 2.0);
    let hr = (a.1.abs() * 2.0).max(b.1.abs() * 2.0);
    (dotnet_round(wr), dotnet_round(hr))
}

fn dotnet_round(v: f32) -> i32 {
    (v as f64).round_ties_even() as i32
}

/// ImageHelper.ApplyDocumentSettingsToImage with all settings, as sheets draw a patient image: the crop area (or the
/// whole turned image) on a transparent picture, the image moved by the crop offset, turned, flipped, then the
/// brightness/contrast function applied to every byte (alpha too, as 24.3 does).
pub fn apply_document_settings(d: &Document, raw: &image::RgbaImage) -> image::RgbaImage {
    let (rw, rh) = (raw.width() as i32, raw.height() as i32);
    let (w, h) = if d.crop_w > 0 && d.crop_h > 0 { (d.crop_w, d.crop_h) } else { calc_size_fit(rw, rh, d.degrees_rotated) };
    let mut out = image::RgbaImage::new(w.max(1) as u32, h.max(1) as u32);
    let (s, c) = (d.degrees_rotated as f64).to_radians().sin_cos();
    let right = (d.degrees_rotated.rem_euclid(90.0)).abs() < 1e-4;
    for y in 0..out.height() {
        for x in 0..out.width() {
            // Device point back through the transforms: the crop centre, the crop offset, the turn, the flip, then
            // the image's corner (24.3's integer halves).
            let px = x as f64 + 0.5 - (w / 2) as f64 + d.crop_x as f64;
            let py = y as f64 + 0.5 - (h / 2) as f64 - d.crop_y as f64;
            let mut sx = px * c + py * s;
            let sy = -px * s + py * c;
            if d.is_flipped {
                sx = -sx;
            }
            let (sx, sy) = (sx + (rw / 2) as f64, sy + (rh / 2) as f64);
            let px_out = if right {
                let (ix, iy) = (sx.floor() as i64, sy.floor() as i64);
                if ix < 0 || iy < 0 || ix >= rw as i64 || iy >= rh as i64 {
                    continue;
                }
                *raw.get_pixel(ix as u32, iy as u32)
            } else {
                // Other angles: bilinear, as GDI+ draws by default.
                let (fx, fy) = (sx - 0.5, sy - 0.5);
                let (x0, y0) = (fx.floor(), fy.floor());
                let (tx, ty) = (fx - x0, fy - y0);
                let mut acc = [0f64; 4];
                for (dx, dy, wgt) in [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)] {
                    let (ix, iy) = (x0 as i64 + dx, y0 as i64 + dy);
                    if ix < 0 || iy < 0 || ix >= rw as i64 || iy >= rh as i64 {
                        continue;
                    }
                    let p = raw.get_pixel(ix as u32, iy as u32);
                    let a = p[3] as f64 * wgt;
                    for k in 0..3 {
                        acc[k] += p[k] as f64 * a;
                    }
                    acc[3] += a;
                }
                if acc[3] <= 0.0 {
                    continue;
                }
                image::Rgba([(acc[0] / acc[3]).round() as u8, (acc[1] / acc[3]).round() as u8, (acc[2] / acc[3]).round() as u8, acc[3].round().min(255.0) as u8])
            };
            out.put_pixel(x, y, px_out);
        }
    }
    if d.windowing_max != 0 && !(d.windowing_max == 255 && d.windowing_min == 0) {
        // As 24.3's x86 build works it out (matched against its output over whole ranges): the byte's value and the
        // two inputs are floats, the difference and quotient at double precision, the result kept as a float, then
        // scaled at double precision and rounded to even.
        let (lo, hi) = ((d.windowing_min as f32 / 255.0) as f64, (d.windowing_max as f32 / 255.0) as f64);
        for p in out.pixels_mut() {
            for k in 0..4 {
                let v = (p[k] as f32 / 255.0) as f64;
                let r: f32 = if v <= lo {
                    0.0
                } else if v >= hi {
                    1.0
                } else {
                    ((v - lo) / (hi - lo)) as f32
                };
                p[k] = (255.0 * r as f64).round_ties_even() as u8;
            }
        }
    }
    out
}
