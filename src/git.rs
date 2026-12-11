use directories::ProjectDirs;
use gpui::{Image, ImageFormat};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct GitChange {
    pub path: String,
    pub status: String,
    pub staged: bool,
}

#[derive(Debug, Clone)]
pub struct GitCommit {
    pub full_hash: String,
    pub hash: String,
    pub parents: Vec<String>,
    pub refs: Vec<String>,
    pub author: String,
    pub email: String,
    pub time: String,
    pub title: String,
    pub lane: usize,
    pub lane_count: usize,
    pub color_idx: usize,
    pub is_merge: bool,
    pub incoming_lanes: Vec<(usize, usize, usize)>,
    pub outgoing_lanes: Vec<(usize, usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    HunkHeader,
    Context,
    Add,
    Del,
}

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub kind: DiffLineKind,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct CommitFileDiff {
    pub path: String,
    pub additions: usize,
    pub deletions: usize,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone)]
pub struct CommitDetails {
    pub hash: String,
    pub full_hash: String,
    pub author: String,
    pub email: String,
    pub date: String,
    pub relative: String,
    pub title: String,
    pub body: String,
    pub files: Vec<CommitFileDiff>,
    pub total_additions: usize,
    pub total_deletions: usize,
    pub raw_patch: String,
}

#[derive(Debug, Clone)]
pub struct LineBlame {
    pub hash: String,
    pub author: String,
    pub email: String,
    pub date: String,
    pub relative: String,
    pub summary: String,
}

#[derive(Debug, Clone, Default)]
pub struct GitRepoSnapshot {
    pub is_repo: bool,
    pub branch: String,
    pub branches: Vec<String>,
    pub changes: Vec<GitChange>,
    pub history: Vec<GitCommit>,
}

fn run_git(root: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root).args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        None
    }
}

pub fn load_snapshot(root: &Path) -> GitRepoSnapshot {
    let Some(branch_raw) = run_git(root, &["rev-parse", "--abbrev-ref", "HEAD"]) else {
        return GitRepoSnapshot::default();
    };
    let branch = branch_raw.trim().to_string();

    let branches = run_git(root, &["branch", "--format=%(refname:short)"])
        .map(|s| {
            s.lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_else(|| vec![branch.clone()]);

    let changes = run_git(root, &["status", "--porcelain=v1"])
        .map(|s| parse_porcelain(&s))
        .unwrap_or_default();

    let mut history = run_git(
        root,
        &[
            "log",
            "--all",
            "--topo-order",
            "-n",
            "80",
            "--date=format:%d %b %Y %H:%M",
            "--pretty=format:%H\t%h\t%P\t%D\t%an%x09%ae%x09%ad%x09%s",
        ],
    )
    .map(|s| parse_log(&s))
    .unwrap_or_default();
    layout_git_graph(&mut history);

    GitRepoSnapshot {
        is_repo: true,
        branch,
        branches,
        changes,
        history,
    }
}

pub fn stage_file(root: &Path, rel_path: &str, stage: bool) -> bool {
    if stage {
        run_git(root, &["add", "--", rel_path]).is_some()
    } else {
        run_git(root, &["reset", "HEAD", "--", rel_path]).is_some()
    }
}

pub fn stage_all(root: &Path, stage: bool) -> bool {
    if stage {
        run_git(root, &["add", "-A"]).is_some()
    } else {
        run_git(root, &["reset", "HEAD"]).is_some()
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CommitOptions {
    pub all_tracked: bool,
    pub amend: bool,
    pub signoff: bool,
    pub skip_hooks: bool,
}

pub fn commit_with_options(
    root: &Path,
    message: &str,
    opts: CommitOptions,
) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root).arg("commit");
    if opts.all_tracked {
        cmd.arg("-a");
    }
    if opts.amend {
        cmd.arg("--amend");
    }
    if opts.signoff {
        cmd.arg("--signoff");
    }
    if opts.skip_hooks {
        cmd.arg("--no-verify");
    }
    let trimmed = message.trim();
    if trimmed.is_empty() && opts.amend {
        cmd.arg("--no-edit");
    } else {
        cmd.args(["-m", trimmed]);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()),
        Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn pull_origin(root: &Path, rebase: bool) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root).arg("pull");
    if rebase {
        cmd.arg("--rebase");
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(if rebase {
            "Pulled with rebase".to_string()
        } else {
            "Pulled from remote".to_string()
        }),
        Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn push_origin(
    root: &Path,
    force_lease: bool,
    branch_upstream: Option<&str>,
) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root).arg("push");
    if force_lease {
        cmd.arg("--force-with-lease");
    }
    if let Some(branch) = branch_upstream {
        cmd.args(["-u", "origin", branch]);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(if force_lease {
            "Force pushed (--force-with-lease)".to_string()
        } else if let Some(b) = branch_upstream {
            format!("Pushed to origin/{}", b)
        } else {
            "Pushed to remote".to_string()
        }),
        Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn checkout_branch(root: &Path, branch: &str) -> Result<(), String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root).args(["checkout", branch]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}


pub fn fetch_origin(root: &Path) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root).args(["fetch", "--all", "--prune"]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => Ok("Fetched remotes".to_string()),
        Ok(out) => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn blame_line(root: &Path, file_path: &Path, line_1based: usize) -> Option<LineBlame> {
    let rel = file_path.strip_prefix(root).unwrap_or(file_path);
    let range = format!("{},{}", line_1based, line_1based);
    let rel_str = rel.to_string_lossy().to_string();
    let raw = run_git(root, &["blame", "--line-porcelain", "-L", &range, "--", &rel_str])?;
    let mut hash = String::new();
    let mut author = String::new();
    let mut email = String::new();
    let mut ts: u64 = 0;
    let mut summary = String::new();

    for (idx, line) in raw.lines().enumerate() {
        if idx == 0 {
            if let Some(h) = line.split_whitespace().next() {
                hash = h.chars().take(7).collect();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("author ") {
            author = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("author-mail ") {
            email = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("author-time ") {
            ts = rest.trim().parse().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("summary ") {
            summary = rest.trim().to_string();
        }
    }

    if hash.is_empty() || hash == "0000000" || author == "Not Committed Yet" {
        return Some(LineBlame {
            hash: "working".to_string(),
            author: "You".to_string(),
            email: String::new(),
            date: "Uncommitted".to_string(),
            relative: "uncommitted changes".to_string(),
            summary: "Uncommitted working tree changes".to_string(),
        });
    }

    Some(LineBlame {
        hash,
        author,
        email,
        date: format_date_unix(ts),
        relative: format_relative_unix(ts),
        summary,
    })
}

fn format_date_unix(ts: u64) -> String {
    if ts == 0 {
        return String::new();
    }
    let days = (ts / 86400) as i64;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mon = MONTHS.get((m.saturating_sub(1)) as usize).copied().unwrap_or("");
    format!("{:02} {} {}", d, mon, year)
}

fn format_relative_unix(ts: u64) -> String {
    if ts == 0 {
        return String::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(ts);
    let diff = now.saturating_sub(ts);
    if diff < 60 {
        "just now".to_string()
    } else if diff < 3600 {
        let m = diff / 60;
        if m == 1 { "1 minute ago".into() } else { format!("{} minutes ago", m) }
    } else if diff < 86400 {
        let h = diff / 3600;
        if h == 1 { "1 hour ago".into() } else { format!("{} hours ago", h) }
    } else if diff < 86400 * 30 {
        let d = diff / 86400;
        if d == 1 { "1 day ago".into() } else { format!("{} days ago", d) }
    } else if diff < 86400 * 365 {
        let mo = (diff / (86400 * 30)).max(1);
        if mo == 1 { "1 month ago".into() } else { format!("{} months ago", mo) }
    } else {
        let y = (diff / (86400 * 365)).max(1);
        if y == 1 { "1 year ago".into() } else { format!("{} years ago", y) }
    }
}

fn parse_porcelain(raw: &str) -> Vec<GitChange> {
    let mut out = Vec::new();
    for line in raw.lines() {
        if line.len() < 4 {
            continue;
        }
        let x = line.chars().next().unwrap_or(' ');
        let y = line.chars().nth(1).unwrap_or(' ');
        let path = line[3..].trim().trim_matches('"').to_string();
        let staged = x != ' ' && x != '?';
        let status = if x == '?' && y == '?' {
            "U".to_string()
        } else if x != ' ' {
            x.to_string()
        } else {
            y.to_string()
        };
        out.push(GitChange {
            path,
            status,
            staged,
        });
    }
    out
}

fn parse_log(raw: &str) -> Vec<GitCommit> {
    raw.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(8, '\t');
            let full_hash = parts.next()?.to_string();
            let hash = parts.next()?.to_string();
            let parents_str = parts.next()?;
            let refs_str = parts.next()?;
            let author = parts.next()?.to_string();
            let email = parts.next()?.to_string();
            let time = parts.next()?.to_string();
            let title = parts.next()?.to_string();
            let parents = parents_str
                .split_whitespace()
                .map(|s| s.to_string())
                .collect();
            let refs = refs_str
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            Some(GitCommit {
                full_hash,
                hash,
                parents,
                refs,
                author,
                email,
                time,
                title,
                lane: 0,
                lane_count: 1,
                color_idx: 0,
                is_merge: false,
                incoming_lanes: Vec::new(),
                outgoing_lanes: Vec::new(),
            })
        })
        .collect()
}

pub fn layout_git_graph(commits: &mut [GitCommit]) {
    let mut active: Vec<(String, usize)> = Vec::new();
    let mut next_color: usize = 0;

    for commit in commits.iter_mut() {
        let lane = active
            .iter()
            .position(|(h, _)| h == &commit.full_hash)
            .unwrap_or_else(|| {
                let c = next_color;
                next_color = next_color.wrapping_add(1);
                active.push((commit.full_hash.clone(), c));
                active.len() - 1
            });
        let color_idx = active[lane].1;
        commit.lane = lane;
        commit.color_idx = color_idx;
        commit.is_merge = commit.parents.len() > 1;

        let mut incoming = Vec::new();
        for (i, (h, c)) in active.iter().enumerate() {
            if h == &commit.full_hash {
                incoming.push((i, lane, *c));
            } else {
                incoming.push((i, i, *c));
            }
        }
        commit.incoming_lanes = incoming;

        let prev_len = active.len();

        let mut next_active: Vec<(String, usize)> = Vec::with_capacity(active.len() + 2);
        let mut lane_map: Vec<(usize, usize)> = Vec::new();

        for (i, (h, c)) in active.iter().enumerate() {
            if h == &commit.full_hash {
                if i == lane {
                    if let Some(first_p) = commit.parents.first() {
                        next_active.push((first_p.clone(), color_idx));
                        lane_map.push((i, next_active.len() - 1));
                    }
                }
            } else if let Some(existing) = next_active.iter().position(|(nh, _)| nh == h) {
                lane_map.push((i, existing));
            } else {
                next_active.push((h.clone(), *c));
                lane_map.push((i, next_active.len() - 1));
            }
        }

        let mut outgoing = Vec::new();
        for (old_i, new_i) in &lane_map {
            let col = active[*old_i].1;
            outgoing.push((*old_i, *new_i, col));
        }
        for p in commit.parents.iter().skip(1) {
            if let Some(existing) = next_active.iter().position(|(nh, _)| nh == p) {
                let col = next_active[existing].1;
                outgoing.push((lane, existing, col));
            } else {
                let col = next_color;
                next_color = next_color.wrapping_add(1);
                next_active.push((p.clone(), col));
                outgoing.push((lane, next_active.len() - 1, col));
            }
        }

        commit.outgoing_lanes = outgoing;
        commit.lane_count = prev_len.max(next_active.len()).max(1);
        active = next_active;
    }
}

pub fn load_commit_details(root: &Path, hash: &str) -> CommitDetails {
    let fmt = "--pretty=format:%H%n%h%n%an%n%ae%n%ar%n%ad%n%s%n---FED-BODY---%n%b%n---FED-PATCH---";
    let raw = run_git(
        root,
        &["show", fmt, "--date=format:%d %b %Y", "--patch", "--unified=3", hash],
    )
    .unwrap_or_default();

    let (meta_part, patch_part) = raw
        .split_once("---FED-PATCH---")
        .unwrap_or((raw.as_str(), ""));
    let (header_part, body_part) = meta_part
        .split_once("---FED-BODY---")
        .unwrap_or((meta_part, ""));

    let mut h_lines = header_part.lines();
    let full_hash = h_lines.next().unwrap_or(hash).trim().to_string();
    let short_hash = h_lines.next().unwrap_or(hash).trim().to_string();
    let author = h_lines.next().unwrap_or("Unknown").trim().to_string();
    let email = h_lines.next().unwrap_or("").trim().to_string();
    let relative = h_lines.next().unwrap_or("").trim().to_string();
    let date = h_lines.next().unwrap_or("").trim().to_string();
    let title = h_lines.next().unwrap_or("").trim().to_string();
    let body = body_part.trim().to_string();

    let files = parse_unified_patch(patch_part);
    let total_additions = files.iter().map(|f| f.additions).sum();
    let total_deletions = files.iter().map(|f| f.deletions).sum();

    CommitDetails {
        hash: short_hash,
        full_hash,
        author,
        email,
        date,
        relative,
        title,
        body,
        files,
        total_additions,
        total_deletions,
        raw_patch: patch_part.trim_start().to_string(),
    }
}

fn parse_unified_patch(patch: &str) -> Vec<CommitFileDiff> {
    let mut files = Vec::new();
    let mut current: Option<CommitFileDiff> = None;
    let mut old_ln = 0usize;
    let mut new_ln = 0usize;
    let mut in_hunk = false;

    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(prev) = current.take() {
                files.push(prev);
            }
            let path = rest
                .split(" b/")
                .nth(1)
                .unwrap_or(rest)
                .trim_matches('"')
                .to_string();
            current = Some(CommitFileDiff {
                path,
                additions: 0,
                deletions: 0,
                lines: Vec::new(),
            });
            in_hunk = false;
            continue;
        }
        let Some(ref mut cur) = current else {
            continue;
        };
        if line.starts_with("--- ") || line.starts_with("+++ ") || line.starts_with("index ")
            || line.starts_with("new file mode") || line.starts_with("deleted file mode")
        {
            if let Some(p) = line.strip_prefix("+++ b/") {
                cur.path = p.trim_matches('"').to_string();
            }
            continue;
        }
        if line.starts_with("@@ ") {
            in_hunk = true;
            if let Some((o, n)) = parse_hunk_starts(line) {
                old_ln = o;
                new_ln = n;
            }
            cur.lines.push(DiffLine {
                old_line: None,
                new_line: None,
                kind: DiffLineKind::HunkHeader,
                text: line.to_string(),
            });
            continue;
        }
        if !in_hunk {
            continue;
        }
        if let Some(added) = line.strip_prefix('+') {
            cur.additions += 1;
            cur.lines.push(DiffLine {
                old_line: None,
                new_line: Some(new_ln),
                kind: DiffLineKind::Add,
                text: added.to_string(),
            });
            new_ln += 1;
        } else if let Some(deleted) = line.strip_prefix('-') {
            cur.deletions += 1;
            cur.lines.push(DiffLine {
                old_line: Some(old_ln),
                new_line: None,
                kind: DiffLineKind::Del,
                text: deleted.to_string(),
            });
            old_ln += 1;
        } else if !line.starts_with('\\') {
            let ctx = line.strip_prefix(' ').unwrap_or(line);
            cur.lines.push(DiffLine {
                old_line: Some(old_ln),
                new_line: Some(new_ln),
                kind: DiffLineKind::Context,
                text: ctx.to_string(),
            });
            old_ln += 1;
            new_ln += 1;
        }
    }
    if let Some(last) = current {
        files.push(last);
    }
    files
}

fn parse_hunk_starts(header: &str) -> Option<(usize, usize)> {
    // @@ -old_start,len +new_start,len @@
    let body = header.strip_prefix("@@ ")?.split(" @@").next()?;
    let mut parts = body.split_whitespace();
    let old_part = parts.next()?.strip_prefix('-')?;
    let new_part = parts.next()?.strip_prefix('+')?;
    let old_start = old_part.split(',').next()?.parse().ok()?;
    let new_start = new_part.split(',').next()?.parse().ok()?;
    Some((old_start, new_start))
}

pub fn avatar_cache_key(email: &str, author: &str) -> String {
    let clean_email = email.trim().trim_matches(|c| c == '<' || c == '>').to_ascii_lowercase();
    if !clean_email.is_empty() {
        clean_email
    } else {
        author.trim().to_ascii_lowercase()
    }
}

fn avatar_cache_dir() -> Option<PathBuf> {
    ProjectDirs::from("dev", "fed", "fed").map(|d| d.cache_dir().join("avatars"))
}

pub fn fetch_author_avatar(email: &str, author: &str) -> Option<Arc<Image>> {
    let clean_email = email.trim().trim_matches(|c| c == '<' || c == '>').to_ascii_lowercase();
    let clean_author = author.trim();
    let hash_hex = md5_hex(if !clean_email.is_empty() {
        clean_email.as_bytes()
    } else {
        clean_author.as_bytes()
    });

    if let Some(cache_dir) = avatar_cache_dir() {
        let cached_path = cache_dir.join(format!("{}.img", hash_hex));
        if let Ok(bytes) = fs::read(&cached_path)
            && let Some(img) = decode_avatar_bytes(bytes)
        {
            return Some(img);
        }
    }

    let mut urls = Vec::new();
    if let Some(local) = clean_email.strip_suffix("@users.noreply.github.com") {
        if let Some((uid, _)) = local.split_once('+')
            && uid.chars().all(|c| c.is_ascii_digit())
        {
            urls.push(format!("https://avatars.githubusercontent.com/u/{}?s=64", uid));
        } else if !local.is_empty() {
            urls.push(format!("https://github.com/{}.png?size=64", local));
        }
    }
    if !clean_email.is_empty() {
        urls.push(format!(
            "https://www.gravatar.com/avatar/{}?s=64&d=404",
            hash_hex
        ));
    }
    if !clean_author.is_empty() && !clean_author.contains(' ') {
        urls.push(format!("https://github.com/{}.png?size=64", clean_author));
    }

    for url in urls {
        let mut cmd = Command::new("curl.exe");
        cmd.args(["-fsSL", "--max-time", "4", &url]);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if let Ok(out) = cmd.output()
            && out.status.success()
            && let Some(img) = decode_avatar_bytes(out.stdout.clone())
        {
            if let Some(cache_dir) = avatar_cache_dir() {
                let _ = fs::create_dir_all(&cache_dir);
                let _ = fs::write(cache_dir.join(format!("{}.img", hash_hex)), &out.stdout);
            }
            return Some(img);
        }
    }
    None
}

fn decode_avatar_bytes(bytes: Vec<u8>) -> Option<Arc<Image>> {
    if bytes.len() < 16 {
        return None;
    }
    let fmt = if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        ImageFormat::Png
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        ImageFormat::Jpeg
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        ImageFormat::Webp
    } else if bytes.starts_with(b"GIF8") {
        ImageFormat::Gif
    } else {
        return None;
    };
    Some(Arc::new(Image::from_bytes(fmt, bytes)))
}

fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let x = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(x.rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = String::with_capacity(32);
    for word in [a0, b0, c0, d0] {
        for byte in word.to_le_bytes() {
            use std::fmt::Write;
            let _ = write!(&mut out, "{:02x}", byte);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_git_graph_assigns_merge_and_branch_lanes() {
        let raw = "\
c4\tc4\tc3 c2\tHEAD -> main\tAlice\ta@x.dev\t1h ago\tMerge feat
c3\tc3\tc1\t\tAlice\ta@x.dev\t2h ago\tMain work
c2\tc2\tc1\torigin/feat\tBob\tb@x.dev\t3h ago\tFeat work
c1\tc1\t\t\tAlice\ta@x.dev\t4h ago\tInitial commit";
        let mut commits = parse_log(raw);
        assert_eq!(commits.len(), 4);
        layout_git_graph(&mut commits);
        assert!(commits[0].is_merge);
        assert_eq!(commits[0].lane, 0);
        assert!(commits[0].lane_count >= 2);
        assert_eq!(commits[1].lane, 0);
        assert_eq!(commits[2].lane, 1);
        assert_eq!(commits[3].lane, 0);
    }
}
