//! Files attached to a session: CSV, Excel, Word, PDF, JSON, SQL, Python and
//! other text, turned into something a model can read.
//!
//! Parsing is pure Rust. The one exception is a PDF's text layer, which the
//! app gets from `pdftotext` and stores in `text` (Claude reads PDFs
//! natively and doesn't need it).

use crate::retrieve::{self, Query};
use base64::Engine as _;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::Arc;

/// Largest file Omarchly reads.
pub const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;
/// Claude's limit for one image.
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
/// PDFs above this are sent as text only (the request limit is 32 MB).
/// That's all of a request's PDFs together.
const MAX_NATIVE_PDF_BYTES: usize = 22 * 1024 * 1024;
/// A longer PDF is sent as the text that matters: every page sent as it is
/// costs as much as an image, and Claude takes 100 in its smaller windows.
const MAX_NATIVE_PDF_PAGES: usize = 100;
/// The least room a file gets, however many there are.
const MIN_SHARE: usize = 2_000;
/// Tables longer than this also get a preview (header, sample, statistics)
/// for when the whole table doesn't fit.
const PREVIEW_OVER_CHARS: usize = 40_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Table,
    Pdf,
    Image,
}

#[derive(Debug, Clone)]
pub struct Attachment {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub kind: Kind,
    /// The original file's type, such as `text/csv` or `application/pdf`.
    pub media_type: String,
    pub size: u64,
    /// The whole readable content: the file itself, sheets as CSV, a Word
    /// document's text, or a PDF's text layer (filled in by the app).
    pub text: Arc<str>,
    /// A PDF's pages, when its text could be read.
    pub pages: Option<usize>,
    /// Header, sample rows and per-column statistics, for big tables.
    pub preview: Option<Arc<str>>,
    /// The original bytes as base64, for PDFs and images.
    pub base64: Option<Arc<str>>,
    /// One line for the chip, such as "CSV · 1,204 rows × 7 columns".
    pub summary: String,
    /// The Claude Files API id once uploaded for code execution.
    pub file_id: Option<String>,
    /// Whether code execution can work on the original file.
    pub analyzable: bool,
}

fn ext_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// A readable name for a text file's language.
fn text_label(ext: &str) -> &'static str {
    match ext {
        "json" | "jsonl" | "ndjson" | "ipynb" => "JSON",
        "sql" => "SQL",
        "py" => "Python",
        "md" | "markdown" => "Markdown",
        "rs" => "Rust",
        "js" | "mjs" | "cjs" | "jsx" => "JavaScript",
        "ts" | "tsx" => "TypeScript",
        "go" => "Go",
        "java" => "Java",
        "c" | "h" => "C",
        "cpp" | "cc" | "hpp" => "C++",
        "cs" => "C#",
        "rb" => "Ruby",
        "php" => "PHP",
        "sh" | "bash" | "zsh" => "Shell",
        "html" | "htm" => "HTML",
        "xml" => "XML",
        "yaml" | "yml" => "YAML",
        "toml" => "TOML",
        "log" => "Log",
        _ => "Text",
    }
}

fn media_type_for(ext: &str) -> &'static str {
    match ext {
        "csv" => "text/csv",
        "tsv" => "text/tab-separated-values",
        "json" | "ipynb" => "application/json",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "xlsx" | "xlsm" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "xls" => "application/vnd.ms-excel",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        _ => "text/plain",
    }
}

pub fn human_bytes(n: u64) -> String {
    match n {
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1u64 << 20) as f64),
        n if n >= 1 << 10 => format!("{} KB", n / 1024),
        n => format!("{n} B"),
    }
}

/// 1234567 → "1,234,567".
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn decode_text(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes);
    let s = s.strip_prefix('\u{feff}').unwrap_or(&s);
    s.replace("\r\n", "\n")
}

fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|&b| b == 0)
}

/// Reads a file's bytes into an attachment.
pub fn parse(id: u64, path: &str, name: &str, bytes: &[u8]) -> Result<Attachment, String> {
    let ext = ext_of(name);
    let size = bytes.len() as u64;
    let mut a = Attachment {
        id,
        name: name.to_string(),
        path: path.to_string(),
        kind: Kind::Text,
        media_type: media_type_for(&ext).to_string(),
        size,
        text: Arc::from(""),
        pages: None,
        preview: None,
        base64: None,
        summary: String::new(),
        file_id: None,
        analyzable: false,
    };
    let b64 = |b: &[u8]| Arc::<str>::from(base64::engine::general_purpose::STANDARD.encode(b));
    match ext.as_str() {
        "csv" | "tsv" => {
            let text = decode_text(bytes);
            let rows = read_delimited(&text, if ext == "tsv" { b'\t' } else { b',' });
            let label = if ext == "tsv" { "TSV" } else { "CSV" };
            a.kind = Kind::Table;
            a.analyzable = true;
            a.summary = format!("{label} · {}", table_shape(&rows));
            if text.len() > PREVIEW_OVER_CHARS {
                a.preview = Some(Arc::from(table_preview(None, &rows)));
            }
            a.text = Arc::from(text);
        }
        "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => {
            let sheets = read_workbook(bytes)?;
            let total_rows: usize = sheets.iter().map(|(_, r)| r.len().saturating_sub(1)).sum();
            let mut text = String::new();
            let mut preview = String::new();
            for (sheet, rows) in &sheets {
                if sheets.len() > 1 || !text.is_empty() {
                    text.push_str(&format!("### Sheet: {sheet} ({})\n", table_shape(rows)));
                }
                text.push_str(&to_csv(rows));
                text.push('\n');
                preview.push_str(&table_preview(Some(sheet), rows));
                preview.push('\n');
            }
            a.kind = Kind::Table;
            a.analyzable = ext != "xlsb";
            a.summary = match sheets.len() {
                1 => format!("Excel · {}", table_shape(&sheets[0].1)),
                n => format!("Excel · {n} sheets · {} rows", thousands(total_rows)),
            };
            if text.len() > PREVIEW_OVER_CHARS {
                a.preview = Some(Arc::from(preview));
            }
            a.text = Arc::from(text);
        }
        "docx" => {
            let text = read_docx(bytes)?;
            a.summary = format!("Word · {} words", thousands(text.split_whitespace().count()));
            a.text = Arc::from(text);
        }
        "pdf" => {
            a.kind = Kind::Pdf;
            a.summary = format!("PDF · {}", human_bytes(size));
            if bytes.len() <= MAX_NATIVE_PDF_BYTES {
                a.base64 = Some(b64(bytes));
            }
        }
        "png" | "jpg" | "jpeg" | "webp" | "gif" => {
            if bytes.len() > MAX_IMAGE_BYTES {
                return Err(format!("{name} is {}; images must be under 5 MB.", human_bytes(size)));
            }
            a.kind = Kind::Image;
            a.summary = format!("Image · {}", human_bytes(size));
            a.base64 = Some(b64(bytes));
        }
        "doc" | "ppt" | "pptx" | "odt" | "rtf" | "zip" | "gz" | "tar" | "7z" | "exe" | "so" | "mp3" | "mp4" | "wav" => {
            return Err(format!("Omarchly can't read .{ext} files yet. Save it as PDF, DOCX or text."));
        }
        _ => {
            if looks_binary(bytes) {
                return Err(format!("{name} isn't a text file Omarchly can read."));
            }
            let text = decode_text(bytes);
            a.analyzable = matches!(ext.as_str(), "json" | "jsonl" | "ndjson" | "xml" | "sql");
            a.summary = format!("{} · {} lines", text_label(&ext), thousands(text.lines().count()));
            a.text = Arc::from(text);
        }
    }
    Ok(a)
}

/// A PDF's text with its page numbers, so an answer can say where it's
/// from. `pdftotext` ends each page with a form feed.
pub fn number_pages(text: &str) -> String {
    let pages: Vec<&str> = text.split_terminator('\u{c}').collect();
    if pages.len() < 2 || pages.iter().all(|p| p.trim().is_empty()) {
        return text.replace('\u{c}', "\n");
    }
    pages.iter().enumerate().map(|(i, p)| format!("[Page {}]\n{}\n\n", i + 1, p.trim_end())).collect()
}

fn read_delimited(text: &str, delimiter: u8) -> Vec<Vec<String>> {
    csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes())
        .records()
        .filter_map(Result::ok)
        .map(|r| r.iter().map(str::to_string).collect())
        .collect()
}

fn to_csv(rows: &[Vec<String>]) -> String {
    let mut w = csv::WriterBuilder::new().flexible(true).from_writer(Vec::new());
    for r in rows {
        let _ = w.write_record(r);
    }
    String::from_utf8(w.into_inner().unwrap_or_default()).unwrap_or_default()
}

fn table_shape(rows: &[Vec<String>]) -> String {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    format!("{} rows × {} columns", thousands(rows.len().saturating_sub(1)), cols)
}

fn cell_text(d: &calamine::Data) -> String {
    use calamine::Data;
    match d {
        Data::DateTime(dt) => {
            let (y, mo, da, h, mi, s, _) = dt.to_ymd_hms_milli();
            if dt.is_duration() {
                format!("{:02}:{mi:02}:{s:02}", dt.as_f64() * 24.0)
            } else if (h, mi, s) == (0, 0, 0) {
                format!("{y:04}-{mo:02}-{da:02}")
            } else if y <= 1900 && dt.as_f64() < 1.0 {
                format!("{h:02}:{mi:02}:{s:02}")
            } else {
                format!("{y:04}-{mo:02}-{da:02} {h:02}:{mi:02}:{s:02}")
            }
        }
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        other => other.to_string(),
    }
}

type Sheet = (String, Vec<Vec<String>>);

fn read_workbook(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    use calamine::Reader;
    let mut wb = calamine::open_workbook_auto_from_rs(Cursor::new(bytes.to_vec())).map_err(|e| format!("Couldn't open the spreadsheet: {e}"))?;
    let mut out = Vec::new();
    for name in wb.sheet_names() {
        let range = match wb.worksheet_range(&name) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let mut rows: Vec<Vec<String>> = range.rows().map(|r| r.iter().map(cell_text).collect()).collect();
        // Drop trailing empty columns and rows.
        for r in rows.iter_mut() {
            while r.last().map(|c| c.is_empty()).unwrap_or(false) {
                r.pop();
            }
        }
        while rows.last().map(|r| r.is_empty()).unwrap_or(false) {
            rows.pop();
        }
        if !rows.is_empty() {
            out.push((name, rows));
        }
    }
    if out.is_empty() {
        return Err("The spreadsheet has no data.".into());
    }
    Ok(out)
}

/// The text of a Word document: paragraphs, tabs, line breaks, and table
/// cells separated by " | ".
fn read_docx(bytes: &[u8]) -> Result<String, String> {
    use quick_xml::events::Event;
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Not a valid .docx file: {e}"))?;
    let mut xml = Vec::new();
    zip.by_name("word/document.xml")
        .map_err(|_| "Not a valid .docx file (no word/document.xml).".to_string())?
        .read_to_end(&mut xml)
        .map_err(|e| e.to_string())?;
    let mut reader = quick_xml::Reader::from_reader(xml.as_slice());
    let mut buf = Vec::new();
    let mut out = String::new();
    let mut in_text = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => in_text = e.name().as_ref() == "w:t",
            Ok(Event::Empty(e)) => match e.name().as_ref() {
                "w:tab" => out.push('\t'),
                "w:br" | "w:cr" => out.push('\n'),
                _ => {}
            },
            Ok(Event::End(e)) => match e.name().as_ref() {
                "w:t" => in_text = false,
                "w:p" => out.push('\n'),
                "w:tc" => out.push_str(" | "),
                "w:tr" => out.push('\n'),
                _ => {}
            },
            Ok(Event::Text(t)) if in_text => out.push_str(&t),
            Ok(Event::GeneralRef(r)) if in_text => {
                if let Ok(Some(c)) = r.resolve_char_ref() {
                    out.push(c);
                } else {
                    out.push_str(match &*r {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        _ => "",
                    });
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("Couldn't read the Word document: {e}")),
            _ => {}
        }
        buf.clear();
    }
    // Paragraph breaks inside table rows leave "\n | "; tidy them.
    let text = out.replace("\n | ", " | ");
    let mut tidy = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        tidy.push_str(line);
        tidy.push('\n');
    }
    Ok(tidy.trim().to_string())
}

fn parse_number(s: &str) -> Option<f64> {
    let t = s.trim().trim_start_matches(['$', '€', '£', '₹']).trim_end_matches('%').replace(',', "");
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else if v.abs() >= 1000.0 {
        format!("{v:.2}")
    } else {
        format!("{v:.4}").trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Statistics for each column, one line each.
pub fn column_stats(rows: &[Vec<String>]) -> String {
    let Some((header, data)) = rows.split_first() else { return String::new() };
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = String::new();
    for i in 0..cols {
        let name = header.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or(format!("column {}", i + 1));
        let values: Vec<&str> = data.iter().map(|r| r.get(i).map(|s| s.trim()).unwrap_or("")).collect();
        let present: Vec<&str> = values.iter().copied().filter(|v| !v.is_empty()).collect();
        let missing = values.len() - present.len();
        let nums: Vec<f64> = present.iter().filter_map(|v| parse_number(v)).collect();
        let line = if !present.is_empty() && nums.len() * 10 >= present.len() * 9 {
            let min = nums.iter().cloned().fold(f64::INFINITY, f64::min);
            let max = nums.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let sum: f64 = nums.iter().sum();
            format!(
                "- {name}: numeric, min {}, max {}, mean {}, sum {}",
                fmt_num(min),
                fmt_num(max),
                fmt_num(sum / nums.len() as f64),
                fmt_num(sum)
            )
        } else {
            let mut counts: HashMap<&str, usize> = HashMap::new();
            for v in &present {
                if counts.len() < 100_000 || counts.contains_key(v) {
                    *counts.entry(v).or_default() += 1;
                }
            }
            let mut top: Vec<(&str, usize)> = counts.iter().map(|(k, v)| (*k, *v)).collect();
            top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
            let shown: Vec<String> = top.iter().take(3).map(|(k, c)| format!("\"{}\" ×{c}", k.chars().take(40).collect::<String>())).collect();
            format!("- {name}: text, {} distinct; most common {}", thousands(counts.len()), shown.join(", "))
        };
        out.push_str(&line);
        if missing > 0 {
            out.push_str(&format!(" ({} empty)", thousands(missing)));
        }
        out.push('\n');
    }
    out
}

/// Header, the first and last rows, and column statistics.
pub fn table_preview(sheet: Option<&str>, rows: &[Vec<String>]) -> String {
    const HEAD: usize = 40;
    const TAIL: usize = 5;
    let mut out = String::new();
    if let Some(s) = sheet {
        out.push_str(&format!("### Sheet: {s} ({})\n", table_shape(rows)));
    } else {
        out.push_str(&format!("Shape: {}\n", table_shape(rows)));
    }
    out.push_str("Column statistics (computed over every row):\n");
    out.push_str(&column_stats(rows));
    let data_rows = rows.len().saturating_sub(1);
    if data_rows > HEAD + TAIL {
        out.push_str(&format!("First {HEAD} rows:\n"));
        out.push_str(&to_csv(&rows[..=HEAD]));
        out.push_str(&format!("… {} rows not shown …\nLast {TAIL} rows:\n", thousands(data_rows - HEAD - TAIL)));
        out.push_str(&to_csv(&rows[rows.len() - TAIL..]));
    } else {
        out.push_str("Rows:\n");
        out.push_str(&to_csv(rows));
    }
    out
}

/// What goes into a request for the attached files.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text { title: String, body: String },
    Pdf { title: String, base64: Arc<str> },
    Image { title: String, media_type: String, base64: Arc<str> },
    /// A file uploaded for Claude's code execution.
    Upload { title: String, file_id: String },
}

#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    /// The model reads PDFs itself (Claude).
    pub native_pdf: bool,
    /// The model accepts images.
    pub vision: bool,
    /// Code execution is on: send uploaded files to the container.
    pub code_execution: bool,
    /// Characters of text all attachments together may use.
    pub budget: usize,
}

/// Turns attachments into request parts within a character budget. Each
/// file gets its whole text when it fits. Otherwise a big table falls back
/// to its preview and the rows that match, and other text to the passages
/// that matter for the query, with a note saying so.
pub fn render(atts: &[Attachment], opts: RenderOptions, query: &Query) -> Vec<Part> {
    // Which PDFs the model reads itself, while there's room in the request.
    let mut pdf_room = MAX_NATIVE_PDF_BYTES * 4 / 3;
    let native: Vec<bool> = atts
        .iter()
        .map(|a| {
            let size = a.base64.as_ref().map(|b| b.len());
            let long = a.pages.unwrap_or(0) > MAX_NATIVE_PDF_PAGES;
            let readable = !a.text.trim().is_empty();
            let ok = a.kind == Kind::Pdf && opts.native_pdf && size.is_some_and(|s| s <= pdf_room) && !(long && readable);
            if ok {
                pdf_room -= size.unwrap_or(0);
            }
            ok
        })
        .collect();
    let lengths: Vec<usize> = atts.iter().zip(&native).map(|(a, native)| if *native { 0 } else { a.text.len() }).collect();
    let shares = retrieve::shares(&lengths, opts.budget);

    let mut parts = Vec::new();
    for ((a, native), share) in atts.iter().zip(native).zip(shares) {
        let title = format!("{} ({})", a.name, a.summary);
        if opts.code_execution && a.analyzable {
            if let Some(id) = &a.file_id {
                parts.push(Part::Upload { title: title.clone(), file_id: id.clone() });
            }
        }
        let body = match (a.kind, &a.base64) {
            (Kind::Image, Some(b)) if opts.vision => {
                parts.push(Part::Image { title, media_type: a.media_type.clone(), base64: b.clone() });
                continue;
            }
            (Kind::Image, _) => "[An image the current model can't see. Switch to a model with vision to use it.]".into(),
            (Kind::Pdf, Some(b)) if native => {
                parts.push(Part::Pdf { title, base64: b.clone() });
                continue;
            }
            (Kind::Pdf, _) if a.text.trim().is_empty() => {
                "[This PDF has no text layer Omarchly could read (install poppler for pdftotext, or use Claude, which reads PDFs directly).]".into()
            }
            _ => text_within(a, share.max(MIN_SHARE), opts.code_execution && a.file_id.is_some(), query),
        };
        parts.push(Part::Text { title, body });
    }
    parts
}

/// A file's text in about this many characters.
fn text_within(a: &Attachment, room: usize, uploaded: bool, query: &Query) -> String {
    if a.text.len() <= room {
        return a.text.to_string();
    }
    let whole = "The whole file is in the code execution container";
    if let Some(p) = a.preview.as_deref().filter(|p| p.len() <= room.max(4_000)) {
        let how = if uploaded {
            format!("{whole}; analyze it there for exact answers.")
        } else {
            "Too large to include whole; this is a preview with statistics computed over every row.".into()
        };
        let rows = retrieve::rows(&a.text, query, room.saturating_sub(p.len()));
        let matching = if rows.is_empty() { String::new() } else { format!("\n\nRows that match the question (there may be more):\n{rows}") };
        return format!("[{how}]\n{p}{matching}");
    }
    let found = retrieve::excerpts(&a.text, query, room);
    if uploaded {
        format!("[{whole}.]\n{found}")
    } else {
        found
    }
}

/// The note that introduces the files in a request.
pub fn intro(atts: &[Attachment], code_execution: bool) -> String {
    let names: Vec<String> = atts.iter().map(|a| format!("{} ({})", a.name, a.summary)).collect();
    let mut s = format!(
        "The user attached these files to this session: {}. Use them whenever they are relevant to a request.",
        names.join("; ")
    );
    if code_execution && atts.iter().any(|a| a.file_id.is_some()) {
        s.push_str(
            " Data files are also uploaded to your code execution container: for counts, sums, \
             filters, trends or anything that needs every row, load the whole file with Python and compute the answer \
             rather than estimating from the preview.",
        );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn csv_summary_preview_and_stats() {
        let mut csv = String::from("city,sales,region\n");
        for i in 0..2000 {
            csv.push_str(&format!("City {i},{},{}\n", i * 10, if i % 3 == 0 { "North" } else { "South" }));
        }
        let a = parse(1, "/tmp/s.csv", "s.csv", csv.as_bytes()).unwrap();
        assert_eq!(a.kind, Kind::Table);
        assert_eq!(a.summary, "CSV · 2,000 rows × 3 columns");
        let p = a.preview.as_deref().unwrap();
        assert!(p.contains("- sales: numeric, min 0, max 19990, mean 9995, sum 19990000"), "{p}");
        assert!(p.contains("- region: text, 2 distinct; most common \"South\" ×1333, \"North\" ×667"), "{p}");
        assert!(p.contains("… 1,955 rows not shown …"));
    }

    #[test]
    fn render_respects_budget() {
        let mut csv = String::from("a,b\n");
        for i in 0..5000 {
            csv.push_str(&format!("{i},{}\n", i * 2));
        }
        let a = parse(1, "x", "big.csv", csv.as_bytes()).unwrap();
        let t = parse(2, "y", "q.sql", b"SELECT * FROM t;").unwrap();
        assert_eq!(t.summary, "SQL · 1 lines");
        let parts = render(&[a.clone(), t], RenderOptions { native_pdf: true, vision: true, code_execution: false, budget: 10_000 }, &Query::default());
        match &parts[0] {
            Part::Text { body, .. } => assert!(body.starts_with("[Too large to include whole")),
            p => panic!("{p:?}"),
        }
        match &parts[1] {
            Part::Text { body, .. } => assert_eq!(body, "SELECT * FROM t;"),
            p => panic!("{p:?}"),
        }
        // With code execution and an uploaded file, the upload comes first.
        let mut up = a;
        up.file_id = Some("file_1".into());
        let parts = render(&[up], RenderOptions { native_pdf: true, vision: true, code_execution: true, budget: 10_000 }, &Query::default());
        assert_eq!(parts[0], Part::Upload { title: "big.csv (CSV · 5,000 rows × 2 columns)".into(), file_id: "file_1".into() });
        match &parts[1] {
            Part::Text { body, .. } => assert!(body.contains("code execution container")),
            p => panic!("{p:?}"),
        }
    }

    #[test]
    fn pdf_pages_are_numbered() {
        assert_eq!(number_pages("one\n\u{c}two\n\u{c}"), "[Page 1]\none\n\n[Page 2]\ntwo\n\n");
        assert_eq!(number_pages("only\u{c}"), "only\n");
        // A scan has pages and no text: it must still look empty.
        assert!(number_pages("\u{c}\u{c}").trim().is_empty());
    }

    #[test]
    fn files_too_big_for_the_budget_give_what_matters() {
        let filler = |n: usize| "Nothing much happens on this line of the text.\n".repeat(n);
        let doc = format!("{}The launch date is 14 May.\n{}", filler(2_000), filler(2_000));
        let big = parse(1, "a", "plan.txt", doc.as_bytes()).unwrap();
        let other = parse(2, "b", "log.txt", filler(4_000).as_bytes()).unwrap();
        let small = parse(3, "c", "note.md", b"Short note.").unwrap();
        let mut csv = String::from("order,customer\n");
        for i in 0..5_000 {
            csv.push_str(&format!("{i},Customer number {i} of many\n"));
        }
        csv.push_str("99999,Zebra Ltd\n");
        let table = parse(4, "d", "orders.csv", csv.as_bytes()).unwrap();
        let opts = RenderOptions { native_pdf: false, vision: false, code_execution: false, budget: 30_000 };
        let parts = render(&[big, other, small, table], opts, &Query::new("When is the launch for Zebra?", ""));
        let body = |i: usize| match &parts[i] {
            Part::Text { body, .. } => body.as_str(),
            p => panic!("{p:?}"),
        };
        assert!(body(0).contains("The launch date is 14 May."));
        assert_eq!(body(2), "Short note.");
        assert!(body(3).contains("computed over every row") && body(3).contains("99999,Zebra Ltd"));
        assert!((0..4).map(|i| body(i).len()).sum::<usize>() < 33_000);
    }

    #[test]
    fn long_pdfs_are_searched_and_big_ones_share_a_request() {
        let opts = RenderOptions { native_pdf: true, vision: true, code_execution: false, budget: 5_000 };
        let mut long = parse(1, "p", "book.pdf", b"%PDF-1.7 fake").unwrap();
        long.pages = Some(400);
        // Scanned: there's only the PDF itself.
        assert!(matches!(render(&[long.clone()], opts, &Query::default())[0], Part::Pdf { .. }));
        long.text = Arc::from(format!("{}The answer is 42.{}", "word ".repeat(9_000), " word".repeat(9_000)));
        match &render(&[long], opts, &Query::new("the answer", ""))[0] {
            Part::Text { body, .. } => assert!(body.contains("The answer is 42.")),
            p => panic!("{p:?}"),
        }
        let mut heavy = parse(2, "p", "scan.pdf", b"%PDF-1.7 fake").unwrap();
        heavy.base64 = Some(Arc::from("A".repeat(20 << 20)));
        let second = Attachment { text: Arc::from("its text"), ..heavy.clone() };
        let parts = render(&[heavy, second], opts, &Query::default());
        assert!(matches!(parts[0], Part::Pdf { .. }));
        assert!(matches!(&parts[1], Part::Text { body, .. } if body == "its text"));
    }

    #[test]
    fn pdf_and_images_depend_on_model() {
        let pdf = parse(1, "p", "r.pdf", b"%PDF-1.7 fake").unwrap();
        assert_eq!(pdf.kind, Kind::Pdf);
        let img = parse(2, "i", "a.png", b"\x89PNG fake").unwrap();
        let claude = render(&[pdf.clone(), img.clone()], RenderOptions { native_pdf: true, vision: true, code_execution: false, budget: 1000 }, &Query::default());
        assert!(matches!(claude[0], Part::Pdf { .. }));
        assert!(matches!(claude[1], Part::Image { .. }));
        let local = render(&[pdf, img], RenderOptions { native_pdf: false, vision: false, code_execution: false, budget: 1000 }, &Query::default());
        match (&local[0], &local[1]) {
            (Part::Text { body: a, .. }, Part::Text { body: b, .. }) => {
                assert!(a.contains("no text layer"));
                assert!(b.contains("can't see"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn reads_docx_text_and_tables() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(
                br#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body>
<w:p><w:r><w:t>Q4 plan &amp; budget</w:t></w:r></w:p>
<w:p><w:r><w:t xml:space="preserve">Owner: </w:t></w:r><w:r><w:t>Dana</w:t><w:tab/><w:t>&#8364;5k</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Item</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Cost</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
</w:body></w:document>"#,
            )
            .unwrap();
            z.finish().unwrap();
        }
        let a = parse(1, "d", "plan.docx", buf.get_ref()).unwrap();
        assert_eq!(&*a.text, "Q4 plan & budget\nOwner: Dana\t€5k\nItem | Cost |");
        assert_eq!(a.summary, "Word · 11 words");
    }

    #[test]
    fn reads_every_excel_sheet() {
        let mut buf = Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        let sheet = |rows: &str| format!(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#);
        for (name, xml) in [
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.to_string(),
            ),
            (
                "xl/workbook.xml",
                r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sales" sheetId="1" r:id="rId1"/><sheet name="Notes" sheetId="2" r:id="rId2"/></sheets></workbook>"#.to_string(),
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#.to_string(),
            ),
            (
                "xl/worksheets/sheet1.xml",
                sheet(r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Q&amp;A</t></is></c><c r="B1"><v>12</v></c></row><row r="2"><c r="B2"><v>2.5</v></c></row>"#),
            ),
            ("xl/worksheets/sheet2.xml", sheet(r#"<row r="1"><c r="A1" t="b"><v>1</v></c></row>"#)),
        ] {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(xml.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        let sheets = read_workbook(buf.get_ref()).unwrap();
        let row = |cells: &[&str]| cells.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        assert_eq!(sheets, vec![("Sales".into(), vec![row(&["Q&A", "12"]), row(&["", "2.5"])]), ("Notes".into(), vec![row(&["true"])])]);
    }

    #[test]
    fn rejects_unreadable_files() {
        assert!(parse(1, "x", "a.pptx", b"PK").unwrap_err().contains(".pptx"));
        assert!(parse(1, "x", "blob.bin", b"\0\0\0").is_err());
        let t = parse(1, "x", "notes", b"plain words\nline 2").unwrap();
        assert_eq!(t.summary, "Text · 2 lines");
        assert_eq!(thousands(1234567), "1,234,567");
    }
}
