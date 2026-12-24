//! A GitHub on this computer, for tests: the parts of its API that `github` uses, and its rules (a commit has
//! to be on top of what is there, an empty repository has no branch, a private one needs its token).

use crate::github::hash;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Hub {
    repos: BTreeMap<String, Repository>,
    /// Requests made, as "GET /git/blobs".
    log: Vec<String>,
    offline: bool,
}
#[derive(Default)]
struct Repository {
    private: bool,
    /// token -> may write
    tokens: BTreeMap<String, bool>,
    blobs: BTreeMap<String, String>,
    trees: BTreeMap<String, BTreeMap<String, String>>,
    commits: BTreeMap<String, (String, Vec<String>)>,
    head: Option<String>,
}

pub struct StandIn {
    pub address: String,
    hub: Arc<Mutex<Hub>>,
    server: Arc<tiny_http::Server>,
}
impl Drop for StandIn {
    fn drop(&mut self) {
        self.server.unblock();
    }
}

impl Default for StandIn {
    fn default() -> Self {
        Self::new()
    }
}

impl StandIn {
    pub fn new() -> Self {
        let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").expect("a free port"));
        let address = format!("http://{}", server.server_addr());
        let hub = Arc::new(Mutex::new(Hub::default()));
        let (s, h) = (server.clone(), hub.clone());
        std::thread::spawn(move || {
            for mut r in s.incoming_requests() {
                let mut body = String::new();
                let _ = r.as_reader().read_to_string(&mut body);
                let header =
                    |name: &str| r.headers().iter().find(|h| h.field.to_string().eq_ignore_ascii_case(name)).map(|h| h.value.to_string());
                let (token, raw) = (header("Authorization"), header("Accept").is_some_and(|a| a.contains("raw")));
                let token = token.map(|t| t.trim_start_matches("Bearer ").to_string());
                let body = serde_json::from_str(&body).unwrap_or(Value::Null);
                let (status, text) = answer(&mut h.lock().unwrap(), &r.method().to_string(), r.url(), token, raw, body);
                let _ = r.respond(tiny_http::Response::from_string(text).with_status_code(status));
            }
        });
        Self { address, hub, server }
    }
    /// A new, empty repository, with a token that can write to it.
    pub fn create(&self, name: &str, private: bool, token: &str) {
        let tokens = [(token.to_string(), true)].into();
        self.hub.lock().unwrap().repos.insert(name.into(), Repository { private, tokens, ..Default::default() });
    }
    pub fn read_only(&self, name: &str, token: &str) {
        self.hub.lock().unwrap().repos.get_mut(name).expect("the repository").tokens.insert(token.into(), false);
    }
    pub fn offline(&self, off: bool) {
        self.hub.lock().unwrap().offline = off;
    }
    /// The requests since the last time.
    pub fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.hub.lock().unwrap().log)
    }
    pub fn files(&self, name: &str) -> BTreeMap<String, String> {
        let hub = self.hub.lock().unwrap();
        let r = &hub.repos[name];
        let tree = r.head.as_ref().map(|h| r.trees[&r.commits[h].0].clone()).unwrap_or_default();
        tree.into_iter().map(|(p, sha)| (p, r.blobs[&sha].clone())).collect()
    }
    /// Change a file as someone would on github.com.
    pub fn edit(&self, name: &str, path: &str, text: &str) {
        let mut hub = self.hub.lock().unwrap();
        hub.repos.get_mut(name).expect("the repository").put(path, text);
    }
    pub fn commits(&self, name: &str) -> usize {
        let hub = self.hub.lock().unwrap();
        let (r, mut n) = (&hub.repos[name], 0);
        let mut at = r.head.clone();
        while let Some(c) = at {
            n += 1;
            at = r.commits[&c].1.first().cloned();
        }
        n
    }
}

impl Repository {
    fn files(&self) -> BTreeMap<String, String> {
        self.head.as_ref().map(|h| self.trees[&self.commits[h].0].clone()).unwrap_or_default()
    }
    fn blob(&mut self, text: &str) -> String {
        self.blobs.insert(hash(text), text.into());
        hash(text)
    }
    fn tree(&mut self, files: BTreeMap<String, String>) -> String {
        let id = hash(&format!("tree {files:?}"));
        self.trees.insert(id.clone(), files);
        id
    }
    fn commit(&mut self, tree: String, parents: Vec<String>) -> String {
        let id = hash(&format!("commit {tree} {parents:?} {}", self.commits.len()));
        self.commits.insert(id.clone(), (tree, parents));
        id
    }
    fn put(&mut self, path: &str, text: &str) {
        let mut files = self.files();
        files.insert(path.into(), self.blob(text));
        let tree = self.tree(files);
        self.head = Some(self.commit(tree, self.head.iter().cloned().collect()));
    }
}

fn answer(hub: &mut Hub, method: &str, url: &str, token: Option<String>, raw: bool, body: Value) -> (u16, String) {
    let say = |status: u16, message: &str| (status, json!({ "message": message }).to_string());
    if hub.offline {
        return say(503, "Service unavailable");
    }
    let path = url.split('?').next().unwrap_or("").trim_start_matches("/repos/").to_string();
    let parts: Vec<&str> = path.splitn(3, '/').collect();
    let (name, rest) = (parts[..parts.len().min(2)].join("/"), parts.get(2).copied().unwrap_or("").to_string());
    hub.log.push(format!("{method} /{}", rest.split('/').take(2).collect::<Vec<_>>().join("/")));
    let known = token.as_ref().map(|t| hub.repos.values().any(|r| r.tokens.contains_key(t)));
    if known == Some(false) {
        return say(401, "Bad credentials");
    }
    let Some(r) = hub.repos.get_mut(&name) else { return say(404, "Not Found") };
    let may_write = token.as_ref().and_then(|t| r.tokens.get(t).copied());
    if r.private && may_write.is_none() {
        return say(404, "Not Found");
    }
    if method != "GET" && may_write != Some(true) {
        return say(403, "Resource not accessible by personal access token");
    }
    let parts: Vec<&str> = rest.split('/').collect();
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let ok = |v: Value| (200, v.to_string());
    match (method, parts.as_slice()) {
        ("GET", [""]) => ok(json!({ "full_name": name, "private": r.private, "default_branch": "main" })),
        ("GET", ["contents", path @ ..]) => match r.files().get(&path.join("/")) {
            Some(sha) if raw => (200, r.blobs[sha].clone()),
            Some(sha) => ok(json!({ "sha": sha })),
            None => say(404, "Not Found"),
        },
        ("PUT", ["contents", path @ ..]) => {
            r.put(&path.join("/"), &from_base64(&text(&body["content"])));
            (201, "{}".into())
        }
        (_, ["git", ..]) if r.head.is_none() => say(409, "Git Repository is empty."),
        ("GET", ["git", "ref", "heads", "main"]) => ok(json!({ "object": { "sha": r.head } })),
        ("GET", ["git", "commits", sha]) => ok(json!({ "tree": { "sha": r.commits[*sha].0 } })),
        ("GET", ["git", "trees", sha]) => {
            let files = &r.trees[*sha];
            let list: Vec<Value> = files.iter().map(|(p, s)| json!({ "path": p, "type": "blob", "sha": s })).collect();
            ok(json!({ "tree": list, "truncated": false }))
        }
        ("GET", ["git", "blobs", sha]) => (200, r.blobs[*sha].clone()),
        ("POST", ["git", "blobs"]) => ok(json!({ "sha": r.blob(&text(&body["content"])) })),
        ("POST", ["git", "trees"]) => {
            let mut files = r.trees[&text(&body["base_tree"])].clone();
            for e in body["tree"].as_array().into_iter().flatten() {
                match e["content"].as_str() {
                    Some(t) => files.insert(text(&e["path"]), r.blob(t)),
                    None => files.remove(&text(&e["path"])),
                };
            }
            ok(json!({ "sha": r.tree(files) }))
        }
        ("POST", ["git", "commits"]) => {
            let parents = body["parents"].as_array().into_iter().flatten().map(text).collect();
            ok(json!({ "sha": r.commit(text(&body["tree"]), parents) }))
        }
        ("PATCH", ["git", "refs", "heads", "main"]) => {
            let new = text(&body["sha"]);
            if r.commits[&new].1.first() != r.head.as_ref() {
                return say(422, "Update is not a fast forward");
            }
            r.head = Some(new);
            ok(json!({}))
        }
        _ => say(404, "Not Found"),
    }
}

fn from_base64(s: &str) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut out, mut bits, mut n) = (vec![], 0u32, 0);
    for b in s.bytes().filter_map(|b| LETTERS.iter().position(|l| *l == b)) {
        (bits, n) = (bits << 6 | b as u32, n + 6);
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
