//! Images sent with a message: read from their files for the providers that take them as data.

use std::path::Path;

/// A message's parts in order: its words, and each image where its "[Image #n]" (n counting from 1) stands in them.
/// The token stays in the words, so the agent can call the image by its number; images never named come last.
/// Each image as the agent gets it: at most LARGEST a side (sent()). Any other file ("[Video #n]", "[File #n]", or an
/// image of a type the agent can't see) goes as words, its path in its token, "[File #n: <path>]", for the agent to open.
pub enum Part {
    Text(String),
    Image(String),
}

/// What the agent sees as an image, and what it does once made a JPEG (sent()).
const SEEN: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];
const CONVERTED: &[&str] = &["heic", "heif", "tif", "tiff"];
const VIDEOS: &[&str] = &["mov", "mp4", "m4v", "avi", "mkv", "webm", "3gp"];

fn extension(path: &str) -> String {
    Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase()
}

/// The file as an image the agent sees, or none: it goes as its path.
fn seen(path: &str) -> Option<String> {
    if !SEEN.contains(&extension(path).as_str()) && !CONVERTED.contains(&extension(path).as_str()) {
        return None;
    }
    sent(path).filter(|sent| SEEN.contains(&extension(sent).as_str()))
}

/// A file named by its path in its token's place.
fn named(kind: &str, n: usize, path: &str) -> String {
    format!("[{kind} #{n}: {path}]")
}

pub fn parts(text: &str, images: &[String]) -> Vec<Part> {
    let sent: Vec<Option<String>> = images.iter().map(|path| seen(path)).collect();
    let mut parts = vec![];
    let mut placed = vec![false; images.len()];
    let mut words = String::new();
    let mut rest = text;
    while let Some((start, kind)) = ["[Image #", "[Video #", "[File #"].iter().filter_map(|t| Some((rest.find(t)?, *t))).min() {
        let after = &rest[start + kind.len()..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let number = after[..digits].parse::<usize>().ok().filter(|_| after[digits..].starts_with(']'));
        let end = start + kind.len() + digits + 1;
        match number {
            Some(n) if (1..=images.len()).contains(&n) && !placed[n - 1] => {
                placed[n - 1] = true;
                match &sent[n - 1] {
                    Some(image) => {
                        words.push_str(&rest[..end]);
                        parts.push(Part::Text(std::mem::take(&mut words)));
                        parts.push(Part::Image(image.clone()));
                    }
                    None => {
                        words.push_str(&rest[..start]);
                        words.push_str(&named(&kind[1..kind.len() - 2], n, &images[n - 1]));
                    }
                }
                rest = &rest[end..];
            }
            _ => {
                words.push_str(&rest[..start + kind.len()]);
                rest = &rest[start + kind.len()..];
            }
        }
    }
    words.push_str(rest);
    if !words.trim().is_empty() {
        parts.push(Part::Text(words))
    }
    for (n, (path, image)) in images.iter().zip(sent).enumerate().filter(|(n, _)| !placed[*n]) {
        parts.push(match image {
            Some(image) => Part::Image(image),
            None => Part::Text(named(if VIDEOS.contains(&extension(path).as_str()) { "Video" } else { "File" }, n + 1, path)),
        })
    }
    parts
}

/// The longest side an image goes to the agent at: Claude Code keeps recent messages word for word through compacting,
/// images too, and full-size screenshots fill a fresh context.
const LARGEST: u32 = 1600;

/// The image's file as the agent gets it: a JPEG copy beside it at most LARGEST a side (macOS's sips makes it, once),
/// the user's file kept as it was; the file itself when it's small enough and a type the agent sees, or can't be read
/// as an image. A HEIC or TIFF always gets its copy. None where sips says it isn't a picture (a PDF named .png): its
/// bytes as an image would have the provider refuse the message. Without sips (Linux), the file as it is.
pub fn sent(path: &str) -> Option<String> {
    let copy = format!("{path}.{LARGEST}.jpg");
    if Path::new(&copy).exists() {
        return Some(copy);
    }
    let sips = |args: &[&str]| std::process::Command::new("/usr/bin/sips").args(args).stderr(std::process::Stdio::null()).output();
    let sizes = match sips(&["-g", "format", "-g", "pixelWidth", "-g", "pixelHeight", path]) {
        Ok(sizes) if sizes.status.success() => sizes,
        Ok(_) => return None,
        Err(_) => return Some(path.into()),
    };
    let said = String::from_utf8_lossy(&sizes.stdout);
    let largest = said.split_whitespace().filter_map(|w| w.parse::<u32>().ok()).max().unwrap_or(0);
    if largest == 0 {
        return None;
    }
    // What it is, not what it's called: a JPEG named .png goes as a copy, so its type is right.
    let format = said.lines().find_map(|l| l.trim().strip_prefix("format: ")).unwrap_or_default().to_lowercase();
    let named = match extension(path).as_str() {
        "jpg" => "jpeg".to_string(),
        ext => ext.to_string(),
    };
    if largest <= LARGEST && format.contains(&named) && !CONVERTED.contains(&named.as_str()) {
        return Some(path.into());
    }
    // Never made larger: -Z scales the longest side to it either way.
    match sips(&["-Z", &largest.min(LARGEST).to_string(), "-s", "format", "jpeg", "-s", "formatOptions", "80", path, "--out", &copy]) {
        Ok(done) if done.status.success() => Some(copy),
        _ => None,
    }
}

/// The image's type and its bytes in base64, as Claude's and ACP's messages carry them; none when it can't be read.
pub fn data(path: &str) -> Option<(&'static str, String)> {
    let bytes = std::fs::read(path).ok()?;
    Some((mime(path), base64(&bytes)))
}

pub fn mime(path: &str) -> &'static str {
    match Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "image/png",
    }
}

/// Standard base64, padded.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() { out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char) } else { out.push('=') }
        }
    }
    out
}

/// Standard base64 back to bytes; none when it isn't base64.
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let digits: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(digits.len() * 3 / 4);
    for chunk in digits.chunks(4) {
        if chunk.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= value(*c)? << (18 - 6 * i)
        }
        out.extend_from_slice(&n.to_be_bytes()[1..chunk.len()]);
    }
    Some(out)
}
