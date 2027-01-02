//! Reading attached files from disk.

use omarchly_core::attach::{self, Attachment, Kind, MAX_FILE_BYTES};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub async fn load(id: u64, path: &Path) -> Result<Attachment, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
    let meta = tokio::fs::metadata(path).await.map_err(|e| format!("Can't open {name}: {e}"))?;
    if meta.is_dir() {
        return Err(format!("{name} is a folder. Attach the files inside it."));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("{name} is {}; the limit is 50 MB.", attach::human_bytes(meta.len())));
    }
    let bytes = tokio::fs::read(path).await.map_err(|e| format!("Can't read {name}: {e}"))?;
    let path_str = path.display().to_string();
    let name2 = name.clone();
    let mut a = tokio::task::spawn_blocking(move || attach::parse(id, &path_str, &name2, &bytes))
        .await
        .map_err(|e| format!("Reading {name} failed: {e}"))??;
    if a.kind == Kind::Pdf {
        // Text for models that can't read PDFs themselves. Claude doesn't need it.
        if let Some(text) = pdftotext(path).await {
            let pages = text.matches('\u{c}').count().max(1);
            a.pages = Some(pages);
            a.summary = format!("PDF · {pages} pages · {}", attach::human_bytes(a.size));
            a.text = Arc::from(attach::number_pages(&text));
        }
    }
    Ok(a)
}

async fn pdftotext(path: &Path) -> Option<String> {
    let out = tokio::time::timeout(
        Duration::from_secs(60),
        tokio::process::Command::new("pdftotext").arg("-layout").arg("-enc").arg("UTF-8").arg(path).arg("-").output(),
    )
    .await
    .ok()?
    .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}
