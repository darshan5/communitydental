//! Manage > Backup: a database export (every table's definition and rows as SQL a MariaDB or MySQL server can load),
//! and optionally a copy of the images folder. 24.3 copies the database server's data folder instead; this program
//! exports through its connection, so it works wherever the server is.
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use std::io::Write;
use std::path::{Path, PathBuf};

/// How a backup went: the file written, tables and rows, and images copied.
#[derive(Clone, Debug, Default)]
pub struct BackupResult {
    pub file: PathBuf,
    pub tables: usize,
    pub rows: u64,
    pub images: u64,
}

impl Session {
    pub fn backup_open(&mut self) -> Result<String> {
        self.require(EnumPermType::Backup)?;
        Ok(self.db.pref("BackupToPath")?.unwrap_or_default())
    }

    /// The export: `folder` gets "<database>_<yyyy-mm-dd_hhmmss>.sql"; `images` also copies the images folder
    /// (Setup's A to Z path) into a folder beside it. `progress` hears each table's name as it goes.
    pub fn backup_run(&mut self, folder: &str, images: bool, progress: &mut dyn FnMut(&str)) -> Result<BackupResult> {
        self.require(EnumPermType::Backup)?;
        let dir = Path::new(folder.trim());
        if folder.trim().is_empty() || !dir.is_dir() {
            return fail("Backup TO path is invalid.");
        }
        let db_name = self.db.rows("SELECT DATABASE()", ())?.first().map(|r| r[0].as_str()).unwrap_or_default();
        let now = self.db.now()?;
        let file = dir.join(format!("{}_{}.sql", db_name, now.format("%Y-%m-%d_%H%M%S")));
        let mut out = std::io::BufWriter::new(std::fs::File::create(&file).map_err(|e| crate::Error(format!("Could not create the backup file: {e}")))?);
        let w = |out: &mut std::io::BufWriter<std::fs::File>, t: &str| -> Result<()> { out.write_all(t.as_bytes()).map_err(|e| crate::Error(format!("Could not write the backup file: {e}"))) };
        w(&mut out, &format!("-- Database export of `{db_name}` taken {}\n", crate::format::date_time(now)))?;
        w(&mut out, "SET NAMES utf8mb4;\nSET FOREIGN_KEY_CHECKS=0;\nSET UNIQUE_CHECKS=0;\nSET SQL_MODE='NO_AUTO_VALUE_ON_ZERO';\n\n")?;
        let tables: Vec<String> = self.db.rows("SHOW FULL TABLES WHERE Table_type = 'BASE TABLE'", ())?.iter().map(|r| r[0].as_str()).collect();
        let mut result = BackupResult { file: file.clone(), tables: tables.len(), ..Default::default() };
        for t in &tables {
            progress(t);
            let create = self.db.rows(&format!("SHOW CREATE TABLE `{t}`"), ())?.first().map(|r| r[1].as_str()).unwrap_or_default();
            w(&mut out, &format!("DROP TABLE IF EXISTS `{t}`;\n{create};\n"))?;
            let cols: Vec<(String, String)> = self.db.rows(&format!("SHOW COLUMNS FROM `{t}`"), ())?.iter().map(|r| (r[0].as_str(), r[1].as_str().to_lowercase())).collect();
            if cols.is_empty() {
                continue;
            }
            // Each row as a VALUES tuple, quoted by the server (QUOTE gives NULL unquoted); binary columns as hex so
            // no byte is lost on the way through text.
            let value = |(c, ty): &(String, String)| {
                if ty.contains("blob") || ty.contains("binary") {
                    format!("IF(`{c}` IS NULL,'NULL',CONCAT('X\\'',HEX(`{c}`),'\\''))")
                } else {
                    format!("QUOTE(`{c}`)")
                }
            };
            let tuple = format!("CONCAT('(',CONCAT_WS(',',{}),')')", cols.iter().map(value).collect::<Vec<_>>().join(","));
            let mut offset: u64 = 0;
            const BATCH: u64 = 2000;
            loop {
                let rows = self.db.rows(&format!("SELECT {tuple} FROM `{t}` ORDER BY 1 LIMIT {BATCH} OFFSET {offset}"), ())?;
                if rows.is_empty() {
                    break;
                }
                // QUOTE leaves carriage returns raw, which the mysql client drops on loading: escape them.
                let values: Vec<String> = rows.iter().map(|r| r[0].as_str().replace('\r', "\\r")).collect();
                w(&mut out, &format!("INSERT INTO `{t}` VALUES\n{};\n", values.join(",\n")))?;
                result.rows += rows.len() as u64;
                offset += BATCH;
                if (rows.len() as u64) < BATCH {
                    break;
                }
            }
            w(&mut out, "\n")?;
        }
        w(&mut out, "SET FOREIGN_KEY_CHECKS=1;\nSET UNIQUE_CHECKS=1;\n")?;
        out.flush().map_err(|e| crate::Error(format!("Could not write the backup file: {e}")))?;
        if images {
            let src = self.db.pref("DocPath")?.unwrap_or_default();
            let src = Path::new(src.trim());
            if src.as_os_str().is_empty() || !src.is_dir() {
                return fail("The images folder (Setup, A to Z folder) can't be found.");
            }
            let dest = dir.join(format!("{}_images_{}", db_name, now.format("%Y-%m-%d_%H%M%S")));
            result.images = copy_dir(src, &dest)?;
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Backup, 0, &format!("Database exported to {}", file.display()), 0)?;
        Ok(result)
    }
}

/// Copies a folder and everything in it; the count of files copied.
fn copy_dir(src: &Path, dest: &Path) -> Result<u64> {
    let err = |e: std::io::Error| crate::Error(format!("Could not copy the images: {e}"));
    std::fs::create_dir_all(dest).map_err(err)?;
    let mut n = 0;
    for entry in std::fs::read_dir(src).map_err(err)? {
        let entry = entry.map_err(err)?;
        let to = dest.join(entry.file_name());
        if entry.file_type().map_err(err)?.is_dir() {
            n += copy_dir(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to).map_err(err)?;
            n += 1;
        }
    }
    Ok(n)
}
