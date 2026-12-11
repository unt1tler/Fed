use ignore::WalkBuilder;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub is_expanded: bool,
}

#[derive(Debug, Clone)]
pub struct WorkspaceFile {
    pub path: PathBuf,
    pub rel_path: String,
    pub file_name: String,
}

pub struct FileTree {
    pub root: Option<PathBuf>,
    pub root_name: String,
    pub expanded: HashSet<PathBuf>,
    pub visible_entries: Vec<FileEntry>,
    pub all_files: Vec<WorkspaceFile>,
    pub respect_gitignore: bool,
}

impl FileTree {
    pub fn new(respect_gitignore: bool) -> Self {
        Self {
            root: None,
            root_name: String::new(),
            expanded: HashSet::new(),
            visible_entries: Vec::new(),
            all_files: Vec::new(),
            respect_gitignore,
        }
    }

    pub fn set_root(&mut self, root: PathBuf, respect_gitignore: bool) {
        self.respect_gitignore = respect_gitignore;
        self.root_name = root
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| root.display().to_string());
        self.root = Some(root.clone());
        self.expanded.clear();
        self.expanded.insert(root);
        self.refresh();
    }

    pub fn refresh(&mut self) {
        self.visible_entries.clear();
        self.all_files.clear();
        let Some(root) = self.root.clone() else {
            return;
        };
        self.rebuild_visible(&root);
        self.index_all_files(&root);
    }

    pub fn toggle_dir(&mut self, path: &Path) {
        if self.expanded.contains(path) {
            self.expanded.remove(path);
        } else {
            self.expanded.insert(path.to_path_buf());
        }
        self.visible_entries.clear();
        if let Some(root) = self.root.clone() {
            self.rebuild_visible(&root);
        }
    }

    pub fn expand_dir(&mut self, path: &Path) {
        if self.expanded.insert(path.to_path_buf()) {
            self.visible_entries.clear();
            if let Some(root) = self.root.clone() {
                self.rebuild_visible(&root);
            }
        }
    }

    pub fn collapse_subfolders(&mut self) {
        self.expanded.clear();
        if let Some(root) = self.root.clone() {
            self.expanded.insert(root.clone());
            self.visible_entries.clear();
            self.rebuild_visible(&root);
        }
    }

    pub fn expanded_paths(&self) -> Vec<String> {
        self.expanded
            .iter()
            .map(|p| p.display().to_string())
            .collect()
    }

    pub fn restore_expanded(&mut self, paths: &[String]) {
        self.expanded.clear();
        if let Some(root) = self.root.clone() {
            self.expanded.insert(root.clone());
            for p in paths {
                let pb = PathBuf::from(p);
                if pb.is_dir() {
                    let canonical = fs::canonicalize(&pb).unwrap_or(pb);
                    self.expanded.insert(canonical);
                }
            }
            self.visible_entries.clear();
            self.rebuild_visible(&root);
        }
    }

    fn rebuild_visible(&mut self, root: &Path) {
        let is_expanded = self.expanded.contains(root);
        self.visible_entries.push(FileEntry {
            path: root.to_path_buf(),
            name: self.root_name.clone(),
            depth: 0,
            is_dir: true,
            is_expanded,
        });
        if is_expanded {
            self.collect_visible(root, 1);
        }
    }

    fn collect_visible(&mut self, dir: &Path, depth: usize) {
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };
        let mut dirs = Vec::new();
        let mut files = Vec::new();

        for entry in read_dir.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if should_skip_in_tree(&name) {
                continue;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir {
                dirs.push((path, name));
            } else {
                files.push((path, name));
            }
        }

        dirs.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        files.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));

        for (path, name) in dirs {
            let is_expanded = self.expanded.contains(&path);
            self.visible_entries.push(FileEntry {
                path: path.clone(),
                name,
                depth,
                is_dir: true,
                is_expanded,
            });
            if is_expanded {
                self.collect_visible(&path, depth + 1);
            }
        }

        for (path, name) in files {
            self.visible_entries.push(FileEntry {
                path,
                name,
                depth,
                is_dir: false,
                is_expanded: false,
            });
        }
    }

    fn index_all_files(&mut self, root: &Path) {
        let mut builder = WalkBuilder::new(root);
        builder
            .hidden(false)
            .git_ignore(self.respect_gitignore)
            .git_global(self.respect_gitignore)
            .git_exclude(self.respect_gitignore)
            .max_depth(Some(10))
            .filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                !matches!(name.as_ref(), ".git" | "node_modules" | "target" | ".next" | "dist")
            });

        let max_indexed = 6000usize;
        for result in builder.build().flatten() {
            if self.all_files.len() >= max_indexed {
                break;
            }
            if result.file_type().is_some_and(|ft| ft.is_file()) {
                let path = result.into_path();
                let rel_path = path
                    .strip_prefix(root)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| path.to_string_lossy().to_string());
                let file_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                self.all_files.push(WorkspaceFile {
                    path,
                    rel_path,
                    file_name,
                });
            }
        }
        self.all_files
            .sort_by(|a, b| a.rel_path.to_lowercase().cmp(&b.rel_path.to_lowercase()));
    }

    pub fn search_files(&self, query: &str, limit: usize) -> Vec<&WorkspaceFile> {
        if query.trim().is_empty() {
            return self.all_files.iter().take(limit).collect();
        }
        let q = query.trim().to_lowercase();
        let mut scored: Vec<(i32, &WorkspaceFile)> = self
            .all_files
            .iter()
            .filter_map(|f| fuzzy_score(&q, &f.rel_path, &f.file_name).map(|s| (s, f)))
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.rel_path.len().cmp(&b.1.rel_path.len())));
        scored.into_iter().take(limit).map(|(_, f)| f).collect()
    }
}

fn should_skip_in_tree(name: &str) -> bool {
    matches!(name, ".git" | ".DS_Store" | "Thumbs.db")
}

pub fn fuzzy_score(query_lower: &str, target: &str, file_name: &str) -> Option<i32> {
    let target_lower = target.to_lowercase();
    let name_lower = file_name.to_lowercase();

    if name_lower == query_lower {
        return Some(10_000);
    }
    if name_lower.starts_with(query_lower) {
        return Some(5_000 - target.len() as i32);
    }
    if let Some(pos) = name_lower.find(query_lower) {
        return Some(2_500 - pos as i32 * 5 - target.len() as i32);
    }
    if let Some(pos) = target_lower.find(query_lower) {
        return Some(1_200 - pos as i32 * 2 - target.len() as i32);
    }

    let mut score = 0i32;
    let mut prev_idx: Option<usize> = None;
    let mut chars = target_lower.char_indices();
    for qc in query_lower.chars() {
        let mut found = None;
        for (idx, tc) in chars.by_ref() {
            if tc == qc {
                found = Some(idx);
                break;
            }
        }
        let idx = found?;
        if let Some(p) = prev_idx
            && idx == p + 1
        {
            score += 15;
        } else {
            score += 3;
        }
        prev_idx = Some(idx);
    }
    Some(score - target.len() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_ranks_exact_filename_above_path_subsequence() {
        let exact = fuzzy_score("main.rs", "src/main.rs", "main.rs").unwrap();
        let subseq = fuzzy_score("main.rs", "src/models/admin_user.rs", "admin_user.rs").unwrap();
        assert!(exact > subseq);
    }
}
