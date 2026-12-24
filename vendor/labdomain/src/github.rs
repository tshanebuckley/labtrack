//! Repositories on GitHub. Each has one role, said by a file at its root (`.labdomain`), and is reached with a
//! token of its own; a public one can be read without.
//!
//! Nothing here syncs: a `Snapshot` says which files a repository has and which contents (by git's hash), so
//! that only what is needed is read. `Repo::commit` builds on that snapshot and is refused (`Error::Moved`)
//! when someone else saved in between: read again, look again, and try again. Nothing is ever overwritten blindly.
//!
//! Tokens are the program's to keep; they are only sent to GitHub, and never part of an error's text.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

const API: &str = "https://api.github.com";
const MARK: &str = ".labdomain";
/// LabelForge's marker, from before labdomain did this.
const OLD_MARK: &str = ".labelforge";
/// A file larger than this isn't ours.
const MOST: u64 = 20 * 1024 * 1024;

#[derive(Debug)]
pub enum Error {
    /// In words, for the person.
    Said(String),
    /// GitHub couldn't be reached; what is recorded here is safe, and can go later.
    Offline(String),
    /// Someone else saved to the repository since the snapshot.
    Moved,
    /// No such repository or file, or not with this token.
    Missing,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Said(s) => f.write_str(s),
            Error::Offline(s) => write!(f, "GitHub can't be reached: {s}"),
            Error::Moved => f.write_str("Someone else saved to the repository at the same time. Try again"),
            Error::Missing => f.write_str("GitHub can't find the repository. Check its name; a private one needs a token made for it"),
        }
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn said<T>(text: impl Into<String>) -> Result<T> {
    Err(Error::Said(text.into()))
}

/// What a repository holds; never two of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The pieces templates are made of: conditions, vessels, samples.
    #[serde(alias = "conditions")]
    Modules,
    /// Templates of labels and graphs.
    Templates,
    /// What was recorded: graphs, and what each sample is.
    Data,
    /// The pages LabelForge's links lead to.
    Labels,
}
impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Modules => "modules",
            Role::Templates => "templates",
            Role::Data => "data",
            Role::Labels => "labels",
        }
    }
}

/// What GitHub says about a repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Info {
    /// "owner/name", as GitHub writes it.
    pub name: String,
    pub private: bool,
    pub branch: String,
    /// None: it isn't marked yet.
    pub role: Option<Role>,
}

/// The files of a repository at one moment: path and the hash of its contents.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    head: String,
    tree: String,
    branch: String,
    pub files: BTreeMap<String, String>,
}

impl Snapshot {
    /// The commit these files are of; empty for a repository with nothing in it.
    pub fn head(&self) -> &str {
        &self.head
    }
    pub fn branch(&self) -> &str {
        &self.branch
    }
}

/// A repository, and the token to reach it with.
#[derive(Clone)]
pub struct Repo {
    api: String,
    pub name: String,
    token: Option<String>,
    http: ureq::Agent,
    /// Contents read before, by hash: they can't change.
    cache: Option<PathBuf>,
}
impl std::fmt::Debug for Repo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Repo({}, {})", self.name, if self.token.is_some() { "with a token" } else { "no token" })
    }
}

/// "owner/name" from what a person types or pastes: a name, or the address of the repository.
pub fn repo_name(typed: &str) -> Option<String> {
    let s = typed.trim().trim_end_matches('/');
    let s = s.strip_prefix("https://").or(s.strip_prefix("http://")).unwrap_or(s);
    let s = s.strip_prefix("www.").unwrap_or(s);
    let s = s.strip_prefix("github.com/").or(s.strip_prefix("git@github.com:")).unwrap_or(s);
    let mut parts = s.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let ok = |p: &str| {
        !p.is_empty() && p.len() <= 100 && !p.starts_with('.') && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    // (An owner has no dots: that is another site's address.)
    (ok(owner) && !owner.contains('.') && ok(name)).then(|| format!("{owner}/{name}"))
}

/// GitHub's page to make a token for one repository, filled in. There the person picks "Only select
/// repositories" and this one (GitHub's link can't).
pub fn token_page(app: &str, repo: &str) -> String {
    let (owner, name) = repo.split_once('/').unwrap_or(("", repo));
    // (GitHub: a name of at most 40 characters, different for every token.)
    let made = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() / 60).unwrap_or(0);
    let short: String = name.chars().take(18).collect();
    let q = |s: &str| {
        s.bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect::<String>()
    };
    format!(
        "https://github.com/settings/personal-access-tokens/new?name={}&description={}&expires_in=365&contents=write&target_name={}",
        q(&format!("{app} {short} {made}")),
        q(&format!("{app}: read and save files in {repo}. Choose Only select repositories > {repo} below.")),
        q(owner)
    )
}

impl Repo {
    pub fn new(name: &str, token: Option<&str>) -> Result<Self> {
        let Some(name) = repo_name(name) else {
            return said(format!("{:?} isn't a repository: write owner/name", name.trim()));
        };
        let token = token.map(str::trim).filter(|t| !t.is_empty());
        if token.is_some_and(|t| t.len() > 500 || !t.chars().all(|c| c.is_ascii_graphic())) {
            return said("This isn't a GitHub token (they start with github_pat_ or ghp_)");
        }
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .timeout_connect(Some(Duration::from_secs(15)))
            .build()
            .into();
        Ok(Self { api: API.into(), name, token: token.map(String::from), http, cache: None })
    }
    /// Another address than GitHub's (GitHub Enterprise, a test).
    pub fn at(mut self, api: &str) -> Self {
        self.api = api.trim_end_matches('/').into();
        self
    }
    /// Keep contents that were read in this folder, so that they are read once.
    pub fn cached(mut self, folder: &Path) -> Self {
        self.cache = Some(folder.into());
        self
    }
    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    fn send(&self, method: &str, path: &str, body: Option<Value>, raw: bool) -> Result<String> {
        let mut request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}/repos/{}{path}", self.api, self.name))
            .header("Accept", if raw { "application/vnd.github.raw+json" } else { "application/vnd.github+json" })
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", "labdomain");
        if let Some(t) = &self.token {
            request = request.header("Authorization", format!("Bearer {t}"));
        }
        let has_body = body.is_some();
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        if has_body {
            request = request.header("Content-Type", "application/json");
        }
        let request = request.body(body).map_err(|e| Error::Said(e.to_string()))?;
        let mut reply = self.http.run(request).map_err(|e| Error::Offline(e.to_string()))?;
        let status = reply.status().as_u16();
        let text = reply.body_mut().with_config().limit(MOST).read_to_string().map_err(|e| Error::Offline(e.to_string()))?;
        if (200..300).contains(&status) {
            return Ok(text);
        }
        let message = serde_json::from_str::<Value>(&text).ok().and_then(|v| Some(v["message"].as_str()?.to_string()));
        let message = message.unwrap_or_else(|| format!("HTTP {status}"));
        Err(match status {
            401 => Error::Said("The GitHub token isn't valid any more (expired or revoked). Make a new one".into()),
            403 | 429 if message.to_lowercase().contains("rate limit") => {
                Error::Said("GitHub's limit for now was reached. Try again in an hour (with a token the limit is much higher)".into())
            }
            403 => Error::Said(format!(
                "The token can't do this in {}. It needs Contents: Read and write, made for this repository",
                self.name
            )),
            404 => Error::Missing,
            409 => Error::Moved,
            422 if method == "PATCH" => Error::Moved,
            500.. => Error::Offline(message),
            _ => Error::Said(format!("GitHub: {message}")),
        })
    }
    fn json(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        serde_json::from_str(&self.send(method, path, body, false)?).map_err(|_| Error::Said("GitHub's answer can't be read".into()))
    }

    /// What it is, and what it holds.
    pub fn info(&self) -> Result<Info> {
        let r = self.json("GET", "", None)?;
        let name = r["full_name"].as_str().unwrap_or(&self.name).to_string();
        let branch = r["default_branch"].as_str().unwrap_or("main").to_string();
        let mut role = None;
        for mark in [MARK, OLD_MARK] {
            match self.file(mark)? {
                Some(text) => {
                    let v: Value = serde_json::from_str(&text).unwrap_or_default();
                    role = serde_json::from_value(v["holds"].clone()).ok();
                    break;
                }
                None => continue,
            }
        }
        // (Not said: taken as public, the more careful.)
        Ok(Info { name, private: r["private"].as_bool().unwrap_or(false), branch, role })
    }

    /// Say what it holds: writes the marker. This also shows that the token can save there.
    pub fn mark(&self, role: Role) -> Result<()> {
        let info = self.info()?;
        match info.role {
            Some(r) if r == role => return Ok(()),
            Some(r) => {
                return said(format!("{} holds {}; a repository holds one thing. Use another for {}", self.name, r.name(), role.name()))
            }
            None => {}
        }
        let text = json!({ "labdomain": 1, "holds": role }).to_string() + "\n";
        let body = json!({ "message": format!("This repository holds {}", role.name()), "content": base64(text.as_bytes()) });
        self.json("PUT", &format!("/contents/{MARK}"), Some(body)).map(drop)
    }

    /// Whether the token can save here: stores a small text that belongs to no file, which GitHub drops again.
    pub fn can_save(&self) -> Result<()> {
        if self.token.is_none() {
            return said(format!("{} can only be read: saving needs a token", self.name));
        }
        self.json("POST", "/git/blobs", Some(json!({ "content": "labdomain", "encoding": "utf-8" }))).map(drop)
    }

    /// One file, by its path; none: it isn't there.
    pub fn file(&self, path: &str) -> Result<Option<String>> {
        match self.send("GET", &format!("/contents/{}", encoded(path)), None, true) {
            Ok(text) => Ok(Some(text)),
            Err(Error::Missing) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// A file as it was at one commit, in bytes, so that a module or a picture comes through whole.
    ///
    /// GitHub gives a file's contents in base64; above a megabyte it gives none, and the blob is read instead.
    pub fn file_at(&self, path: &str, at: &str) -> Result<Option<Vec<u8>>> {
        let where_ = format!("/contents/{}?ref={}", encoded(path), encoded(at));
        let found = match self.json("GET", &where_, None) {
            Ok(v) => v,
            Err(Error::Missing) => return Ok(None),
            Err(e) => return Err(e),
        };
        let content = found["content"].as_str().unwrap_or_default();
        if !content.trim().is_empty() {
            return Ok(Some(un_base64(content)));
        }
        let Some(sha) = found["sha"].as_str() else { return Ok(None) };
        let blob = self.json("GET", &format!("/git/blobs/{}", encoded(sha)), None)?;
        Ok(Some(un_base64(blob["content"].as_str().unwrap_or_default())))
    }

    /// The newest commit that changed anything under `path`, or of the repository where `path` is empty.
    pub fn latest(&self, path: &str) -> Result<Option<String>> {
        let where_ = match path.is_empty() {
            true => "/commits?per_page=1".to_string(),
            false => format!("/commits?path={}&per_page=1", encoded(path)),
        };
        let found = match self.json("GET", &where_, None) {
            Ok(v) => v,
            // An empty repository, or nothing of that name in it.
            Err(Error::Missing | Error::Moved) => return Ok(None),
            Err(e) => return Err(e),
        };
        Ok(found.as_array().and_then(|l| l.first()).and_then(|c| c["sha"].as_str()).map(String::from))
    }

    /// Its files now.
    pub fn snapshot(&self) -> Result<Snapshot> {
        self.files_at(None)
    }

    /// Its files as they were at one commit, for reading something pinned to it.
    pub fn snapshot_at(&self, commit: &str) -> Result<Snapshot> {
        self.files_at(Some(commit))
    }

    fn files_at(&self, at: Option<&str>) -> Result<Snapshot> {
        let info = self.json("GET", "", None)?;
        let branch = info["default_branch"].as_str().unwrap_or("main").to_string();
        let head = match at {
            Some(commit) => commit.to_string(),
            None => match self.json("GET", &format!("/git/ref/heads/{}", encoded(&branch)), None) {
                Ok(r) => r["object"]["sha"].as_str().unwrap_or_default().to_string(),
                // (An empty repository.)
                Err(Error::Missing | Error::Moved) => return Ok(Snapshot { branch, ..Default::default() }),
                Err(e) => return Err(e),
            },
        };
        let commit = self.json("GET", &format!("/git/commits/{head}"), None)?;
        let tree = commit["tree"]["sha"].as_str().unwrap_or_default().to_string();
        let mut files = BTreeMap::new();
        self.walk(&tree, "", &mut files)?;
        Ok(Snapshot { head, tree, branch, files })
    }
    fn walk(&self, tree: &str, under: &str, files: &mut BTreeMap<String, String>) -> Result<()> {
        let all = self.json("GET", &format!("/git/trees/{tree}?recursive=1"), None)?;
        // Too many for one answer: folder by folder.
        let whole = all["truncated"].as_bool() != Some(true);
        let list = if whole { all } else { self.json("GET", &format!("/git/trees/{tree}"), None)? };
        for e in list["tree"].as_array().into_iter().flatten() {
            let (Some(path), Some(sha)) = (e["path"].as_str(), e["sha"].as_str()) else { continue };
            match e["type"].as_str() {
                Some("blob") => drop(files.insert(format!("{under}{path}"), sha.into())),
                Some("tree") if !whole => self.walk(sha, &format!("{under}{path}/"), files)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Contents by hash, from the cache if they were read before.
    pub fn read(&self, sha: &str) -> Result<String> {
        let file = self.cache.as_ref().filter(|_| sha.chars().all(|c| c.is_ascii_hexdigit())).map(|c| c.join(sha));
        if let Some(text) = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).filter(|t| hash(t) == sha) {
            return Ok(text);
        }
        let text = self.send("GET", &format!("/git/blobs/{sha}"), None, true)?;
        self.keep(sha, &text);
        Ok(text)
    }
    fn keep(&self, sha: &str, text: &str) {
        // (Only a convenience: a cache that can't be written costs time, nothing else.)
        if let Some(c) = &self.cache {
            let _ = std::fs::create_dir_all(c).and_then(|_| std::fs::write(c.join(sha), text));
        }
    }

    /// Save files in one commit on top of the snapshot; none: remove the file. `Error::Moved`: someone else saved
    /// since. Returns the snapshot as it is then.
    pub fn commit(&self, on: &Snapshot, changes: &BTreeMap<String, Option<String>>, message: &str) -> Result<Snapshot> {
        if self.token.is_none() {
            return said(format!("{} can only be read: saving needs a token", self.name));
        }
        if on.head.is_empty() {
            return said(format!("{} isn't marked with what it holds yet", self.name));
        }
        let mut after = on.clone();
        let mut entries = vec![];
        for (path, text) in changes {
            match text {
                Some(t) if on.files.get(path) == Some(&hash(t)) => {}
                Some(t) => {
                    entries.push(json!({ "path": path, "mode": "100644", "type": "blob", "content": t }));
                    after.files.insert(path.clone(), hash(t));
                }
                None if on.files.contains_key(path) => {
                    entries.push(json!({ "path": path, "mode": "100644", "type": "blob", "sha": null }));
                    after.files.remove(path);
                }
                None => {}
            }
        }
        if entries.is_empty() {
            return Ok(after);
        }
        // (In parts: GitHub limits how much one request may hold.)
        let mut tree = on.tree.clone();
        for part in parts(entries) {
            let made = self.json("POST", "/git/trees", Some(json!({ "base_tree": tree, "tree": part })))?;
            tree = made["sha"].as_str().unwrap_or_default().to_string();
        }
        let commit = self.json("POST", "/git/commits", Some(json!({ "message": message, "tree": tree, "parents": [on.head] })))?;
        let head = commit["sha"].as_str().unwrap_or_default().to_string();
        self.json("PATCH", &format!("/git/refs/heads/{}", encoded(&on.branch)), Some(json!({ "sha": head, "force": false })))?;
        for t in changes.values().flatten() {
            self.keep(&hash(t), t);
        }
        (after.head, after.tree) = (head, tree);
        Ok(after)
    }
}

fn parts(entries: Vec<Value>) -> Vec<Vec<Value>> {
    let mut out: Vec<(usize, Vec<Value>)> = vec![];
    for e in entries {
        let size = e["content"].as_str().map_or(0, str::len) + 200;
        match out.last_mut().filter(|(n, l)| *n + size < 5_000_000 && l.len() < 500) {
            Some((n, list)) => {
                *n += size;
                list.push(e);
            }
            None => out.push((size, vec![e])),
        }
    }
    out.into_iter().map(|p| p.1).collect()
}

/// Git's hash of a file's contents: the same as GitHub's, so that files can be compared without reading them.
pub fn hash(text: &str) -> String {
    hash_bytes(text.as_bytes())
}

/// The same, for a file that isn't text (a WebAssembly module, a picture).
pub fn hash_bytes(data: &[u8]) -> String {
    let mut h = sha1_smol::Sha1::new();
    h.update(format!("blob {}\0", data.len()).as_bytes());
    h.update(data);
    h.digest().to_string()
}

fn encoded(path: &str) -> String {
    let one = |b: u8| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") };
    path.bytes().map(one).collect()
}

/// Bytes from the base64 GitHub gives a file's contents in. Whitespace is skipped, as GitHub wraps the lines.
pub fn un_base64(text: &str) -> Vec<u8> {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut bits, mut n) = (vec![], 0u32, 0);
    for b in text.bytes().filter_map(|b| LETTERS.iter().position(|l| *l == b)) {
        (bits, n) = (bits << 6 | b as u32, n + 6);
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_things() {
        assert_eq!(["", "a", "ab", "abc"].map(|s| base64(s.as_bytes())), ["", "YQ==", "YWI=", "YWJj"]);
        // Base64 goes both ways, bytes and all: a module has to come back exactly as it went.
        for text in ["", "a", "ab", "abc", "hello, world"] {
            assert_eq!(un_base64(&base64(text.as_bytes())), text.as_bytes(), "{text}");
        }
        let module: Vec<u8> = (0u8..=255).chain([0, 97, 115, 109, 1, 0, 0, 0]).collect();
        assert_eq!(un_base64(&base64(&module)), module, "every byte there is");
        assert_eq!(un_base64("aGVs\nbG8K"), b"hello\n", "GitHub wraps the lines");
        assert_eq!(hash_bytes(b"hello\n"), hash("hello\n"));
        assert_eq!(hash("hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a"); // (git hash-object)
        for typed in
            ["me/lab-data", " https://github.com/me/lab-data/ ", "github.com/me/lab-data.git", "https://github.com/me/lab-data/tree/main"]
        {
            assert_eq!(repo_name(typed).as_deref(), Some("me/lab-data"), "{typed}");
        }
        for typed in ["", "me", "me/", "../x", "me/a b", "me/..", "https://example.com/me/x y"] {
            assert_eq!(repo_name(typed), None, "{typed}");
        }
        assert!(
            token_page("labtrack", "me/lab-data").contains("target_name=me&")
                || token_page("labtrack", "me/lab-data").ends_with("target_name=me")
        );
        let r = Repo::new("me/x", Some("github_pat_SECRET")).unwrap();
        assert!(!format!("{r:?}").contains("SECRET"));
    }
}
