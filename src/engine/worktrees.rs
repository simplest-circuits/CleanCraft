//! Old Git worktrees of AI coding tools (section 18).
//!
//! Claude Code, Cursor, Codex, Windsurf and Grok give a session its own Git
//! worktree: a second checkout of the repository with its own build output
//! and packages. Many of them stay behind. This module finds them in the
//! folders those tools use (W-01, W-02), works out which ones hold nothing
//! that would be lost (W-03..W-08) and removes the ones the user picked
//! (W-09..W-11).
//!
//! Git's data is read with `gix`; no program is started, no filter driver
//! of a repository is run, and a scan writes nothing. Branches, commits and
//! the tools' own session logs are never touched.

use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Utc};
use gix::bstr::ByteSlice;
use gix::dir::walk::EmissionMode;
use serde::Serialize;

use super::common::{
    Control, ItemOutcome, Progress, Stage, filetime_days_before, is_drive_path, is_inside,
    normalize_path_text,
};
use super::fsclean::CleanReport;
use super::win;
use super::win::fs::{
    ATTR_DIRECTORY, ATTR_OFFLINE, ATTR_RECALL_ON_DATA_ACCESS, ATTR_RECALL_ON_OPEN,
    ATTR_REPARSE_POINT, DirEntry,
};

/// The name progress reports and statistics use for this feature.
pub const FEATURE: &str = "worktrees";

/// How deep below a search root a project is looked for (W-02).
const SEARCH_DEPTH: usize = 6;
/// How deep the search goes on inside a repository.
const DEPTH_INSIDE_REPOSITORY: usize = 2;
/// How deep below a tool's `worktrees` folder a worktree can lie.
const CONTAINER_DEPTH: usize = 3;
/// How many ignored files and folders are named for one worktree.
const IGNORED_LIMIT: usize = 200;
/// How far a chain of repositories that borrow objects is followed (W-13).
const MAX_ALTERNATES: usize = 5;
/// The end of the name a worktree gets right before it is deleted (W-10).
const REMOVING_SUFFIX: &str = ".cleancraft-removing";

const NOT_LOCAL: u32 = ATTR_OFFLINE | ATTR_RECALL_ON_DATA_ACCESS | ATTR_RECALL_ON_OPEN;

/// A tool that creates worktrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Tool {
    /// Claude Code.
    Claude,
    /// Cursor.
    Cursor,
    /// Codex.
    Codex,
    /// Windsurf.
    Windsurf,
    /// Grok.
    Grok,
}

impl Tool {
    /// All tools.
    pub const ALL: [Tool; 5] = [
        Tool::Claude,
        Tool::Cursor,
        Tool::Codex,
        Tool::Windsurf,
        Tool::Grok,
    ];

    /// The product name.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Claude => "Claude Code",
            Tool::Cursor => "Cursor",
            Tool::Codex => "Codex",
            Tool::Windsurf => "Windsurf",
            Tool::Grok => "Grok",
        }
    }

    /// The folder that holds the tool's `worktrees` folder (W-01).
    fn folder(self) -> &'static str {
        match self {
            Tool::Claude => ".claude",
            Tool::Cursor => ".cursor",
            Tool::Codex => ".codex",
            Tool::Windsurf => ".windsurf",
            Tool::Grok => ".grok",
        }
    }
}

/// Where to look and what counts as old.
pub struct WorktreeEnv {
    /// Folders whose projects are searched: the profile, then the drives.
    pub search_roots: Vec<PathBuf>,
    /// Folders the search never enters. A search root is searched even when
    /// it is listed here.
    pub excluded: Vec<PathBuf>,
    /// `CODEX_HOME`, when it is set.
    pub codex_home: Option<PathBuf>,
    /// Where Git for Windows keeps the settings of its installation; the
    /// first one that exists is read.
    pub git_installation_configs: Vec<PathBuf>,
    /// Git's settings for the whole PC.
    pub git_system_config: Option<PathBuf>,
    /// Whether the user's own Git settings are read. Off in demo mode.
    pub user_git_config: bool,
    /// Days without a change before a worktree counts as old (W-04).
    pub age_days: u32,
    /// The time of the scan.
    pub now: DateTime<Utc>,
}

/// What a found folder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum FolderKind {
    /// A worktree that its repository knows.
    Worktree,
    /// A folder without any content that a tool left behind.
    Empty,
    /// The rest of a worktree whose removal could not be finished (W-10).
    Unfinished,
    /// A folder with content that no repository knows as a worktree.
    Unknown,
}

/// Why a worktree is only shown and cannot be removed (W-03..W-08).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Blocker {
    /// `git worktree lock`; tools do this while a session runs.
    Locked,
    /// Changed within the last days.
    RecentlyUsed,
    /// A merge, rebase, cherry-pick, revert or bisect is under way.
    OperationRunning,
    /// Files that are not committed.
    Changes {
        /// Tracked files that differ from the last commit.
        changed: u64,
        /// New files that Git does not ignore.
        untracked: u64,
    },
    /// Files marked so that Git does not report their changes.
    HiddenFiles,
    /// Commits that no branch or tag holds.
    UnsavedCommits,
    /// References that exist only in this worktree.
    OwnReferences,
    /// Submodules or another repository inside.
    NestedRepository,
    /// Files whose content is not on this disk.
    NotLocal,
    /// No repository knows the folder.
    NotRegistered,
    /// Its repository names files on a server or its files' place itself.
    OutsidePaths,
    /// Something could not be read.
    Unreadable(String),
}

/// One worktree, or a folder left in its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Worktree {
    /// The folder.
    pub path: PathBuf,
    /// The tool in whose folder it lies.
    pub tool: Tool,
    /// What the folder is.
    pub kind: FolderKind,
    /// The main checkout of the repository.
    pub repository: Option<PathBuf>,
    /// The branch that is checked out; `None` for a detached `HEAD`.
    pub branch: Option<String>,
    /// The commit that is checked out.
    pub head: Option<String>,
    /// The latest change to a file or to `HEAD`, as a file time.
    pub last_used: u64,
    /// Bytes of all files inside.
    pub size: u64,
    /// Number of files inside.
    pub files: u64,
    /// Ignored files and folders that go with the worktree (`.env`,
    /// `node_modules\`), at most 200.
    pub ignored: Vec<String>,
    /// Why it cannot be removed; `None` if it can.
    pub blocker: Option<Blocker>,
}

impl Worktree {
    /// True if the user may pick it for removal.
    pub fn removable(&self) -> bool {
        self.blocker.is_none()
    }

    /// The name of the folder.
    pub fn name(&self) -> String {
        file_name(&self.path)
    }

    /// The name of the repository's folder.
    pub fn repository_name(&self) -> Option<String> {
        self.repository.as_deref().map(file_name)
    }
}

/// The result of [`scan_worktrees`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct WorktreeScan {
    /// Everything found, the largest first.
    pub worktrees: Vec<Worktree>,
    /// True if the user stopped the scan.
    pub cancelled: bool,
}

impl WorktreeScan {
    /// Bytes of the worktrees that can be removed.
    pub fn removable_size(&self) -> u64 {
        self.worktrees
            .iter()
            .filter(|w| w.removable())
            .fold(0, |sum, w| sum.saturating_add(w.size))
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

fn normalized(path: &Path) -> String {
    normalize_path_text(&path.to_string_lossy())
}

/// The real location of `path` as a plain drive-letter path. `None` if it
/// does not exist or lies on a network share.
fn real_path(path: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(path).ok()?;
    let text = real.to_string_lossy();
    let plain = text.strip_prefix(r"\\?\").unwrap_or(&text);
    is_drive_path(plain).then(|| PathBuf::from(plain))
}

fn plain_dir(entry: &DirEntry) -> bool {
    entry.is_dir() && !entry.is_reparse() && entry.attributes & NOT_LOCAL == 0
}

fn is_plain_dir(path: &Path) -> bool {
    win::fs::file_info(path).is_ok_and(|info| {
        info.attributes & ATTR_DIRECTORY != 0
            && info.attributes & (ATTR_REPARSE_POINT | NOT_LOCAL) == 0
    })
}

// --- Finding the folders (W-01, W-02) ---------------------------------

/// A tool's `worktrees` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Container {
    tool: Tool,
    path: PathBuf,
}

/// Collects the `worktrees` folders of the tools directly below `dir`.
fn add_containers(dir: &Path, found: &mut Vec<Container>) {
    for tool in Tool::ALL {
        let holder = dir.join(tool.folder());
        if is_plain_dir(&holder) {
            add_container(tool, &holder.join("worktrees"), found);
        }
    }
}

fn add_container(tool: Tool, path: &Path, found: &mut Vec<Container>) {
    if !is_plain_dir(path) {
        return;
    }
    let Some(path) = real_path(path) else {
        return;
    };
    let key = normalized(&path);
    if !found.iter().any(|c| normalized(&c.path) == key) {
        found.push(Container { tool, path });
    }
}

fn searchable(name: &str) -> bool {
    !name.starts_with('.') && !name.starts_with('$') && !name.eq_ignore_ascii_case("node_modules")
}

/// W-02: the `worktrees` folders of the tools in the profile and in the
/// projects below the search roots.
fn find_containers(env: &WorktreeEnv, control: &mut Control<'_>) -> Vec<Container> {
    let mut found = Vec::new();
    if let Some(home) = &env.codex_home {
        add_container(Tool::Codex, &home.join("worktrees"), &mut found);
    }
    let excluded: BTreeSet<String> = env.excluded.iter().map(|p| normalized(p)).collect();
    for root in &env.search_roots {
        if !is_plain_dir(root) {
            continue;
        }
        let mut stack = vec![(root.clone(), SEARCH_DEPTH)];
        while let Some((dir, depth)) = stack.pop() {
            if control.cancelled() {
                return found;
            }
            let Ok(entries) = win::fs::read_dir(&dir) else {
                continue;
            };
            add_containers(&dir, &mut found);
            // A tool's folder lies at the top of a repository, so there is
            // no need to walk through its sources. A search root can be a
            // repository itself (settings files kept in Git).
            let repository = &dir != root && entries.iter().any(|e| e.name == ".git");
            let below = if repository {
                depth.min(DEPTH_INSIDE_REPOSITORY)
            } else {
                depth
            };
            if below == 0 {
                continue;
            }
            for entry in entries.iter().filter(|e| plain_dir(e)) {
                if !searchable(&entry.name.to_string_lossy()) {
                    continue;
                }
                let path = dir.join(&entry.name);
                if !excluded.contains(&normalized(&path)) {
                    stack.push((path, below - 1));
                }
            }
        }
    }
    found
}

/// A folder that has to be examined.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    tool: Tool,
    path: PathBuf,
}

/// Looks for worktrees in `dir`. Returns false if there is none in it, so
/// that the caller can tell a leftover from a folder that groups worktrees.
fn visit(tool: Tool, dir: &Path, depth: usize, found: &mut Vec<Candidate>) -> bool {
    let Ok(entries) = win::fs::read_dir(dir) else {
        return false;
    };
    if entries.iter().any(|e| e.name == ".git") {
        found.push(Candidate {
            tool,
            path: dir.to_path_buf(),
        });
        return true;
    }
    if depth == 0 {
        return false;
    }
    let mut leftovers = Vec::new();
    let mut any = false;
    for entry in entries.iter().filter(|e| plain_dir(e)) {
        let path = dir.join(&entry.name);
        if visit(tool, &path, depth - 1, found) {
            any = true;
        } else {
            leftovers.push(path);
        }
    }
    if any {
        found.extend(leftovers.into_iter().map(|path| Candidate { tool, path }));
    }
    any
}

fn find_candidates(env: &WorktreeEnv, control: &mut Control<'_>) -> Vec<Candidate> {
    let mut containers = find_containers(env, control);
    let mut found: Vec<Candidate> = Vec::new();
    let mut next = 0;
    while let Some(container) = containers.get(next).cloned() {
        next += 1;
        let Ok(entries) = win::fs::read_dir(&container.path) else {
            continue;
        };
        for entry in entries.iter().filter(|e| plain_dir(e)) {
            let path = container.path.join(&entry.name);
            let before = found.len();
            if !visit(container.tool, &path, CONTAINER_DEPTH - 1, &mut found) {
                found.push(Candidate {
                    tool: container.tool,
                    path,
                });
            }
            // A session can start sessions of its own inside its worktree.
            for candidate in found.iter().skip(before) {
                add_containers(&candidate.path, &mut containers);
            }
        }
    }
    found
}

/// The tool in whose `worktrees` folder `path` lies (W-01). `path` must be
/// spelled as it really is on the disk.
fn tool_of(env: &WorktreeEnv, path: &Path) -> Option<Tool> {
    let codex_home = env
        .codex_home
        .as_ref()
        .and_then(|home| real_path(&home.join("worktrees")))
        .map(|dir| normalized(&dir));
    path.ancestors()
        .skip(1)
        .take(CONTAINER_DEPTH)
        .find_map(|dir| {
            if codex_home.as_ref() == Some(&normalized(dir)) {
                return Some(Tool::Codex);
            }
            if !file_name(dir).eq_ignore_ascii_case("worktrees") {
                return None;
            }
            let holder = file_name(dir.parent()?);
            Tool::ALL
                .into_iter()
                .find(|tool| tool.folder().eq_ignore_ascii_case(&holder))
        })
}

// --- Examining one folder (W-03..W-08) --------------------------------

/// What a walk through the whole folder found.
#[derive(Debug, Default)]
struct Measure {
    size: u64,
    files: u64,
    /// Folders, links and placeholders.
    others: u64,
    latest: u64,
    nested_repository: bool,
    not_local: bool,
    error: Option<u32>,
}

/// Measures `dir`. Links and junctions are counted as links; what they
/// point to is not looked at.
fn measure(dir: &Path) -> Measure {
    let mut m = Measure::default();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = match win::fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(code) => {
                m.error.get_or_insert(code);
                continue;
            }
        };
        let top = current == dir;
        for entry in entries {
            m.latest = m.latest.max(entry.last_write);
            if !top && entry.name == ".git" {
                m.nested_repository = true;
            }
            let path = current.join(&entry.name);
            if entry.is_reparse() {
                // A link or junction is removed as a link. Every other
                // reparse point stands for data that is somewhere else.
                let link = std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_symlink());
                m.not_local |= !link;
                m.others += 1;
            } else if entry.attributes & NOT_LOCAL != 0 {
                m.not_local = true;
                m.others += 1;
            } else if entry.is_dir() {
                m.others += 1;
                stack.push(path);
            } else {
                m.files += 1;
                m.size = m.size.saturating_add(entry.size);
            }
        }
    }
    m
}

/// The two sides of a linked worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Registration {
    /// `<repository>\.git\worktrees\<id>`.
    git_dir: PathBuf,
    /// `<repository>\.git`.
    common_dir: PathBuf,
}

/// Reads a one-line file of Git's that holds a path, relative to `base`.
fn read_path_file(file: &Path, prefix: &str, base: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(file).ok()?;
    let text = text.strip_prefix(prefix)?.trim();
    if text.is_empty() || text.contains('\n') {
        return None;
    }
    real_path(&local_path(base, text)?)
}

/// W-13: `text` from a repository as a path below `base`, if it lies on a
/// fixed drive of this PC and no link is on the way. Decided from the text
/// and from the outside in, so that a repository cannot make Windows
/// contact a server and sign in there.
fn local_path(base: &Path, text: &str) -> Option<PathBuf> {
    let joined = base.join(text.replace('/', "\\"));
    let joined_text = joined.to_str()?;
    if !is_drive_path(joined_text) || joined_text.contains('\0') {
        return None;
    }
    if win::fs::drive_type(joined_text.get(..3)?) != win::fs::DRIVE_FIXED {
        return None;
    }
    let mut path = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::ParentDir => {
                path.pop();
            }
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir => path.push(part),
            Component::Normal(_) => {
                path.push(part);
                let link = win::fs::file_info(&path)
                    .is_ok_and(|info| info.attributes & ATTR_REPARSE_POINT != 0);
                if link {
                    return None;
                }
            }
        }
    }
    Some(path)
}

/// W-13: true if everything a repository names outside itself is on this
/// PC. Asked before the repository is opened.
fn names_only_local_paths(registered: &Registration) -> bool {
    let configs = [
        registered.common_dir.join("config"),
        registered.git_dir.join("config.worktree"),
    ];
    for file in configs {
        if win::fs::file_info(&file).is_err() {
            continue;
        }
        let Ok(config) =
            gix::config::File::from_path_no_includes(file.clone(), gix::config::Source::Local)
        else {
            return false;
        };
        // Another place for the files makes the comparison meaningless.
        if config.string("core.worktree").is_some() {
            return false;
        }
        for key in ["core.excludesFile", "core.attributesFile"] {
            // Only a plain path from the drive on is understood here as Git
            // understands it. `~`, `%(prefix)` and `:(optional)` are
            // expanded and can then lead to a server.
            let foreign = config.strings(key).into_iter().flatten().any(|value| {
                let value = value.to_string().replace('/', "\\");
                !is_drive_path(&value) || local_path(&registered.common_dir, &value).is_none()
            });
            if foreign {
                return false;
            }
        }
    }
    has_only_local_alternates(&registered.common_dir.join("objects"), 0)
}

/// The object folders a repository borrows from (`info/alternates`), and
/// those they borrow from in turn.
fn has_only_local_alternates(objects: &Path, depth: usize) -> bool {
    let file = objects.join("info").join("alternates");
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
    };
    depth < MAX_ALTERNATES
        && text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .all(|line| {
                // A quoted line is a path with special characters.
                !line.starts_with('"')
                    && local_path(objects, line)
                        .is_some_and(|other| has_only_local_alternates(&other, depth + 1))
            })
}

/// W-03: the repository that knows `worktree`. Both sides must name each
/// other: the `.git` file of the worktree names a folder
/// `<repository>\.git\worktrees\<id>`, and that folder's `gitdir` file
/// names the worktree.
fn registration(worktree: &Path) -> Option<Registration> {
    let link = worktree.join(".git");
    let is_file = win::fs::file_info(&link)
        .is_ok_and(|info| info.attributes & (ATTR_DIRECTORY | ATTR_REPARSE_POINT | NOT_LOCAL) == 0);
    if !is_file {
        return None;
    }
    let git_dir = read_path_file(&link, "gitdir:", worktree)?;
    let worktrees = git_dir.parent()?;
    let common_dir = worktrees.parent()?.to_path_buf();
    let back = read_path_file(&git_dir.join("gitdir"), "", &git_dir)?;
    let common = read_path_file(&git_dir.join("commondir"), "", &git_dir)?;
    (file_name(worktrees).eq_ignore_ascii_case("worktrees")
        && normalized(&back) == normalized(&link)
        && normalized(&common) == normalized(&common_dir))
    .then_some(Registration {
        git_dir,
        common_dir,
    })
}

/// The latest change to `HEAD`. The index is left out on purpose: every
/// `git status` may rewrite it.
fn head_changed(git_dir: &Path) -> u64 {
    ["HEAD", r"logs\HEAD"]
        .iter()
        .filter_map(|name| win::fs::file_info(&git_dir.join(name)).ok())
        .map(|info| info.last_write)
        .max()
        .unwrap_or(0)
}

/// True if `dir` holds a file at any depth, or cannot be read.
fn has_files(dir: &Path) -> bool {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        match win::fs::read_dir(&current) {
            Ok(entries) => {
                for entry in entries {
                    if !entry.is_dir() || entry.is_reparse() {
                        return true;
                    }
                    stack.push(current.join(&entry.name));
                }
            }
            Err(win::ERROR_FILE_NOT_FOUND | win::ERROR_PATH_NOT_FOUND) => {}
            Err(_) => return true,
        }
    }
    false
}

/// What Git knows about a worktree.
#[derive(Debug, Default)]
struct GitFacts {
    branch: Option<String>,
    head: Option<String>,
    ignored: Vec<String>,
    blocker: Option<Blocker>,
}

/// Opens the repository of a worktree for reading. Git's own settings come
/// from the files named in `env`, so that `gix` never has to ask `git.exe`
/// where they are.
fn open(env: &WorktreeEnv, worktree: &Path) -> gix::Result<gix::Repository> {
    let installation = env.git_installation_configs.iter().find(|p| p.is_file());
    let system = env.git_system_config.as_ref().filter(|p| p.is_file());
    let mut permissions = gix::open::Permissions::isolated();
    permissions.config.git_binary = installation.is_some();
    permissions.config.system = system.is_some();
    if env.user_git_config {
        permissions.env.home = gix::sec::Permission::Allow;
        permissions.config.user = true;
        permissions.config.git = true;
        permissions.attributes.git = true;
    }
    // Like Git itself: nothing is read from a repository that belongs to
    // another account.
    let mut options = gix::open::Options::default()
        .permissions(permissions)
        .bail_if_untrusted(true);
    if let Some(path) = installation {
        options = options.git_installation_config_path(path);
    }
    if let Some(path) = system {
        options = options.system_config_path(path);
    }
    let mut repo = gix::open_opts(worktree, options)?;
    // A filter driver is a program that the settings name. Without its
    // section none is started; a file it would have converted then counts as
    // changed, unless its size and time say that it is not.
    let mut config = repo.config_snapshot_mut();
    let filters: Vec<_> = config
        .sections_and_ids_by_name("filter")
        .into_iter()
        .flatten()
        .map(|(_, id)| id)
        .collect();
    for id in filters {
        config.remove_section_by_id(id);
    }
    config.commit()?;
    Ok(repo)
}

/// W-07: true if a branch, remote branch, tag or other shared reference
/// leads to `head`.
fn is_kept(repo: &gix::Repository, head: gix::ObjectId) -> gix::Result<bool> {
    let mut tips = BTreeSet::new();
    for reference in repo.references()?.all()? {
        let Ok(mut reference) = reference else {
            continue;
        };
        // A reference that leads nowhere keeps nothing.
        if let Ok(commit) = reference.peel_to_commit() {
            tips.insert(commit.id);
        }
    }
    if tips.contains(&head) {
        return Ok(true);
    }
    // No commit that is older than `head` can lead to it. Wrong clocks make
    // the answer "not kept", which is the safe one.
    let seconds = repo.find_commit(head)?.time()?.seconds;
    let walk = repo
        .rev_walk(tips)
        .sorting(gix::revision::walk::Sorting::ByCommitTimeCutoff {
            order: gix::traverse::commit::simple::CommitTimeOrder::NewestFirst,
            seconds,
        })
        .all()?;
    for commit in walk {
        if commit?.id == head {
            return Ok(true);
        }
    }
    Ok(false)
}

/// W-06: files whose changes Git would not report.
fn has_hidden_files(index: &gix::index::State, worktree: &Path) -> bool {
    use gix::index::entry::Flags;
    index.entries().iter().any(|entry| {
        entry.flags.contains(Flags::ASSUME_VALID)
            || (entry.flags.contains(Flags::SKIP_WORKTREE)
                && gix::path::from_bstr(entry.path(index))
                    .map_or(true, |path| worktree.join(path).symlink_metadata().is_ok()))
    })
}

fn git_facts(env: &WorktreeEnv, worktree: &Path, stop: &dyn Fn() -> bool) -> gix::Result<GitFacts> {
    let mut repo = open(env, worktree)?;
    repo.object_cache_size_if_unset(4 * 1024 * 1024);
    let mut facts = GitFacts::default();
    let head = repo.head_id()?.detach();
    facts.head = Some(head.to_string());
    facts.branch = repo.head_name()?.map(|name| name.shorten().to_string());

    // `core.worktree` can send Git to another folder.
    let own_folder = repo
        .workdir()
        .and_then(real_path)
        .is_some_and(|dir| normalized(&dir) == normalized(worktree));
    if !own_folder {
        facts.blocker = Some(Blocker::NotRegistered);
        return Ok(facts);
    }
    if repo.state().is_some() {
        facts.blocker = Some(Blocker::OperationRunning);
        return Ok(facts);
    }
    let index = repo.index_or_empty()?;
    let submodule = index
        .entries()
        .iter()
        .any(|entry| entry.mode == gix::index::entry::Mode::COMMIT);
    if submodule {
        facts.blocker = Some(Blocker::NestedRepository);
        return Ok(facts);
    }
    if has_hidden_files(&index, worktree) {
        facts.blocker = Some(Blocker::HiddenFiles);
        return Ok(facts);
    }

    // W-05. `write_changes` is never called, so the index stays as it is.
    // The directory walk is set up here and not left to the repository's
    // settings: with `status.showUntrackedFiles=no` there would be none, and
    // new files would go unnoticed.
    let (mut changed, mut untracked) = (0u64, 0u64);
    let walk = repo
        .dirwalk_options()?
        .emit_untracked(EmissionMode::CollapseDirectory)
        .emit_ignored(Some(EmissionMode::CollapseDirectory))
        .symlinks_to_directories_are_ignored_like_directories(true);
    let status = repo
        .status(gix::progress::Discard)?
        .index_worktree_options_mut(|options| options.dirwalk_options = Some(walk))
        .index_worktree_rewrites(None)
        .tree_index_track_renames(gix::status::tree_index::TrackRenames::Disabled)
        .into_iter(None)?;
    for item in status {
        if stop() {
            break;
        }
        match item? {
            gix::status::Item::IndexWorktree(
                gix::status::index_worktree::Item::DirectoryContents { entry, .. },
            ) => match entry.status {
                gix::dir::entry::Status::Ignored(_) => {
                    if facts.ignored.len() < IGNORED_LIMIT {
                        let mut name = entry.rela_path.to_str_lossy().replace('/', "\\");
                        if entry.disk_kind.is_some_and(|kind| kind.is_dir()) {
                            name.push('\\');
                        }
                        facts.ignored.push(name);
                    }
                }
                _ => untracked += 1,
            },
            _ => changed += 1,
        }
    }
    facts.ignored.sort_unstable();
    if changed > 0 || untracked > 0 {
        facts.blocker = Some(Blocker::Changes { changed, untracked });
    } else if facts.branch.is_none() && !is_kept(&repo, head)? {
        facts.blocker = Some(Blocker::UnsavedCommits);
    }
    Ok(facts)
}

/// Examines one folder. `path` must be its real location. The answer is
/// incomplete once `stop` has said true.
fn examine(env: &WorktreeEnv, tool: Tool, path: &Path, stop: &dyn Fn() -> bool) -> Worktree {
    let measured = measure(path);
    let mut worktree = Worktree {
        path: path.to_path_buf(),
        tool,
        kind: FolderKind::Unknown,
        repository: None,
        branch: None,
        head: None,
        last_used: measured.latest,
        size: measured.size,
        files: measured.files,
        ignored: Vec::new(),
        blocker: None,
    };
    if let Some(code) = measured.error {
        worktree.blocker = Some(Blocker::Unreadable(format!("Windows error {code}")));
        return worktree;
    }
    let old_enough = filetime_days_before(env.now, env.age_days);
    if measured.files == 0 && measured.others == 0 {
        worktree.kind = FolderKind::Empty;
        worktree.last_used = win::fs::file_info(path).map_or(u64::MAX, |info| info.last_write);
        // A tool may be about to fill a new folder.
        if worktree.last_used >= old_enough {
            worktree.blocker = Some(Blocker::RecentlyUsed);
        }
        return worktree;
    }
    let Some(registered) = registration(path) else {
        if file_name(path).ends_with(REMOVING_SUFFIX) {
            worktree.kind = FolderKind::Unfinished;
            worktree.blocker = measured.not_local.then_some(Blocker::NotLocal);
        } else {
            worktree.blocker = Some(Blocker::NotRegistered);
        }
        return worktree;
    };
    worktree.kind = FolderKind::Worktree;
    // The folder of a bare repository is the repository itself.
    worktree.repository = if file_name(&registered.common_dir).eq_ignore_ascii_case(".git") {
        registered.common_dir.parent().map(Path::to_path_buf)
    } else {
        Some(registered.common_dir.clone())
    };
    worktree.last_used = measured.latest.max(head_changed(&registered.git_dir));
    // The branch is shown for every worktree, also for one that is not
    // examined further.
    if let Ok(head) = std::fs::read_to_string(registered.git_dir.join("HEAD")) {
        worktree.branch = head
            .trim()
            .strip_prefix("ref: refs/heads/")
            .map(str::to_owned);
    }
    // The cheap questions first.
    worktree.blocker = if registered.git_dir.join("locked").exists() {
        Some(Blocker::Locked)
    } else if worktree.last_used >= old_enough {
        Some(Blocker::RecentlyUsed)
    } else if measured.not_local {
        Some(Blocker::NotLocal)
    } else if measured.nested_repository || registered.git_dir.join("modules").exists() {
        Some(Blocker::NestedRepository)
    } else if has_files(&registered.git_dir.join("refs")) {
        Some(Blocker::OwnReferences)
    } else {
        None
    };
    if worktree.blocker.is_some() {
        return worktree;
    }
    if !names_only_local_paths(&registered) {
        worktree.blocker = Some(Blocker::OutsidePaths);
        return worktree;
    }
    match git_facts(env, path, stop) {
        Ok(facts) => {
            worktree.branch = facts.branch;
            worktree.head = facts.head;
            worktree.ignored = facts.ignored;
            worktree.blocker = facts.blocker;
        }
        Err(error) => worktree.blocker = Some(Blocker::Unreadable(error.to_string())),
    }
    worktree
}

/// Finds the worktrees of the AI coding tools and works out which ones can
/// go. Reads only (G-02).
pub fn scan_worktrees(env: &WorktreeEnv, control: &mut Control<'_>) -> WorktreeScan {
    control.report(&Progress::items(Stage::Scanning, FEATURE, 0, None));
    let candidates = find_candidates(env, control);
    let total = candidates.len() as u64;
    let mut scan = WorktreeScan::default();
    for (done, candidate) in candidates.iter().enumerate() {
        if control.cancelled() {
            break;
        }
        control.report(&Progress::items(
            Stage::Scanning,
            FEATURE,
            done as u64,
            Some(total),
        ));
        let found = examine(env, candidate.tool, &candidate.path, &|| {
            control.cancelled()
        });
        // A check that was cut short says nothing.
        if !control.cancelled() {
            scan.worktrees.push(found);
        }
    }
    scan.cancelled = control.cancelled();
    scan.worktrees
        .sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    scan
}

// --- Removing (W-09..W-11) --------------------------------------------

/// Deletes a folder with everything in it. The standard library works
/// through handles, removes links as links and never follows one.
fn delete_folder(path: &Path) -> Result<(), u32> {
    // Without the length limit of ordinary paths (G-11).
    let long = PathBuf::from(format!(r"\\?\{}", path.to_string_lossy()));
    let mut attempts = 0;
    loop {
        match std::fs::remove_dir_all(&long) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            // A virus scanner or the search index can hold a file for a
            // moment.
            Err(_) if attempts < 3 => {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(e) => return Err(e.raw_os_error().map_or(0, i32::cast_unsigned)),
        }
    }
}

/// A free name next to `path` for the time of its removal.
fn removal_name(path: &Path) -> Option<PathBuf> {
    let name = file_name(path);
    (0..100)
        .map(|n| {
            let number = if n == 0 {
                String::new()
            } else {
                format!(".{n}")
            };
            path.with_file_name(format!("{name}{number}{REMOVING_SUFFIX}"))
        })
        .find(|candidate| candidate.symlink_metadata().is_err())
}

/// The folders above something that is being removed; see [`hold_parents`].
struct Held {
    /// Goes first, so that the folders are free only after it.
    _marker: Option<File>,
    _folders: Vec<File>,
}

/// Holds every folder above `path` in its place until the value is dropped,
/// so that `path` keeps its meaning between a check and the deletion:
/// without this, another program could put a link in the way and have
/// CleanCraft, which often runs with administrator rights, delete something
/// else.
///
/// Two things are needed. An open folder cannot be renamed, deleted or
/// replaced. But an empty one can be turned into a link while it is open;
/// so a file of CleanCraft's own, which nobody else can open and which
/// Windows deletes with its handle, keeps the innermost folder from getting
/// empty. The others hold the next one.
fn hold_parents(path: &Path) -> Result<Held, ItemOutcome> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    const FILE_LIST_DIRECTORY: u32 = 0x1;
    const DELETE: u32 = 0x0001_0000;
    const SHARE_READ_WRITE: u32 = 0x1 | 0x2;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    let failed = |e: std::io::Error| {
        ItemOutcome::from_delete_error(e.raw_os_error().map_or(0, i32::cast_unsigned))
    };
    let is_plain = |folder: &File| {
        folder.metadata().is_ok_and(|meta| {
            meta.file_attributes() & (ATTR_DIRECTORY | ATTR_REPARSE_POINT) == ATTR_DIRECTORY
        })
    };
    let mut parents: Vec<&Path> = path.ancestors().skip(1).collect();
    // The root of the drive cannot be replaced.
    parents.pop();
    let mut folders = Vec::new();
    // From the outside in: what is held already cannot move any more.
    for parent in parents.iter().rev() {
        let folder = std::fs::OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY)
            .share_mode(SHARE_READ_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(format!(r"\\?\{}", parent.to_string_lossy()))
            .map_err(failed)?;
        if !is_plain(&folder) {
            return Err(ItemOutcome::SkippedChanged);
        }
        folders.push(folder);
    }
    let Some(innermost) = parents.first() else {
        return Ok(Held {
            _marker: None,
            _folders: folders,
        });
    };
    let mut number = [0; 16];
    win::random::fill_random(&mut number).map_err(ItemOutcome::Failed)?;
    let place = innermost.join(format!(
        "cleancraft-{:032x}.tmp",
        u128::from_le_bytes(number)
    ));
    let marker = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .access_mode(win::fs::GENERIC_WRITE | DELETE)
        .share_mode(win::fs::SHARE_NONE)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(format!(r"\\?\{}", place.to_string_lossy()))
        .map_err(failed)?;
    // From here on none of the folders can become a link. Did one before,
    // the file lies elsewhere now.
    let real = win::fs::final_path(&marker).map_err(ItemOutcome::from_delete_error)?;
    if normalized(&real) != normalized(&place) || !folders.iter().all(is_plain) {
        return Err(ItemOutcome::SkippedChanged);
    }
    Ok(Held {
        _marker: Some(marker),
        _folders: folders,
    })
}

/// W-10: takes the worktree out of the tool's sight, then out of the
/// repository's list, then off the disk. The folders above `path` are held
/// by the caller.
fn remove_registered(path: &Path) -> ItemOutcome {
    let Some(registered) = registration(path) else {
        return ItemOutcome::SkippedChanged;
    };
    let held = match hold_parents(&registered.git_dir) {
        Ok(held) => held,
        Err(outcome) => return outcome,
    };
    // Now that nothing on the way can change: is it still the same entry?
    if registration(path).as_ref() != Some(&registered) || !is_plain_dir(&registered.git_dir) {
        return ItemOutcome::SkippedChanged;
    }
    // The repository must not lie inside the worktree.
    if is_inside(&normalized(&registered.common_dir), &normalized(path)) {
        return ItemOutcome::SkippedChanged;
    }
    let Some(aside) = removal_name(path) else {
        return ItemOutcome::Failed(win::ERROR_ACCESS_DENIED);
    };
    // Windows refuses this while a program works in the folder. Then
    // nothing has changed yet.
    match win::fs::move_file(path, &aside, 0) {
        Ok(()) => {}
        Err(win::ERROR_ACCESS_DENIED | win::ERROR_SHARING_VIOLATION) => {
            return ItemOutcome::SkippedInUse;
        }
        Err(code) => return ItemOutcome::from_delete_error(code),
    }
    if let Err(code) = delete_folder(&registered.git_dir) {
        // Back to where it was; nothing was deleted from the folder itself.
        let _ = win::fs::move_file(&aside, path, 0);
        return ItemOutcome::from_delete_error(code);
    }
    // Git removes the list's folder with the last entry; this only works
    // when it is empty.
    drop(held);
    if let Some(list) = registered.git_dir.parent() {
        let _ = win::fs::remove_dir(list);
    }
    match delete_folder(&aside) {
        Ok(()) => ItemOutcome::Removed,
        Err(code) => ItemOutcome::from_delete_error(code),
    }
}

fn remove_one(env: &WorktreeEnv, item: &Worktree) -> (u64, ItemOutcome) {
    let _held = match hold_parents(&item.path) {
        Ok(held) => held,
        Err(outcome) => return (item.size, outcome),
    };
    // The folder must still be where the scan saw it, without a link on
    // the way, and in a folder that belongs to one of the tools.
    let in_place = is_plain_dir(&item.path)
        && real_path(&item.path).is_some_and(|real| normalized(&real) == normalized(&item.path));
    if !in_place || tool_of(env, &item.path) != Some(item.tool) {
        return (item.size, ItemOutcome::SkippedChanged);
    }
    // W-09: everything is checked once more (G-19).
    let current = examine(env, item.tool, &item.path, &|| false);
    let unchanged = current.removable()
        && current.kind == item.kind
        && current.head == item.head
        && current.branch == item.branch
        && current.ignored == item.ignored;
    if !unchanged {
        return (item.size, ItemOutcome::SkippedChanged);
    }
    let outcome = match item.kind {
        FolderKind::Worktree => remove_registered(&item.path),
        // Works only while the folder is empty.
        FolderKind::Empty => match win::fs::remove_dir(&item.path) {
            Ok(()) => ItemOutcome::Removed,
            Err(code) => ItemOutcome::from_delete_error(code),
        },
        FolderKind::Unfinished => match delete_folder(&item.path) {
            Ok(()) => ItemOutcome::Removed,
            Err(code) => ItemOutcome::from_delete_error(code),
        },
        FolderKind::Unknown => ItemOutcome::SkippedChanged,
    };
    (current.size, outcome)
}

/// Removes the picked worktrees for good. Each one is checked again right
/// before; a failure never stops the run (G-20), and Cancel takes effect
/// between two worktrees (G-21).
pub fn remove_worktrees(
    env: &WorktreeEnv,
    items: &[Worktree],
    control: &mut Control<'_>,
) -> CleanReport {
    let mut report = CleanReport::default();
    let total = items.len() as u64;
    for (done, item) in items.iter().enumerate() {
        if control.cancelled() {
            report.cancelled = true;
            break;
        }
        control.report(&Progress::items(
            Stage::Cleaning,
            FEATURE,
            done as u64,
            Some(total),
        ));
        let (size, outcome) = remove_one(env, item);
        report.push(item.path.to_string_lossy().into_owned(), size, outcome);
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::{TempDir, age, make_junction, with_control, write_file};
    use std::process::Command;

    /// A repository made by the real Git, and an environment that searches
    /// only the fixture and reads no Git settings of this PC.
    struct Fixture {
        tmp: TempDir,
        repo: PathBuf,
        now: DateTime<Utc>,
    }

    /// Runs `git` with settings of its own only. Returns what it printed.
    fn git(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(["-c", "user.name=Demo", "-c", "user.email=demo@example.com"])
            .args(["-c", "core.autocrlf=false"])
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "NUL")
            .output()
            .expect("the tests need Git");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    impl Fixture {
        fn new() -> Fixture {
            let tmp = TempDir::new("worktrees");
            let repo = tmp.path().join("projects").join("shop");
            std::fs::create_dir_all(&repo).expect("folder");
            git(&repo, &["init", "-q", "-b", "main"]);
            write_file(&repo.join(".gitignore"), b"node_modules/\n.env\n");
            write_file(&repo.join("src").join("main.txt"), b"one\ntwo\n");
            git(&repo, &["add", "."]);
            git(&repo, &["commit", "-q", "-m", "first"]);
            Fixture {
                tmp,
                repo,
                now: Utc::now(),
            }
        }

        fn env(&self) -> WorktreeEnv {
            WorktreeEnv {
                search_roots: vec![self.tmp.path().to_path_buf()],
                excluded: Vec::new(),
                codex_home: None,
                git_installation_configs: Vec::new(),
                git_system_config: None,
                user_git_config: false,
                age_days: 14,
                now: self.now,
            }
        }

        fn claude(&self, name: &str) -> PathBuf {
            self.repo.join(".claude").join("worktrees").join(name)
        }

        /// A worktree in Claude's folder on a branch of its own.
        fn add(&self, name: &str) -> PathBuf {
            let path = self.claude(name);
            git(
                &self.repo,
                &["worktree", "add", "-q", "-b", name, &path.to_string_lossy()],
            );
            path
        }

        fn scan(&self) -> Vec<Worktree> {
            with_control(|control| scan_worktrees(&self.env(), control)).worktrees
        }

        fn only(&self) -> Worktree {
            let found = self.scan();
            assert_eq!(found.len(), 1, "{found:?}");
            found.into_iter().next().expect("one")
        }

        fn remove(&self, items: &[Worktree]) -> CleanReport {
            with_control(|control| remove_worktrees(&self.env(), items, control))
        }

        fn listed(&self, name: &str) -> bool {
            git(&self.repo, &["worktree", "list"]).contains(name)
        }

        /// Makes the worktree look `days` days old.
        fn age(&self, worktree: &Path, days: i64) {
            if let Some(found) = registration(worktree) {
                for name in ["HEAD", r"logs\HEAD"] {
                    let file = found.git_dir.join(name);
                    if file.exists() {
                        age(&file, self.now, days);
                    }
                }
            }
            age_tree(worktree, self.now, days);
        }
    }

    fn age_tree(dir: &Path, now: DateTime<Utc>, days: i64) {
        for entry in win::fs::read_dir(dir).expect("list") {
            let path = dir.join(&entry.name);
            if entry.is_reparse() {
                continue;
            }
            if entry.is_dir() {
                age_tree(&path, now, days);
            } else {
                age(&path, now, days);
            }
        }
        age(dir, now, days);
    }

    #[test]
    fn w10_an_old_clean_worktree_goes_and_its_branch_stays() {
        let f = Fixture::new();
        let path = f.add("old-session");
        write_file(&path.join(".env"), b"KEY=1\n");
        write_file(
            &path.join("node_modules").join("a").join("b.js"),
            &[7; 5000],
        );
        // A commit that exists only on the session's branch.
        write_file(&path.join("src").join("more.txt"), b"three\n");
        git(&path, &["add", "."]);
        git(&path, &["commit", "-q", "-m", "second"]);
        let commit = git(&path, &["rev-parse", "HEAD"]);
        f.age(&path, 30);

        let found = f.only();
        assert_eq!(found.blocker, None, "{found:?}");
        assert_eq!(found.kind, FolderKind::Worktree);
        assert_eq!(found.tool, Tool::Claude);
        assert_eq!(found.branch.as_deref(), Some("old-session"));
        assert_eq!(found.repository_name().as_deref(), Some("shop"));
        assert_eq!(found.ignored, [".env", r"node_modules\"]);
        assert!(found.size > 5000);

        let report = f.remove(std::slice::from_ref(&found));
        assert_eq!((report.removed, report.skipped), (1, 0), "{report:?}");
        assert_eq!(report.bytes_freed, found.size);
        assert!(!path.exists());
        assert_eq!(
            win::fs::read_dir(&f.claude("")).expect("list").len(),
            0,
            "nothing is left under another name"
        );
        assert!(!f.listed("old-session"));
        assert_eq!(git(&f.repo, &["rev-parse", "old-session"]), commit);
        git(&f.repo, &["fsck", "--strict"]);
        assert_eq!(git(&f.repo, &["status", "--porcelain", "-uno"]), "");
        // The name can be used again.
        git(
            &f.repo,
            &[
                "worktree",
                "add",
                "-q",
                &path.to_string_lossy(),
                "old-session",
            ],
        );
    }

    #[test]
    fn g02_a_scan_writes_nothing() {
        let f = Fixture::new();
        let path = f.add("old-session");
        f.age(&path, 30);
        let git_dir = registration(&path).expect("registered").git_dir;
        let index = std::fs::read(git_dir.join("index")).expect("index");
        let before = win::fs::read_dir(&git_dir).expect("list");
        f.scan();
        assert_eq!(std::fs::read(git_dir.join("index")).expect("index"), index);
        let names = |entries: &[DirEntry]| -> Vec<_> {
            entries
                .iter()
                .map(|e| (e.name.clone(), e.last_write))
                .collect()
        };
        let after = win::fs::read_dir(&git_dir).expect("list");
        assert_eq!(names(&after), names(&before));
    }

    #[test]
    fn w04_w05_recent_changed_and_locked_worktrees_stay() {
        let f = Fixture::new();
        let expect = |path: &Path, blocker: &Blocker| {
            let found = f
                .scan()
                .into_iter()
                .find(|w| w.path == path)
                .expect("found");
            assert_eq!(found.blocker.as_ref(), Some(blocker));
            // Nothing blocked is ever removed, whoever asks for it.
            let mut forced = found;
            forced.blocker = None;
            let report = f.remove(&[forced]);
            assert_eq!(report.removed, 0);
            assert_eq!(report.results[0].outcome, ItemOutcome::SkippedChanged);
            assert!(path.join(".git").exists());
        };

        let path = f.add("recent");
        expect(&path, &Blocker::RecentlyUsed);

        let path = f.add("edited");
        write_file(&path.join("src").join("main.txt"), b"one\nTWO\n");
        f.age(&path, 30);
        let changes = |changed, untracked| Blocker::Changes { changed, untracked };
        expect(&path, &changes(1, 0));

        let path = f.add("new-file");
        write_file(&path.join("notes.txt"), b"mine\n");
        // The user's settings cannot hide new files from the check.
        git(&f.repo, &["config", "status.showUntrackedFiles", "no"]);
        f.age(&path, 30);
        expect(&path, &changes(0, 1));

        let path = f.add("deleted-file");
        std::fs::remove_file(path.join("src").join("main.txt")).expect("delete");
        f.age(&path, 30);
        expect(&path, &changes(1, 0));

        let path = f.add("staged");
        write_file(&path.join("src").join("main.txt"), b"staged\n");
        git(&path, &["add", "."]);
        f.age(&path, 30);
        expect(&path, &changes(1, 0));

        let path = f.add("locked");
        git(&f.repo, &["worktree", "lock", &path.to_string_lossy()]);
        f.age(&path, 30);
        expect(&path, &Blocker::Locked);

        let path = f.add("hidden");
        git(
            &path,
            &["update-index", "--assume-unchanged", "src/main.txt"],
        );
        write_file(&path.join("src").join("main.txt"), b"secretly changed\n");
        f.age(&path, 30);
        expect(&path, &Blocker::HiddenFiles);

        let path = f.add("merging");
        let git_dir = registration(&path).expect("registered").git_dir;
        let head = git(&path, &["rev-parse", "HEAD"]);
        write_file(&git_dir.join("MERGE_HEAD"), head.as_bytes());
        f.age(&path, 30);
        expect(&path, &Blocker::OperationRunning);

        let path = f.add("nested");
        git(&path, &["init", "-q", "node_modules/inner"]);
        f.age(&path, 30);
        expect(&path, &Blocker::NestedRepository);

        let path = f.add("bisecting");
        git(&path, &["update-ref", "refs/worktree/mine", "HEAD"]);
        f.age(&path, 30);
        expect(&path, &Blocker::OwnReferences);
    }

    #[test]
    fn w07_a_detached_head_needs_a_branch_that_holds_its_commit() {
        let f = Fixture::new();
        let base = f.tmp.path().join(r".codex\worktrees");
        let add = |id: &str| {
            let path = base.join(id).join("shop");
            git(
                &f.repo,
                &["worktree", "add", "-q", "--detach", &path.to_string_lossy()],
            );
            path
        };
        let kept = add("a1");
        let behind = add("b2");
        let lost = add("c3");
        for path in [&behind, &lost] {
            write_file(&path.join("extra.txt"), path.to_string_lossy().as_bytes());
            git(path, &["add", "."]);
            git(path, &["commit", "-q", "-m", "on no branch"]);
        }
        // `behind` is held by a tag that is one commit ahead of it.
        let held = git(&behind, &["rev-parse", "HEAD"]);
        let ahead = git(
            &f.repo,
            &["commit-tree", "main^{tree}", "-p", &held, "-m", "ahead"],
        );
        git(&f.repo, &["tag", "ahead", &ahead]);
        // The repository moves on.
        write_file(&f.repo.join("later.txt"), b"later\n");
        git(&f.repo, &["add", "later.txt"]);
        git(&f.repo, &["commit", "-q", "-m", "later"]);
        for path in [&kept, &behind, &lost] {
            f.age(path, 30);
        }

        let found = f.scan();
        let blocker = |path: &PathBuf| {
            let item = found.iter().find(|w| &w.path == path).expect("found");
            assert_eq!((item.tool, &item.branch), (Tool::Codex, &None));
            item.blocker.clone()
        };
        assert_eq!(blocker(&kept), None);
        assert_eq!(blocker(&behind), None);
        assert_eq!(blocker(&lost), Some(Blocker::UnsavedCommits));
    }

    #[test]
    fn w02_all_tools_are_found_and_worktrees_made_by_hand_are_not() {
        let f = Fixture::new();
        let home = f.tmp.path();
        for (path, branch) in [
            (home.join(r".cursor\worktrees\shop\x1"), "cursor"),
            (home.join(r".windsurf\worktrees\shop\x2"), "windsurf"),
            (home.join(r".grok\worktrees\shop\x3"), "grok"),
            (home.join(r"projects\by-hand"), "hand"),
            (f.repo.join(r"worktrees\also-by-hand"), "hand-2"),
        ] {
            git(
                &f.repo,
                &[
                    "worktree",
                    "add",
                    "-q",
                    "-b",
                    branch,
                    &path.to_string_lossy(),
                ],
            );
        }
        f.add("claude");
        // A leftover next to a worktree, and one with something in it.
        std::fs::create_dir_all(home.join(r".cursor\worktrees\shop\gone")).expect("folder");
        write_file(&f.claude("orphan").join("file.txt"), b"x");

        let mut found: Vec<(Tool, String, FolderKind)> = f
            .scan()
            .iter()
            .map(|w| (w.tool, w.name(), w.kind))
            .collect();
        found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let of = |tool, name: &str, kind| (tool, name.to_owned(), kind);
        assert_eq!(
            found,
            [
                of(Tool::Claude, "claude", FolderKind::Worktree),
                of(Tool::Claude, "orphan", FolderKind::Unknown),
                of(Tool::Cursor, "gone", FolderKind::Empty),
                of(Tool::Cursor, "x1", FolderKind::Worktree),
                of(Tool::Windsurf, "x2", FolderKind::Worktree),
                of(Tool::Grok, "x3", FolderKind::Worktree),
            ]
        );
    }

    #[test]
    fn w03_a_folder_that_no_repository_knows_stays_and_an_old_empty_one_goes() {
        let f = Fixture::new();
        let orphan = f.claude("orphan");
        write_file(&orphan.join("file.txt"), b"x");
        // Copied by hand: its `.git` file names a worktree somewhere else.
        let original = f.add("original");
        let copy = f.claude("copy");
        write_file(
            &copy.join(".git"),
            &std::fs::read(original.join(".git")).expect("read"),
        );
        let empty = f.claude("empty");
        std::fs::create_dir_all(&empty).expect("folder");
        for path in [&orphan, &copy, &empty] {
            age_tree(path, f.now, 30);
        }
        let found = f.scan();
        let item = |path: &PathBuf| found.iter().find(|w| &w.path == path).expect("found");
        assert_eq!(item(&orphan).blocker, Some(Blocker::NotRegistered));
        assert_eq!(item(&copy).blocker, Some(Blocker::NotRegistered));
        assert_eq!(item(&empty).kind, FolderKind::Empty);
        assert_eq!(item(&empty).blocker, None);
        assert_eq!(f.remove(&[item(&empty).clone()]).removed, 1);
        assert!(!empty.exists() && orphan.exists() && copy.exists());
    }

    #[test]
    fn g12_links_are_removed_as_links() {
        let f = Fixture::new();
        let shared = f.tmp.path().join("shared-packages");
        write_file(&shared.join("keep.js"), b"keep");
        let path = f.add("linked");
        if !make_junction(&path.join("node_modules"), &shared) {
            return;
        }
        f.age(&path, 30);
        // The junction itself is new.
        let mut env = f.env();
        env.now = f.now + chrono::Duration::days(30);
        let found = with_control(|c| scan_worktrees(&env, c)).worktrees;
        assert_eq!(found[0].blocker, None, "{found:?}");
        assert!(found[0].size < 1000, "the target is not counted");
        let report = with_control(|c| remove_worktrees(&env, &found, c));
        assert_eq!(report.removed, 1, "{report:?}");
        assert!(!path.exists() && shared.join("keep.js").exists());
    }

    #[test]
    fn g12_a_container_that_is_a_link_is_not_searched() {
        let f = Fixture::new();
        let outside = f.tmp.path().join("outside");
        std::fs::create_dir_all(outside.join("empty")).expect("folder");
        std::fs::create_dir_all(f.repo.join(".claude")).expect("folder");
        if make_junction(&f.repo.join(r".claude\worktrees"), &outside) {
            assert_eq!(f.scan(), []);
        }
    }

    #[test]
    fn g19_changes_after_the_scan_are_noticed() {
        let f = Fixture::new();
        let path = f.add("old-session");
        f.age(&path, 30);
        let found = f.only();
        assert_eq!(found.blocker, None);

        write_file(&path.join("late.txt"), b"typed after the scan\n");
        let report = f.remove(std::slice::from_ref(&found));
        assert_eq!(report.results[0].outcome, ItemOutcome::SkippedChanged);
        assert!(path.join("late.txt").exists() && f.listed("old-session"));

        // A folder outside the tools' places is refused.
        std::fs::remove_file(path.join("late.txt")).expect("delete");
        let elsewhere = f.tmp.path().join(r"projects\by-hand");
        git(
            &f.repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "hand",
                &elsewhere.to_string_lossy(),
            ],
        );
        f.age(&elsewhere, 30);
        let mut forged = found;
        forged.path = elsewhere.clone();
        forged.branch = Some(String::from("hand"));
        let report = f.remove(&[forged]);
        assert_eq!(report.results[0].outcome, ItemOutcome::SkippedChanged);
        assert!(elsewhere.exists());
    }

    #[test]
    fn w10_a_worktree_in_use_is_left_as_it_is() {
        let f = Fixture::new();
        let path = f.add("old-session");
        f.age(&path, 30);
        let found = f.only();
        let open = std::fs::File::open(path.join("src").join("main.txt")).expect("open");
        let report = f.remove(std::slice::from_ref(&found));
        assert_eq!(report.results[0].outcome, ItemOutcome::SkippedInUse);
        assert!(path.join("src").join("main.txt").exists() && f.listed("old-session"));
        drop(open);
        assert_eq!(f.remove(&[found]).removed, 1);
    }

    #[test]
    fn w13_a_repository_that_names_a_server_is_not_opened() {
        let f = Fixture::new();
        let path = f.add("old-session");
        f.age(&path, 30);
        assert_eq!(f.only().blocker, None);
        let common = f.repo.join(".git");
        let config = std::fs::read_to_string(common.join("config")).expect("config");
        for line in [
            "excludesFile = //server.invalid/share/ignore",
            r"attributesFile = \\\\server.invalid\\share\\attributes",
            // What Git expands before it opens the file.
            "excludesFile = ~///server.invalid/share/ignore",
            r"excludesFile = ~/\\\\server.invalid\\share\\ignore",
            "excludesFile = ~somebody/ignore",
            "excludesFile = %(prefix)///server.invalid/share/ignore",
            "attributesFile = :(optional)//server.invalid/share/attributes",
            "excludesFile = C:/ignore\n\texcludesFile = //server.invalid/share/ignore",
            "worktree = C:/somewhere/else",
        ] {
            write_file(
                &common.join("config"),
                format!("{config}[core]\n\t{line}\n").as_bytes(),
            );
            assert_eq!(f.only().blocker, Some(Blocker::OutsidePaths), "{line}");
        }
        let ignore = f.tmp.path().to_string_lossy().replace('\\', "/");
        write_file(
            &common.join("config"),
            format!("{config}[core]\n\texcludesFile = {ignore}/ignore\n").as_bytes(),
        );
        assert_eq!(f.only().blocker, None);
        write_file(&common.join("config"), config.as_bytes());
        let alternates = common.join("objects").join("info").join("alternates");
        write_file(&alternates, b"//server.invalid/share/objects\n");
        assert_eq!(f.only().blocker, Some(Blocker::OutsidePaths));
        std::fs::remove_file(&alternates).expect("remove");
        assert_eq!(f.only().blocker, None);
        write_file(
            &path.join(".git"),
            b"gitdir: //server.invalid/share/.git/worktrees/x\n",
        );
        assert_eq!(f.only().blocker, Some(Blocker::NotRegistered));
    }

    #[test]
    fn w13_only_paths_on_this_pc_count_as_local() {
        let f = Fixture::new();
        let base = f.tmp.path();
        assert_eq!(local_path(base, "projects/x/../shop"), Some(f.repo.clone()));
        let link = base.join("link");
        make_junction(&link, &f.repo);
        for text in [
            "link/.git",
            "//server.invalid/share",
            r"\\server.invalid\share",
            r"\\?\UNC\server.invalid\share",
            r"\\.\pipe\x",
        ] {
            assert_eq!(local_path(base, text), None, "{text}");
        }
    }

    #[test]
    fn w13_the_folders_above_cannot_be_swapped_during_a_removal() {
        let f = Fixture::new();
        let path = f.add("old-session");
        let parent = path.parent().expect("parent").to_path_buf();
        let other = parent.with_file_name("elsewhere");
        let held = hold_parents(&path).expect("held");
        assert!(std::fs::rename(&parent, &other).is_err());
        // The worktree itself can still be moved away.
        let aside = path.with_file_name("aside");
        std::fs::rename(&path, &aside).expect("rename");
        std::fs::rename(&aside, &path).expect("rename back");
        drop(held);
        std::fs::rename(&parent, &other).expect("rename");
        make_junction(&parent, &other);
        assert_eq!(hold_parents(&path).err(), Some(ItemOutcome::SkippedChanged));
    }

    #[test]
    fn w13_a_held_folder_cannot_become_a_link_when_it_is_emptied() {
        use crate::engine::win::fs::turn_into_junction;
        const ERROR_DIR_NOT_EMPTY: u32 = 145;
        let tmp = TempDir::new("held");
        let parent = tmp.path().join("worktrees");
        let path = parent.join("old");
        let elsewhere = tmp.path().join("elsewhere");
        write_file(&elsewhere.join("old").join("precious.txt"), b"x");
        std::fs::create_dir_all(&path).expect("create");
        let held = hold_parents(&path).expect("held");
        std::fs::remove_dir(&path).expect("remove");
        assert_eq!(
            turn_into_junction(&parent, &elsewhere),
            Err(ERROR_DIR_NOT_EMPTY)
        );
        let marker = std::fs::read_dir(&parent)
            .expect("list")
            .next()
            .expect("marker")
            .expect("entry");
        assert!(std::fs::remove_file(marker.path()).is_err());
        assert_eq!(delete_folder(&path), Ok(()));
        assert!(elsewhere.join("old").join("precious.txt").exists());
        // Without it the attack works; nothing of it stays behind.
        drop(held);
        assert_eq!(turn_into_junction(&parent, &elsewhere), Ok(()));
        assert!(path.join("precious.txt").exists());
        assert_eq!(hold_parents(&path).err(), Some(ItemOutcome::SkippedChanged));
    }

    #[test]
    fn w13_a_link_in_place_of_the_folder_is_not_followed() {
        let tmp = TempDir::new("link");
        let target = tmp.path().join("target");
        write_file(&target.join("precious.txt"), b"x");
        let link = tmp.path().join("link");
        assert!(make_junction(&link, &target));
        assert_eq!(delete_folder(&link), Ok(()));
        assert!(link.symlink_metadata().is_err());
        assert!(target.join("precious.txt").exists());
    }

    #[test]
    fn w10_the_rest_of_an_unfinished_removal_is_offered_again() {
        let f = Fixture::new();
        let rest = f.claude(&format!("old-session{REMOVING_SUFFIX}"));
        write_file(&rest.join("node_modules").join("a.js"), b"x");
        write_file(&rest.join(".git"), b"gitdir: C:/nowhere/.git/worktrees/x\n");
        let found = f.only();
        assert_eq!(
            (found.kind, &found.blocker),
            (FolderKind::Unfinished, &None)
        );
        assert_eq!(f.remove(&[found]).removed, 1);
        assert!(!rest.exists());
    }

    /// A filter driver is a program named in the settings of a repository.
    /// The scan must not start it, also when it runs with administrator
    /// rights.
    #[test]
    fn no_program_named_by_a_repository_is_started() {
        let f = Fixture::new();
        let trace = f.tmp.path().join("started.txt");
        let command = format!(
            "sh -c 'echo x >> \"{}\"; cat'",
            trace.to_string_lossy().replace('\\', "/")
        );
        write_file(&f.repo.join(".gitattributes"), b"*.txt filter=spy\n");
        git(&f.repo, &["add", ".gitattributes"]);
        git(&f.repo, &["commit", "-q", "-m", "attributes"]);
        let path = f.add("old-session");
        for key in ["clean", "smudge", "process"] {
            git(&f.repo, &["config", &format!("filter.spy.{key}"), &command]);
        }
        git(&f.repo, &["config", "core.fsmonitor", &command]);
        let index = registration(&path)
            .expect("registered")
            .git_dir
            .join("index");
        // The test is only worth something if the content has to be read:
        // same size, other time than in the index.
        write_file(&path.join("src").join("main.txt"), b"one\nTWO\n");
        f.age(&path, 30);
        age(&index, f.now, 40);
        let found = f.only();
        assert_eq!(
            found.blocker,
            Some(Blocker::Changes {
                changed: 1,
                untracked: 0
            })
        );
        assert!(!trace.exists(), "the filter driver was started");
    }

    /// Git for Windows turns on `core.autocrlf` in the settings of its
    /// installation. Without them every text file would look changed.
    #[test]
    fn w05_the_settings_of_the_git_installation_count() {
        let f = Fixture::new();
        let path = f.claude("old-session");
        let text = path.to_string_lossy();
        git(
            &f.repo,
            &["-c", "core.autocrlf=true", "worktree", "add", "-q", &text],
        );
        let file = std::fs::read(path.join("src").join("main.txt")).expect("read");
        assert_eq!(file, b"one\r\ntwo\r\n");
        // The new times make the check read the files.
        f.age(&path, 30);
        assert!(matches!(
            f.only().blocker,
            Some(Blocker::Changes { untracked: 0, .. })
        ));
        let config = f.tmp.path().join("gitconfig");
        write_file(&config, b"[core]\n\tautocrlf = true\n");
        let mut env = f.env();
        env.git_installation_configs = vec![f.tmp.path().join("missing"), config];
        let found = with_control(|c| scan_worktrees(&env, c)).worktrees;
        assert_eq!(found[0].blocker, None, "{found:?}");
    }

    #[test]
    fn g21_cancel_stops_the_scan_and_the_removal() {
        use std::sync::atomic::AtomicBool;
        let f = Fixture::new();
        let path = f.add("old-session");
        f.age(&path, 30);
        let items = f.scan();
        let cancel = AtomicBool::new(true);
        let mut sink = |_: &Progress| {};
        let mut control = Control::new(&cancel, &mut sink);
        let scan = scan_worktrees(&f.env(), &mut control);
        assert!(scan.cancelled && scan.worktrees.is_empty());
        let report = remove_worktrees(&f.env(), &items, &mut control);
        assert!(report.cancelled && report.results.is_empty() && path.exists());
    }
}
