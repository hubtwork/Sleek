use super::{at, sandbox, Lock};
use serde::{Deserialize, Serialize};
use sleek_core::workspace::{GitHubTarget, Id, Project, ProjectRegistry, Source};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    projects: BTreeMap<String, Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    description: String,
    path: Option<PathBuf>,
    branch: Option<String>,
    url: Option<String>,
    github_host: Option<String>,
    github_repo: Option<String>,
}

impl Entry {
    fn project(&self, key: &str) -> Result<Project, String> {
        let source = match (&self.path, &self.branch, &self.url) {
            (Some(path), Some(branch), None) => Source::Local {
                path: path.clone(),
                branch: branch.clone(),
            },
            (None, None, Some(url)) => Source::Remote { url: url.clone() },
            _ => return Err(format!("invalid source for project '{key}'")),
        };
        let github = match (&self.github_host, &self.github_repo) {
            (None, None) => None,
            (Some(host), Some(repo)) => Some(GitHubTarget::parse(host, repo)?),
            _ => return Err(format!("incomplete GitHub identity for '{key}'")),
        };
        Ok(Project::new(Id::parse(key)?, self.description.clone(), source)?.with_github(github))
    }
}

fn read(path: &Path) -> Result<Catalog, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => {
            return Err(format!("{} must be a regular file", path.display()))
        }
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Catalog::default()),
        Err(err) => return Err(at(path, err)),
    }
    let content = fs::read_to_string(path).map_err(|err| at(path, err))?;
    toml::from_str(&content).map_err(|err| format!("invalid project registry: {err}"))
}

pub struct TomlRegistry {
    home: PathBuf,
}

impl TomlRegistry {
    pub fn new(home: PathBuf) -> Self {
        Self { home }
    }
}

impl ProjectRegistry for TomlRegistry {
    fn list(&self) -> Result<Vec<Project>, String> {
        let Some(root) = sandbox(&self.home, false)? else {
            return Ok(Vec::new());
        };
        read(&root.join("projects.toml"))?
            .projects
            .iter()
            .map(|(id, entry)| entry.project(id))
            .collect()
    }

    fn insert(&self, project: &Project) -> Result<(), String> {
        let root = sandbox(&self.home, true)?.ok_or("missing sandbox directory")?;
        let path = root.join("projects.toml");
        let (lock, file) = Lock::acquire(root.join("projects.toml.lock"))?;
        drop(file);
        let mut catalog = read(&path)?;
        let id = project.id().as_str();
        if catalog.projects.contains_key(id) {
            return Err(format!("project '{id}' is already registered"));
        }
        for (key, entry) in &catalog.projects {
            entry.project(key)?;
        }
        let (local, branch, remote) = match project.source() {
            Source::Local { path, branch } => (Some(path.clone()), Some(branch.clone()), None),
            Source::Remote { url } => (None, None, Some(url.clone())),
        };
        catalog.projects.insert(
            id.into(),
            Entry {
                description: project.description().into(),
                path: local,
                branch,
                url: remote,
                github_host: project.github_target().map(|t| t.hostname().into()),
                github_repo: project.github_target().map(|t| t.repository().into()),
            },
        );
        let data =
            toml::to_string_pretty(&catalog).map_err(|err| format!("project registry: {err}"))?;
        let tmp = root.join("projects.toml.tmp");
        let (temporary, mut writer) = Lock::acquire(tmp.clone())?;
        writer
            .write_all(data.as_bytes())
            .and_then(|()| writer.sync_all())
            .map_err(|err| at(&tmp, err))?;
        drop(writer);
        fs::rename(&tmp, &path).map_err(|err| at(&path, err))?;
        // The temporary guard only removes its old path. Keep the lock until after rename.
        drop(temporary);
        drop(lock);
        Ok(())
    }
}
