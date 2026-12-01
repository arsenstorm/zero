//! New task's project folders, kept by zerod (projects.json in its home) so a client with no Mac app, zero-beta's web
//! UI, has them: each a folder that exists, by its real full path, outside every Zero folder, with the name the user
//! gave it (else its own). The Mac app keeps its own list still (ZeroCore's Projects).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Project {
    pub path: String,
    pub name: String,
}

/// One change at a time: each reads the list, changes it and writes it back.
static CHANGING: Mutex<()> = Mutex::new(());

fn file(home: &Path) -> PathBuf {
    home.join("projects.json")
}

pub fn list(home: &Path) -> Vec<Project> {
    std::fs::read(file(home)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn write(home: &Path, projects: &[Project]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(projects).map_err(|e| e.to_string())?;
    let new = file(home).with_extension("json.new");
    std::fs::write(&new, bytes).and_then(|_| std::fs::rename(&new, file(home))).map_err(|e| e.to_string())
}

/// `path` added, or renamed if it's there: the list after.
pub fn add(home: &Path, path: &str, name: Option<&str>) -> Result<Vec<Project>, String> {
    if !Path::new(path).is_absolute() {
        return Err("A project is a folder by its full path".into());
    }
    let folder = Path::new(path).canonicalize().ok().filter(|f| f.is_dir()).ok_or_else(|| format!("No folder at {path}"))?;
    if folder.parent().is_none() {
        return Err("Not the whole disk: a project is a folder in it".into());
    }
    if crate::beta::in_a_zero_folder(&folder) {
        return Err("Zero's own folder isn't a project".into());
    }
    let own = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = name.map(str::trim).filter(|n| !n.is_empty()).map_or(own, String::from);
    let path = folder.to_string_lossy().into_owned();
    let _changing = CHANGING.lock().unwrap();
    let mut projects = list(home);
    match projects.iter_mut().find(|p| p.path == path) {
        Some(project) => project.name = name,
        None => projects.push(Project { path, name }),
    }
    write(home, &projects)?;
    Ok(projects)
}

/// `path` taken off the list (the folder stays as it is): the list after.
pub fn remove(home: &Path, path: &str) -> Result<Vec<Project>, String> {
    let _changing = CHANGING.lock().unwrap();
    let mut projects = list(home);
    let before = projects.len();
    projects.retain(|p| p.path != path);
    if projects.len() == before {
        return Err(format!("Not a project: {path}"));
    }
    write(home, &projects)?;
    Ok(projects)
}
