use std::path::Path;

/// Uncommitted working-tree change counts for a single checkout.
///
/// Tracked changes come from `git diff --numstat HEAD`, which covers both staged
/// and unstaged edits. Untracked files are counted as files only; their contents
/// are never read, so a large build directory costs one `ls-files` call rather
/// than a full diff.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GitDiffStat {
    pub added: usize,
    pub removed: usize,
    pub files: usize,
}

impl GitDiffStat {
    pub fn is_empty(self) -> bool {
        self.added == 0 && self.removed == 0 && self.files == 0
    }
}

pub fn git_uncommitted_diff_stat(repo_root: &Path) -> Option<GitDiffStat> {
    // Fails on an unborn HEAD (a repo with no commits yet); absent is the right
    // answer there, not zero.
    let numstat = git_stdout(repo_root, &["diff", "--numstat", "HEAD"])?;
    let mut stat = parse_numstat(&numstat);

    if let Some(untracked) = git_stdout(repo_root, &["ls-files", "--others", "--exclude-standard"])
    {
        stat.files += untracked
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count();
    }

    Some(stat)
}

/// Unlike `discovery::git_trimmed_stdout`, empty stdout is a successful result:
/// a clean working tree legitimately produces no output.
fn git_stdout(repo_root: &Path, args: &[&str]) -> Option<String> {
    let output = crate::noninteractive_process::command("git")
        .arg("-C")
        .arg(repo_root)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn parse_numstat(stdout: &str) -> GitDiffStat {
    let mut stat = GitDiffStat::default();

    for line in stdout.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }

        let mut fields = line.split('\t');
        let (Some(added), Some(removed)) = (fields.next(), fields.next()) else {
            continue;
        };
        // Require the path field so malformed lines never count as a file.
        if fields.next().is_none() {
            continue;
        }

        stat.files += 1;
        // Binary files report `-` for both counts; they still count as a file.
        stat.added += added.parse::<usize>().unwrap_or(0);
        stat.removed += removed.parse::<usize>().unwrap_or(0);
    }

    stat
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_output_is_a_clean_tree() {
        assert_eq!(parse_numstat(""), GitDiffStat::default());
        assert!(parse_numstat("").is_empty());
    }

    #[test]
    fn counts_added_and_removed_lines_per_file() {
        let stat = parse_numstat("12\t3\tsrc/main.rs\n4\t0\tsrc/lib.rs\n");

        assert_eq!(
            stat,
            GitDiffStat {
                added: 16,
                removed: 3,
                files: 2,
            }
        );
    }

    #[test]
    fn binary_files_count_as_files_without_line_counts() {
        let stat = parse_numstat("-\t-\tassets/logo.png\n5\t1\tsrc/main.rs\n");

        assert_eq!(
            stat,
            GitDiffStat {
                added: 5,
                removed: 1,
                files: 2,
            }
        );
    }

    #[test]
    fn renames_count_as_a_single_file() {
        let stat = parse_numstat("0\t0\tsrc/{old.rs => new.rs}\n");

        assert_eq!(
            stat,
            GitDiffStat {
                added: 0,
                removed: 0,
                files: 1,
            }
        );
    }

    #[test]
    fn malformed_lines_are_ignored() {
        let stat = parse_numstat("garbage\n1\t2\n\n7\t2\tsrc/main.rs\n");

        assert_eq!(
            stat,
            GitDiffStat {
                added: 7,
                removed: 2,
                files: 1,
            }
        );
    }

    #[test]
    fn carriage_returns_are_tolerated() {
        let stat = parse_numstat("3\t1\tsrc/main.rs\r\n");

        assert_eq!(
            stat,
            GitDiffStat {
                added: 3,
                removed: 1,
                files: 1,
            }
        );
    }

    #[test]
    fn unborn_head_reports_no_stat() {
        let root = super::super::test_support::temp_test_dir("diff-unborn");
        super::super::test_support::run_git(&root, &["init"]);

        assert_eq!(git_uncommitted_diff_stat(&root), None);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn counts_tracked_edits_and_untracked_files() {
        let root = super::super::test_support::temp_test_dir("diff-tracked");
        super::super::test_support::run_git(&root, &["init"]);
        super::super::test_support::run_git(&root, &["config", "user.email", "t@example.com"]);
        super::super::test_support::run_git(&root, &["config", "user.name", "test"]);
        std::fs::write(root.join("tracked.txt"), "one\ntwo\n").unwrap();
        super::super::test_support::run_git(&root, &["add", "."]);
        super::super::test_support::run_git(&root, &["commit", "-m", "init"]);

        assert_eq!(
            git_uncommitted_diff_stat(&root),
            Some(GitDiffStat::default())
        );

        std::fs::write(root.join("tracked.txt"), "one\ntwo\nthree\n").unwrap();
        std::fs::write(root.join("untracked.txt"), "new\n").unwrap();

        assert_eq!(
            git_uncommitted_diff_stat(&root),
            Some(GitDiffStat {
                added: 1,
                removed: 0,
                files: 2,
            })
        );

        let _ = std::fs::remove_dir_all(root);
    }
}
