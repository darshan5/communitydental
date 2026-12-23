//! Turns a recorded visit into a note with the Wave API (https://wave.co/openapi.json). No patient name, number or date
//! of birth is sent, but the audio itself is patient data.
use crate::{fail, Error, Result};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use ureq::http::Response;
use ureq::{Agent, Body};

const BASE_URL: &str = "https://api.wave.co";
const KEY_VARIABLE: &str = "WAVE_API_KEY";
const INSTRUCTIONS: &str = "Dental visit. Write the summary as a clinical chart note with exactly these sections: \
Subjective, Objective, Assessment, Plan. Use only what was said. Keep tooth numbers, surfaces, materials, \
anesthetic amounts, medications and allergies exactly as spoken. Do not add findings that were not mentioned.";
const UNEXPECTED: &str = "Wave sent an unexpected answer.";

/// Key and recorded_at stay the same across retries, so that Wave answers a repeated request with the same session
/// instead of making (and charging for) a second one.
#[derive(Clone, Debug)]
pub struct Audio {
    pub path: PathBuf,
    pub key: String,
    pub recorded_at: DateTime<Utc>,
}
impl Audio {
    pub fn new(path: PathBuf) -> Audio {
        let recorded_at = std::fs::metadata(&path).and_then(|m| m.modified()).map_or_else(|_| Utc::now(), DateTime::from);
        Audio { path, key: uuid::Uuid::new_v4().to_string(), recorded_at }
    }
}

#[derive(Clone, Debug)]
pub struct Note {
    pub summary: String,
    pub transcript: String,
}

fn api_key() -> Option<String> {
    std::env::var(KEY_VARIABLE).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}
pub fn is_configured() -> bool {
    api_key().is_some()
}

pub fn content_type(path: &Path) -> Option<&'static str> {
    Some(match path.extension()?.to_str()?.to_lowercase().as_str() {
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "m4a" | "mp4" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "webm" => "audio/webm",
        _ => return None,
    })
}

/// Safe to call again with the same audio after a failure: it continues where Wave is.
pub fn create_note(audio: &Audio, progress: impl Fn(&str), cancel: &AtomicBool) -> Result<Note> {
    let Some(kind) = content_type(&audio.path) else { return fail("Wave does not accept this type of audio file.") };
    let Some(key) = api_key() else { return fail(format!("The {KEY_VARIABLE} environment variable is not set on this computer.")) };
    let client = Client { key, api: agent(60), upload: agent(14 * 60) }; // the upload address lasts 15 minutes
    let size = std::fs::metadata(&audio.path).map_err(|e| Error(format!("The recording could not be read: {e}")))?.len();

    progress("Contacting Wave...");
    let extension = audio.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let body = json!({
        // Never the file's real name, which may hold a patient's.
        "upload": { "content_type": kind, "filename": format!("visit.{extension}"), "size_bytes": size },
        "title": "Dental visit",
        "language": "en",
        "notes": INSTRUCTIONS,
        "recorded_at": audio.recorded_at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(),
    });
    let import = client.post("/v1/sessions/import", &body, &audio.key)?;
    let id = import["id"].as_str().filter(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)));
    let Some(id) = id else { return fail(UNEXPECTED) };
    check(cancel)?;
    // No upload address means that an earlier attempt already delivered the file.
    if import["upload"].is_object() {
        progress("Sending the audio to Wave...");
        client.put_audio(&audio.path, size, &import["upload"])?;
    }
    progress("Wave is writing the note...");
    let summary = client.wait_for_summary(id, cancel)?;
    let transcript = client.get(&format!("/v1/sessions/{id}/transcript"))?;
    let note = Note { summary: clean_summary(&summary), transcript: transcript["transcript"].as_str().unwrap_or("").trim().to_string() };
    if note.summary.is_empty() && note.transcript.is_empty() {
        return fail("Wave heard no speech in the recording.");
    }
    Ok(note)
}

fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { fail("Cancelled.") } else { Ok(()) }
}
fn agent(seconds: u64) -> Agent {
    Agent::config_builder().timeout_global(Some(Duration::from_secs(seconds))).http_status_as_error(false).https_only(true).build().into()
}

struct Client {
    key: String,
    api: Agent,
    upload: Agent,
}
impl Client {
    fn post(&self, path: &str, body: &Value, idempotency_key: &str) -> Result<Value> {
        let request = self.api.post(format!("{BASE_URL}{path}")).header("Authorization", format!("Bearer {}", self.key));
        answer(request.header("Idempotency-Key", idempotency_key).send_json(body))
    }
    fn get(&self, path: &str) -> Result<Value> {
        answer(self.api.get(format!("{BASE_URL}{path}")).header("Authorization", format!("Bearer {}", self.key)).call())
    }
    fn put_audio(&self, path: &Path, size: u64, upload: &Value) -> Result<()> {
        let Some(url) = upload["url"].as_str().filter(|u| u.starts_with("https://")) else {
            return fail("Wave sent an unexpected upload address.");
        };
        let file = File::open(path).map_err(|e| Error(format!("The recording could not be read: {e}")))?;
        let mut request = self.upload.put(url); // signed address: the API key is not sent here
        for (name, value) in upload["headers"].as_object().into_iter().flatten() {
            if !name.eq_ignore_ascii_case("content-length") {
                request = request.header(name, value.as_str().map_or_else(|| value.to_string(), String::from));
            }
        }
        let response = request.header("Content-Length", size.to_string()).send(file).map_err(unreachable)?;
        // 412: the file is already there from an earlier attempt.
        if !response.status().is_success() && response.status() != 412 {
            return fail(format!("The audio could not be sent to Wave (error {}).", response.status().as_u16()));
        }
        Ok(())
    }
    fn wait_for_summary(&self, id: &str, cancel: &AtomicBool) -> Result<String> {
        let start = Instant::now();
        let mut failures = 0;
        while start.elapsed() < Duration::from_secs(20 * 60) {
            for _ in 0..40 {
                check(cancel)?;
                std::thread::sleep(Duration::from_millis(100));
            }
            let session = match self.get(&format!("/v1/sessions/{id}")) {
                Ok(x) => x,
                // A short network drop should not lose the visit.
                Err(e) if failures >= 3 => return Err(e),
                Err(_) => {
                    failures += 1;
                    continue;
                }
            };
            failures = 0;
            match session["processing_status"].as_str() {
                Some("completed") => return Ok(session["summary"].as_str().unwrap_or("").to_string()),
                Some("failed") => return fail("Wave could not process the recording."),
                _ => {}
            }
        }
        fail("Wave is taking longer than expected. Try again in a few minutes.")
    }
}

fn unreachable(e: ureq::Error) -> Error {
    Error(match e {
        ureq::Error::Timeout(_) => "Wave did not answer in time. Check the internet connection.".into(),
        _ => "Wave could not be reached. Check the internet connection.".into(),
    })
}
fn answer(result: std::result::Result<Response<Body>, ureq::Error>) -> Result<Value> {
    let mut response = result.map_err(unreachable)?;
    let status = response.status();
    let body = response.body_mut().read_json::<Value>().ok().filter(Value::is_object);
    if !status.is_success() {
        return Err(Error(describe(status.as_u16(), body.as_ref().and_then(|b| b["error"]["code"].as_str()))));
    }
    body.ok_or_else(|| Error(UNEXPECTED.into()))
}
fn describe(status: u16, code: Option<&str>) -> String {
    match (code, status) {
        (Some("subscription_required"), _) => "The Wave plan's minutes for this month are used up.".into(),
        (Some("import_restricted"), _) => "Wave has restricted this account from importing recordings.".into(),
        (Some("import_rate_limited"), _) => "Wave's upload limit for this hour or day is reached. Try again later.".into(),
        (Some("unsupported_media_type"), _) => "Wave does not accept this type of audio file.".into(),
        (_, 401) => format!("Wave did not accept the API key in {KEY_VARIABLE}."),
        (_, 403) => "The Wave API key lacks a permission. It needs sessions:import, sessions:read and transcripts:read.".into(),
        (Some(c), _) => format!("Wave reported an error ({status}, {c})."),
        _ => format!("Wave reported an error ({status})."),
    }
}

/// Chart notes are plain text: drops Markdown headings and bold marks, keeps the "- " bullets. A heading needs a space
/// after its marks, so that a tooth number ("#30") at the start of a line survives.
fn clean_summary(markdown: &str) -> String {
    let text = markdown.replace("\r\n", "\n").replace("**", "");
    let text = regex::Regex::new(r"(?m)^[ \t]*#{1,6}[ \t]+").unwrap().replace_all(&text, "").into_owned();
    regex::Regex::new(r"\n{3,}").unwrap().replace_all(&text, "\n\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summary() {
        assert_eq!(clean_summary("## Objective\r\n\r\n\r\n#30 has a **crown**\n- ok\n"), "Objective\n\n#30 has a crown\n- ok");
    }
    #[test]
    fn errors() {
        assert!(describe(402, Some("subscription_required")).contains("minutes"));
        assert!(describe(401, None).contains(KEY_VARIABLE));
        assert_eq!(describe(500, None), "Wave reported an error (500).");
    }
}
