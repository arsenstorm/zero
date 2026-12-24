//! What a device asks of this Mac that zerod answers itself, so it's answered with Zero.app closed: a file sent up
//! (an image whole, a video in parts), a message's image or video sent down in parts or as a small JPEG, the Mac's
//! name and folders; and what only the app knows (appState), kept for when it's closed.
//! The parts are the apps' own (ZerodLink.Upload and Download): any order, one sent again the same bytes again.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::images::{base64, unbase64};
use crate::server::Zerod;

/// A part: four Noise pieces' worth of base64 (ZerodLink.Upload.part).
pub const PART: usize = 4 * 47 * 1024;
/// Where a part may go in its file.
const LARGEST: u64 = 4 << 30;
/// What a device may keep here, its finished uploads and its unfinished parts (one video at its largest), and the
/// unfinished parts of all devices together.
const QUOTA: u64 = LARGEST;
const TOTAL: u64 = 4 * LARGEST;
/// Parts untouched this long are an upload given up: swept as the next part comes.
const GIVEN_UP: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// The answer to `op` from the device `key`, or none for one the app still answers.
pub async fn answer(zerod: &Zerod, key: &str, op: &str, request: &Value) -> Option<Result<Value, String>> {
    let zero = zero(zerod);
    let device = crate::federation::short_of(&unbase64(key).unwrap_or_default());
    Some(match op {
        "upload" => upload(&zero, &device, request),
        "uploadPart" => upload_part(&zero, &device, request),
        "uploadDone" => upload_done(&zero, &device, request),
        "downloadPart" => download_part(&roots(zerod), request),
        "image" => image(zerod, &roots(zerod), request).await,
        "name" => Ok(json!(crate::tunnel::mac_name())),
        "home" => Ok(json!({"home": std::env::var("HOME").unwrap_or_default(), "zero": zero})),
        "mcpServers" => Ok(mcp_servers(zerod)),
        // How a linked machine reaches this one over SSH (Open in, Continue in Terminal there): the user zerod runs as
        // and this machine's MagicDNS name while Tailscale runs, else its host name.
        "sshAddress" => {
            let user = std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_default();
            let host = match zerod.integrations.tailscale.dns_name().await {
                Some(name) => name,
                None => crate::bridge::hostname(),
            };
            Ok(json!({"user": user, "host": host}))
        }
        _ => return None,
    })
}

/// Zero's folder: zerod's home is in it.
fn zero(zerod: &Zerod) -> PathBuf {
    let home = zerod.daemon.home();
    home.parent().unwrap_or(home).to_path_buf()
}

/// What a device may read under, whatever its level: Zero's folder (runs' output, uploads kept there before they moved),
/// its uploads and each task's folder.
pub fn roots(zerod: &Zerod) -> Vec<PathBuf> {
    let zero = zero(zerod);
    let tasks = zerod.daemon.list().into_iter().map(|task| PathBuf::from(task.cwd));
    uploads_folder(&zero).into_iter().chain([zero]).chain(tasks).collect()
}

/// The uploads' folder, never a link: one put there would open wherever it leads (the profile holds the rest).
fn uploads_folder(zero: &Path) -> Option<PathBuf> {
    Some(uploads(zero)).filter(|u| std::fs::symlink_metadata(u).is_ok_and(|m| m.is_dir()))
}

/// Whether a device's message may name `path`: a file sent up to this Mac (by its path now, or its old one in Zero's
/// folder) or in a task's folder, which its agent reads anyway, once links and `..` are resolved. Nothing else of Zero's
/// folder: zerod gives an image's bytes to the agent, which reads nothing there.
pub fn uploaded(zerod: &Zerod, path: &str) -> bool {
    let file = Some(Path::new(path)).filter(|p| p.is_absolute()).and_then(|p| p.canonicalize().ok()).filter(|f| f.is_file());
    let Some(file) = file else { return false };
    let under = |root: &Path| root.canonicalize().ok().is_some_and(|root| root.parent().is_some() && file.starts_with(root));
    let zero = zero(zerod);
    let in_task = zerod.daemon.list().iter().any(|task| under(Path::new(&task.cwd)));
    uploads_folder(&zero).is_some_and(|u| under(&u)) || in_task && !under(&zero)
}

/// Whether a device may read `path`: an image or a video, under one of `roots` once links and `..` are resolved, so
/// neither leads out of them. Zero's folder holds sign-ins: those are neither. A root that is the whole disk is none.
pub fn readable(path: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    let file = Path::new(path);
    if !file.is_absolute() || !media(file) {
        return None;
    }
    let file = file.canonicalize().ok()?;
    if !media(&file) {
        return None;
    }
    let under = roots
        .iter()
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| root.parent().is_some() && file.starts_with(&root) && file != root);
    under.then_some(file)
}

/// Where a path a task names is on this machine. Itself, but on Linux a path in a held task's own /tmp or /var/tmp
/// (`task_path`): the sandbox there gives a task those folders, and nowhere else are a task's files not the machine's.
fn host_path(task: &crate::model::Conversation, path: &Path) -> Option<PathBuf> {
    #[cfg(unix)]
    if let Some(root) = crate::bwrap::tmp_root().filter(|_| cfg!(target_os = "linux")) {
        return task_path(&root, &task.id, task.permissions, crate::seatbelt::on(), path);
    }
    #[cfg(not(unix))]
    let _ = task;
    Some(path.to_path_buf())
}

/// `host_path` where tasks are held on Linux, their temporary folders in `root`. A path in /tmp or /var/tmp is the
/// task's own file there (`bwrap::host_path_in`). One it doesn't have: none for an Auto task that was held, as it
/// never saw the machine's /tmp; the machine's for any other (Unrestricted, Full, or never held). Held: this machine
/// holds its tasks (`sandbox`: it then starts no Auto task any other way, Daemon::unheld), which stays so once the
/// task is put away and its folders are gone; or the folders are there.
#[cfg(unix)]
pub fn task_path(root: &Path, task: &str, permissions: crate::model::Permissions, sandbox: bool, path: &Path) -> Option<PathBuf> {
    if !path.starts_with("/tmp") && !path.starts_with("/var/tmp") {
        return Some(path.to_path_buf());
    }
    let folders = || crate::bwrap::temporary(root, task).is_some_and(|f| f.join("tmp").is_dir());
    let held = || permissions == crate::model::Permissions::Auto && (sandbox || folders());
    crate::bwrap::host_path_in(root, task, path).or_else(|| (!held()).then(|| path.to_path_buf()))
}

/// Whether `text` shows `path` as a Markdown image, `![..](path)`: a path only written out, or a link to it, isn't one.
fn shows(text: &str, path: &str) -> bool {
    let target = format!("]({path})");
    text.match_indices(&target).any(|(at, _)| {
        let line = &text[text[..at].rfind('\n').map_or(0, |n| n + 1)..at];
        line.rfind("![").is_some_and(|open| !line[open + 2..].contains(']'))
    })
}

/// Whether a file starts as an image or a video does: what it is by its content, whatever its name says.
fn media_bytes(file: &Path) -> bool {
    use std::io::Read;
    let mut start = [0u8; 16];
    let Ok(read) = std::fs::File::open(file).and_then(|mut f| f.read(&mut start)) else { return false };
    let start = &start[..read];
    let riff = |kind: &[u8]| start.starts_with(b"RIFF") && start.get(8..12) == Some(kind);
    start.starts_with(&[0x89, b'P', b'N', b'G'])
        || start.starts_with(&[0xff, 0xd8, 0xff])
        || start.starts_with(b"GIF8")
        || start.starts_with(b"BM")
        || start.starts_with(&[b'I', b'I', 0x2a, 0])
        || start.starts_with(&[b'M', b'M', 0, 0x2a])
        || riff(b"WEBP")
        || riff(b"AVI ")
        // HEIC, HEIF, MP4, MOV, M4V, 3GP: an ISO media file.
        || start.get(4..8) == Some(b"ftyp")
        // Matroska and WebM.
        || start.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
}

/// A picture or a video the task `session` names in its own words: `path` shown as a Markdown image in one of its
/// items (what its agent or the user wrote), wherever on this machine it is (/tmp, a put-away worker's worktree: under
/// no root a device reads by itself). An image or a video by its name, before and after links are resolved, and by
/// its first bytes: never another kind of file, whatever a task calls it. For that task alone.
fn named(zerod: &Zerod, session: Option<&str>, path: &str) -> Option<PathBuf> {
    let task = zerod.daemon.get(session?)?;
    let asked = Path::new(path);
    if !asked.is_absolute() || !media(asked) {
        return None;
    }
    let said = task.items.iter().any(|item| match &item.kind {
        crate::model::ItemKind::Agent { text, .. } | crate::model::ItemKind::User { text, .. } => shows(text, path),
        _ => false,
    });
    if !said {
        return None;
    }
    let file = host_path(&task, asked)?.canonicalize().ok()?;
    (file.is_file() && media(&file) && media_bytes(&file)).then_some(file)
}

const IMAGES: &[&str] = &["jpg", "jpeg", "png", "gif", "heic", "heif", "webp", "tif", "tiff", "bmp"];
const VIDEOS: &[&str] = &["mov", "mp4", "m4v", "avi", "mkv", "webm", "3gp"];

fn kind_of(path: &Path, kinds: &[&str]) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| kinds.contains(&e.to_lowercase().as_str()))
}

fn media(path: &Path) -> bool {
    kind_of(path, IMAGES) || kind_of(path, VIDEOS)
}

/// Where the files devices send are kept, for the Zero folder `zero` (~/.zero): beside it, outside every ~/.zero* folder,
/// so a task's profile reads them (seatbelt.rs refuses those) and writes none. By that folder's name: Zero Dev's apart.
/// macOS: ~/Library/Application Support/Zero/zero/uploads; elsewhere XDG's default, ~/.local/share/zero/zero/uploads.
/// ponytail: a Zero folder that isn't a hidden one in a home (a test's, one given by hand, whose parent may be `/`)
/// keeps them in it, where its tasks' profile refuses them.
pub fn uploads(zero: &Path) -> PathBuf {
    let base = if cfg!(target_os = "macos") { "Library/Application Support/Zero" } else { ".local/share/zero" };
    let name = zero.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match (name.strip_prefix('.'), zero.parent()) {
        (Some(name), Some(home)) if !name.is_empty() => home.join(base).join(name).join("uploads"),
        _ => zero.join("uploads"),
    }
}

/// Uploads kept in Zero's folder (before they moved out of it) moved into `uploads`, merged with any there, and a link
/// left where they were, so the paths messages already name still lead to them; the new folder made either way, before
/// any task starts. A file that won't move (another volume: copied, then removed) keeps the old folder as it is.
pub fn move_uploads(zero: &Path) {
    let (old, new) = (zero.join("uploads"), uploads(zero));
    if let Err(error) = std::fs::create_dir_all(&new) {
        eprintln!("zerod: couldn't make {}: {error}", new.display());
        return;
    }
    // A folder not named as a hidden one (a test's, a copy run by hand) keeps its uploads in place: nothing to move,
    // and a link left there would point at itself.
    if old == new || !std::fs::symlink_metadata(&old).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let moved = move_files(&old, &new).and_then(|_| std::fs::remove_dir_all(&old)).and_then(|_| crate::sys::symlink(&new, &old));
    if let Err(error) = moved {
        eprintln!("zerod: couldn't move {} to {}: {error}", old.display(), new.display());
    }
}

/// Every file under `from` moved to the same place under `to`; links and what isn't a file left behind.
fn move_files(from: &Path, to: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (here, there) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            std::fs::create_dir_all(&there)?;
            move_files(&here, &there)?;
        } else if kind.is_file() && std::fs::rename(&here, &there).is_err() {
            std::fs::copy(&here, &there)?;
            std::fs::remove_file(&here)?;
        }
    }
    Ok(())
}

/// Where a finished upload is kept, by its device: its own name (a name only, never a path) after a few random
/// characters.
fn kept_upload(zero: &Path, device: &str, name: Option<&str>, default: &str) -> PathBuf {
    let name = name.and_then(|n| Path::new(n).file_name()).and_then(|n| n.to_str()).filter(|n| !n.is_empty()).unwrap_or(default);
    // The agent reads it in "[File #n: <path>]": no line breaks or brackets to change those words.
    let name: String = name.chars().map(|c| if c.is_control() || c == '[' || c == ']' { '_' } else { c }).collect();
    let tag: String = crate::noise::random::<4>().iter().map(|b| format!("{b:02x}")).collect();
    uploads(zero).join(device).join(format!("{tag}-{name}"))
}

/// The bytes of a device's finished uploads here.
fn finished(zero: &Path, device: &str) -> u64 {
    let files = std::fs::read_dir(uploads(zero).join(device)).into_iter().flatten().flatten();
    files.filter_map(|f| f.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()
}

/// A device at its quota: what it can do about it.
fn full(zero: &Path, device: &str) -> String {
    let folder = uploads(zero).join(device);
    format!("This device has 4 GiB of uploads on this Mac: remove some from {} to send more", folder.display())
}

fn upload(zero: &Path, device: &str, request: &Value) -> Result<Value, String> {
    let data = request["data"].as_str().and_then(unbase64).ok_or("Which file?")?;
    let (unfinished, _) = unfinished(zero, device, None);
    if finished(zero, device) + unfinished + data.len() as u64 > QUOTA {
        return Err(full(zero, device));
    }
    let file = kept_upload(zero, device, request["name"].as_str(), "image.jpg");
    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&file, data).map_err(|e| e.to_string())?;
    Ok(json!(file))
}

/// An upload's parts so far, by its device: its id is the phone's UUID, never a path. Beside it, `.got`: where each
/// part came, so one missing isn't taken for zeros.
fn partial(zero: &Path, device: &str, request: &Value) -> Result<PathBuf, String> {
    let id = request["upload"].as_str().unwrap_or("");
    let lengths: Vec<usize> = id.split('-').map(str::len).collect();
    if lengths != [8, 4, 4, 4, 12] || !id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()) {
        return Err("Not an upload".into());
    }
    Ok(uploads(zero).join("parts").join(device).join(id.to_lowercase()))
}

fn got(partial: &Path) -> PathBuf {
    partial.with_extension("got")
}

/// Every upload's parts given up swept, and the bytes left unfinished: `device`'s and all of them, but `except`'s.
fn unfinished(zero: &Path, device: &str, except: Option<&Path>) -> (u64, u64) {
    let (mut mine, mut all) = (0, 0);
    let now = std::time::SystemTime::now();
    let parts = uploads(zero).join("parts");
    // Each device's folder, and parts kept before uploads went by device.
    for entry in std::fs::read_dir(&parts).into_iter().flatten().flatten() {
        let files: Vec<PathBuf> = match entry.path().is_dir() {
            true => std::fs::read_dir(entry.path()).into_iter().flatten().flatten().map(|e| e.path()).collect(),
            false => vec![entry.path()],
        };
        for file in files.into_iter().filter(|f| except.is_none_or(|e| f != e && *f != got(e))) {
            let Ok(meta) = std::fs::metadata(&file) else { continue };
            if meta.modified().ok().and_then(|at| now.duration_since(at).ok()).is_some_and(|age| age > GIVEN_UP) {
                let _ = std::fs::remove_file(&file);
                continue;
            }
            all += meta.len();
            if file.parent().and_then(Path::file_name).is_some_and(|d| d == device) {
                mine += meta.len()
            }
        }
    }
    (mine, all)
}

fn upload_part(zero: &Path, device: &str, request: &Value) -> Result<Value, String> {
    let partial = partial(zero, device, request)?;
    let at = request["at"].as_u64().ok_or("Where does the part go?")?;
    let data = request["data"].as_str().and_then(unbase64).filter(|d| d.len() <= PART).ok_or("Not a part")?;
    if at % PART as u64 != 0 {
        return Err("Not where a part starts".into());
    }
    if at + data.len() as u64 > LARGEST {
        return Err("Too large to send".into());
    }
    let (mine, all) = unfinished(zero, device, Some(&partial));
    let long = std::fs::metadata(&partial).map_or(0, |m| m.len()).max(at + data.len() as u64);
    if finished(zero, device) + mine + long > QUOTA {
        return Err(full(zero, device));
    }
    if all + long > TOTAL {
        return Err("Too much sent here and not finished: finish an upload first, or wait a day".into());
    }
    std::fs::create_dir_all(partial.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&partial).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(at)).and_then(|_| file.write_all(&data)).map_err(|e| e.to_string())?;
    let mut got = std::fs::OpenOptions::new().create(true).append(true).open(got(&partial)).map_err(|e| e.to_string())?;
    writeln!(got, "{}", at / PART as u64).map_err(|e| e.to_string())?;
    Ok(Value::Null)
}

fn upload_done(zero: &Path, device: &str, request: &Value) -> Result<Value, String> {
    let partial = partial(zero, device, request)?;
    let size = std::fs::metadata(&partial).map(|m| m.len()).map_err(|_| "No such upload")?;
    let came: std::collections::HashSet<u64> =
        std::fs::read_to_string(got(&partial)).unwrap_or_default().lines().filter_map(|l| l.parse().ok()).collect();
    if request["size"].as_u64() != Some(size) || (0..size.div_ceil(PART as u64)).any(|part| !came.contains(&part)) {
        return Err("Parts are missing".into());
    }
    let file = kept_upload(zero, device, request["name"].as_str(), "video.mov");
    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(&partial, &file).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(got(&partial));
    Ok(json!(file))
}

fn download_part(roots: &[PathBuf], request: &Value) -> Result<Value, String> {
    let refused = "Not a file a device may read";
    let path = readable(request["path"].as_str().unwrap_or(""), roots).ok_or(refused)?;
    let at = request["at"].as_u64().ok_or("From where?")?;
    let mut file = std::fs::File::open(&path).map_err(|_| refused)?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    if at > size {
        return Err("Past the end of the file".into());
    }
    let mut data = Vec::with_capacity(PART);
    file.seek(SeekFrom::Start(at)).and_then(|_| file.take(PART as u64).read_to_end(&mut data)).map_err(|e| e.to_string())?;
    Ok(json!({"size": size, "data": base64(&data)}))
}

/// An image in a message, or a video's frame (one the phone sent with no stills): a JPEG no larger than `side` (600
/// unless asked, 2400 at most), for the device to show. sips makes it; Quick Look gives a video's frame first.
/// Off macOS zerod makes it itself (`picture`).
/// With `session`, a task's id: also a picture that task's own words name (`named`).
async fn image(zerod: &Zerod, roots: &[PathBuf], request: &Value) -> Result<Value, String> {
    // Two at a time, as the app made them one by one: a device can't start sips without end.
    static MAKING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _making = MAKING.acquire().await.map_err(|e| e.to_string())?;
    let asked = request["path"].as_str().unwrap_or("");
    let path = readable(asked, roots).or_else(|| named(zerod, request["session"].as_str(), asked)).ok_or("Not a file a device may read")?;
    let side = request["side"].as_u64().unwrap_or(600).clamp(1, 2400);
    if !cfg!(target_os = "macos") {
        return Ok(json!(base64(&picture(&path, side as u32).await?)));
    }
    let side = side.to_string();
    let made = std::env::temp_dir().join(format!("zero-image-{}", base64(&crate::noise::random::<9>()).replace(['/', '+'], "_")));
    std::fs::create_dir_all(&made).map_err(|e| e.to_string())?;
    let jpeg = made.join("image.jpg");
    let still = match kind_of(&path, VIDEOS) {
        true => {
            run("/usr/bin/qlmanage", &["-t".as_ref(), "-s".as_ref(), side.as_ref(), "-o".as_ref(), made.as_os_str(), path.as_os_str()])
                .await;
            made.join(format!("{}.png", path.file_name().unwrap_or_default().to_string_lossy()))
        }
        false => path,
    };
    let args = ["-Z".as_ref(), side.as_ref(), "-s".as_ref(), "format".as_ref(), "jpeg".as_ref(), still.as_os_str()];
    run("/usr/bin/sips", &[&args[..], &["--out".as_ref(), jpeg.as_os_str()]].concat()).await;
    let read = std::fs::read(&jpeg);
    let _ = std::fs::remove_dir_all(&made);
    Ok(json!(base64(&read.map_err(|_| "The Mac couldn't make a picture of it")?)))
}

const NO_PICTURE: &str = "Couldn't make a picture of it";

/// `image`'s JPEG with no tool of macOS's, for any machine: a picture decoded, made smaller and encoded here (PNG, JPEG,
/// GIF, BMP, WebP, by what the file holds); a video's first frame by ffmpeg where it is installed, said where it
/// isn't. Never larger than the file's own picture. Only a file that starts as an image or a video does: ffmpeg given
/// a playlist under a video's name would read the files it lists.
/// ponytail: a photo's EXIF turn isn't applied; TIFF and HEIC are ffmpeg's, where it reads them.
pub async fn picture(path: &Path, side: u32) -> Result<Vec<u8>, String> {
    if !media_bytes(path) {
        return Err(NO_PICTURE.into());
    }
    let video = kind_of(path, VIDEOS);
    let file = path.to_path_buf();
    let made = if video { None } else { tokio::task::spawn_blocking(move || scaled(&file, side)).await.ok().flatten() };
    match made {
        Some(jpeg) => Ok(jpeg),
        None => frame(path, side, video).await,
    }
}

/// A picture's file as a JPEG at most `side` a side, its shape kept. None for what isn't a picture this build decodes.
fn scaled(path: &Path, side: u32) -> Option<Vec<u8>> {
    let mut reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    // A small file can claim a picture of any size: no more than this much memory to decode one.
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let picture = match picture.width().max(picture.height()) > side {
        true => picture.resize(side, side, image::imageops::FilterType::Triangle),
        false => picture,
    };
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80).encode_image(&picture.to_rgb8()).ok()?;
    Some(jpeg)
}

/// A video's first frame (or a picture this build doesn't decode) as a JPEG, by ffmpeg, reading files alone. Twenty
/// seconds at most. A video where ffmpeg isn't installed says so.
async fn frame(path: &Path, side: u32, video: bool) -> Result<Vec<u8>, String> {
    let made = std::env::temp_dir().join(format!("zero-image-{}", base64(&crate::noise::random::<9>()).replace(['/', '+'], "_")));
    std::fs::create_dir_all(&made).map_err(|e| e.to_string())?;
    let jpeg = made.join("image.jpg");
    let scale = format!("scale='min({side},iw)':'min({side},ih)':force_original_aspect_ratio=decrease");
    let mut command = tokio::process::Command::new("ffmpeg");
    command.args(["-v", "error", "-nostdin", "-y", "-protocol_whitelist", "file", "-i"]).arg(path);
    command.args(["-frames:v", "1", "-vf", &scale]).arg(&jpeg);
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    let started = command.spawn();
    let missing = started.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if let Ok(mut child) = started {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(20), child.wait()).await;
    }
    let read = std::fs::read(&jpeg);
    let _ = std::fs::remove_dir_all(&made);
    read.map_err(|_| if video && missing { "A video's picture needs ffmpeg on this machine: install it".into() } else { NO_PICTURE.into() })
}

/// A tool run to its end, its output left aside: what it made is what counts. Twenty seconds at most.
async fn run(tool: &str, args: &[&std::ffi::OsStr]) {
    let mut command = tokio::process::Command::new(tool);
    command.args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    if let Ok(mut child) = command.spawn() {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(20), child.wait()).await;
    }
}

/// The MCP servers as a phone lists them: names, what they run, their workspaces by name, on or off. Never a value.
fn mcp_servers(zerod: &Zerod) -> Value {
    let names: std::collections::HashMap<String, String> = zerod.daemon.workspaces.list().into_iter().map(|w| (w.id, w.name)).collect();
    let servers = zerod.daemon.mcp_servers.list().into_iter().map(|server| {
        let runs = server.url.clone().unwrap_or_else(|| {
            std::iter::once(server.command.clone().unwrap_or_default()).chain(server.args).collect::<Vec<_>>().join(" ")
        });
        let workspaces: Vec<String> = server.workspaces.iter().map(|w| names.get(w).cloned().unwrap_or_else(|| w.clone())).collect();
        json!({"name": server.name, "runs": runs, "workspaces": workspaces, "enabled": server.enabled})
    });
    Value::Array(servers.collect())
}

/// Where in the app's state an op's answer is: a provider's models, the sidebar's order, the projects.
fn place(op: &str, request: &Value) -> Option<Vec<String>> {
    match op {
        "models" => Some(vec!["models".into(), request["provider"].as_str()?.to_string()]),
        "sidebar" | "projects" => Some(vec![op.into()]),
        _ => None,
    }
}

fn state_file(zerod: &Zerod) -> PathBuf {
    zerod.daemon.home().join("app-state.json")
}

/// The app's state changed by `change` and kept, under one lock: read from zerod's home the first time.
fn change(zerod: &Zerod, change: impl FnOnce(&mut Value)) -> Result<(), String> {
    let mut kept = zerod.integrations.tunnel.app_state.lock().unwrap();
    let state = kept.get_or_insert_with(|| read_state(zerod));
    change(state);
    let written = zerod.daemon.home().join("app-state.json.new");
    let bytes = serde_json::to_vec(state).map_err(|e| e.to_string())?;
    std::fs::write(&written, bytes).and_then(|_| std::fs::rename(&written, state_file(zerod))).map_err(|e| e.to_string())
}

fn read_state(zerod: &Zerod) -> Value {
    std::fs::read(state_file(zerod)).ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(Value::is_object).unwrap_or(json!({}))
}

/// The app's state as it last said it.
pub fn app_state(zerod: &Zerod) -> Value {
    zerod.integrations.tunnel.app_state.lock().unwrap().get_or_insert_with(|| read_state(zerod)).clone()
}

/// appState: what the app shows that devices ask for (models by provider, sidebar, projects) and how it notifies
/// (notify, sounds), as a whole.
pub fn keep_app_state(zerod: &Zerod, state: Value) -> Result<Value, String> {
    if !state.is_object() {
        return Err("The app's state is an object".into());
    }
    change(zerod, |kept| *kept = state)?;
    Ok(Value::Null)
}

/// What the app last said for a device's op; none for an op that isn't one of these, or one it hasn't said.
pub fn kept(zerod: &Zerod, op: &str, request: &Value) -> Option<Value> {
    let place = place(op, request)?;
    let mut at = &app_state(zerod);
    for key in &place {
        at = at.get(key)?
    }
    Some(at.clone()).filter(|v| !v.is_null())
}

/// The app's answer to a device's op, kept as if it had said it in its state.
pub fn remember(zerod: &Zerod, op: &str, request: &Value, answer: &Value) {
    let Some(place) = place(op, request) else { return };
    let kept = change(zerod, |state| {
        let mut at = state;
        for key in &place {
            // Indexing makes an object of null, and panics on anything else.
            if !at.is_object() {
                *at = json!({})
            }
            at = &mut at[key.as_str()]
        }
        *at = answer.clone();
    });
    if let Err(error) = kept {
        eprintln!("zerod: couldn't keep the app's state: {error}");
    }
}
