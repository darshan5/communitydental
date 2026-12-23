//! FreeDentalConfig.xml, the file that says where the database is.
use crate::{Error, Result};
use cd_db::Settings;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, PartialEq)]
pub struct Config {
    pub settings: Settings,
    /// The password is there but encrypted by a closed library, so it has to be typed.
    pub has_encrypted_password: bool,
}

pub fn default_path() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|x| x.parent().map(|d| d.join("FreeDentalConfig.xml")));
    let installed = std::fs::read_dir(r"C:\Program Files (x86)").into_iter().flatten().flatten().map(|d| d.path().join("FreeDentalConfig.xml"));
    beside.into_iter().chain(installed).find(|x| x.exists())
}

pub fn read(path: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(path).map_err(|e| Error(format!("{} could not be read: {e}", path.display())))?;
    parse(&text)
}

pub fn parse(text: &str) -> Result<Config> {
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{FEFF}')).map_err(|e| Error(format!("The settings file is damaged: {e}")))?;
    let Some(node) = doc.descendants().find(|n| n.has_tag_name("DatabaseConnection")) else {
        return crate::fail("The settings file has no direct database connection.");
    };
    let get = |name: &str| node.children().find(|n| n.has_tag_name(name)).and_then(|n| n.text()).unwrap_or("").to_string();
    let password = get("Password");
    Ok(Config {
        has_encrypted_password: password.is_empty() && !get("MySQLPassHash").is_empty(),
        settings: Settings { server: get("ComputerName"), database: get("Database"), user: get("User"), password },
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_connection() {
        let c = super::parse("\u{FEFF}<?xml version=\"1.0\"?><ConnectionSettings><DatabaseConnection><ComputerName>srv:3307</ComputerName><Database>od</Database><User>root</User><Password></Password><MySQLPassHash>abc</MySQLPassHash></DatabaseConnection></ConnectionSettings>").unwrap();
        assert_eq!((c.settings.server.as_str(), c.settings.database.as_str(), c.has_encrypted_password), ("srv:3307", "od", true));
        assert!(super::parse("<ConnectionSettings/>").is_err());
    }
}
