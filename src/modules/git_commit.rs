use super::{Context, Module, ModuleConfig};
use gix::commit::describe::SelectRef::AllTags;

use crate::configs::git_commit::GitCommitConfig;
use crate::context::GitRepo;
use crate::formatter::StringFormatter;

/// Creates a module with the Git commit in the current directory
///
/// Will display the commit hash if the current directory is a git repo.
/// Tag display is controlled independently by `tag_disabled`.
pub fn module<'a>(context: &'a Context) -> Option<Module<'a>> {
    let mut module = context.new_module("git_commit");
    let config: GitCommitConfig = GitCommitConfig::try_load(module.config);

    let repo = context.get_git_repo().ok()?;
    let git_repo = repo.open();
    let git_head = git_repo.head().ok()?;

    if git_head.is_unborn() {
        return None;
    }

    // `only_detached` applies to the commit hash. Tags follow `tag_disabled`
    // so a tagged commit can still show its tag while attached to a branch.
    let show_hash = !config.only_detached || git_head.is_detached();
    let tag = if config.tag_disabled {
        None
    } else {
        git_tag(repo, &config)
    };

    if !show_hash && tag.is_none() {
        return None;
    }

    let hash = if show_hash {
        git_hash(repo, &config)
    } else {
        None
    };
    let tag_symbol = if show_hash {
        config.tag_symbol
    } else {
        config.tag_symbol.trim_start()
    };

    let parsed = StringFormatter::new(config.format).and_then(|formatter| {
        formatter
            .map_style(|variable| match variable {
                "style" => Some(Ok(config.style)),
                _ => None,
            })
            .map(|variable| match variable {
                "hash" => hash.as_ref().map(|hash| Ok(hash.clone())),
                "tag" => tag.as_ref().map(|tag| Ok(format!("{tag_symbol}{tag}"))),
                _ => None,
            })
            .parse(None, Some(context))
    });

    module.set_segments(match parsed {
        Ok(segments) => segments,
        Err(error) => {
            log::warn!("Error in module `git_commit`:\n{error}");
            return None;
        }
    });

    Some(module)
}

fn git_tag(repo: &GitRepo, config: &GitCommitConfig) -> Option<String> {
    let mut git_repo = repo.open();
    // Increase the default object cache size to speed up operation for some repos
    git_repo.object_cache_size_if_unset(4 * 1024 * 1024);
    let head_commit = git_repo.head_commit().ok()?;

    let describe_platform = head_commit
        .describe()
        .names(AllTags)
        .max_candidates(config.tag_max_candidates)
        .traverse_first_parent(true);
    let formatter = describe_platform.try_format().ok()??;

    Some(formatter.name?.to_string())
}

fn git_hash(repo: &GitRepo, config: &GitCommitConfig) -> Option<String> {
    let git_repo = repo.open();
    let head_id = git_repo.head_id().ok()?;

    Some(format!(
        "{}",
        head_id.to_hex_with_len(config.commit_hash_length)
    ))
}

#[cfg(test)]
mod tests {
    use nu_ansi_term::Color;
    use std::{io, str};

    use crate::test::{FixtureProvider, ModuleRenderer, fixture_repo};
    use crate::utils::create_command;

    // TODO: Support reftable and switch to `crate::test::COMMON_GIT_PROVIDERS`, e.g. via git-cli
    static COMMON_GIT_PROVIDERS: &[FixtureProvider] = &[FixtureProvider::Git {
        bare: false,
        reftable: false,
    }];

    #[test]
    fn show_nothing_on_empty_dir() -> io::Result<()> {
        let repo_dir = tempfile::tempdir()?;

        let actual = ModuleRenderer::new("git_commit")
            .path(repo_dir.path())
            .collect();

        let expected = None;

        assert_eq!(expected, actual);
        repo_dir.close()
    }

    #[test]
    fn show_nothing_on_unborn_head() -> io::Result<()> {
        let repo_dir = tempfile::tempdir()?;

        let output = create_command("git")?
            .args(["init"])
            .current_dir(repo_dir.path())
            .output()?;
        assert!(output.status.success());

        let actual = ModuleRenderer::new("git_commit")
            .config(toml::toml! {
                [git_commit]
                only_detached = false
            })
            .path(repo_dir.path())
            .collect();

        assert_eq!(None, actual);
        repo_dir.close()
    }

    #[test]
    fn test_render_commit_hash() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            let mut git_output = create_command("git")?
                .args(["rev-parse", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            git_output.truncate(7);
            let expected_hash = str::from_utf8(&git_output).unwrap();

            let actual = ModuleRenderer::new("git_commit")
                .config(toml::toml! {
                    [git_commit]
                        only_detached = false
                })
                .path(repo_dir.path())
                .collect();

            let expected = Some(format!(
                "{} ",
                Color::Green.bold().paint(format!("({expected_hash})"))
            ));

            assert_eq!(expected, actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_render_commit_hash_len_override() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            let mut git_output = create_command("git")?
                .args(["rev-parse", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            git_output.truncate(14);
            let expected_hash = str::from_utf8(&git_output).unwrap();

            let actual = ModuleRenderer::new("git_commit")
                .config(toml::toml! {
                    [git_commit]
                        only_detached = false
                        commit_hash_length = 14
                })
                .path(repo_dir.path())
                .collect();

            let expected = Some(format!(
                "{} ",
                Color::Green.bold().paint(format!("({expected_hash})"))
            ));

            assert_eq!(expected, actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_render_commit_hash_only_detached_on_branch() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            let actual = ModuleRenderer::new("git_commit")
                .path(repo_dir.path())
                .collect();

            let expected = None;

            assert_eq!(expected, actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_render_commit_hash_only_detached_on_detached() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["checkout", "@~1"])
                .current_dir(repo_dir.path())
                .output()?;

            let mut git_output = create_command("git")?
                .args(["rev-parse", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            git_output.truncate(7);
            let expected_hash = str::from_utf8(&git_output).unwrap();

            let actual = ModuleRenderer::new("git_commit")
                .path(repo_dir.path())
                .collect();

            let expected = Some(format!(
                "{} ",
                Color::Green.bold().paint(format!("({expected_hash})"))
            ));

            assert_eq!(expected, actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_render_commit_hash_with_tag_disabled() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["tag", "v1", "-m", "Testing tags"])
                .current_dir(repo_dir.path())
                .output()?;

            let mut git_commit = create_command("git")?
                .args(["rev-parse", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            git_commit.truncate(7);
            let commit_output = str::from_utf8(&git_commit).unwrap().trim();

            let actual = ModuleRenderer::new("git_commit")
                .config(toml::toml! {
                    [git_commit]
                        only_detached = false
                })
                .path(repo_dir.path())
                .collect();

            let expected = Some(format!(
                "{} ",
                Color::Green
                    .bold()
                    .paint(format!("({})", commit_output.trim()))
            ));

            assert_eq!(expected, actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_render_commit_hash_with_tag_enabled() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["tag", "v1", "-m", "Testing tags"])
                .current_dir(repo_dir.path())
                .output()?;

            let mut git_commit = create_command("git")?
                .args(["rev-parse", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            git_commit.truncate(7);
            let commit_output = str::from_utf8(&git_commit).unwrap().trim();

            let git_tag = create_command("git")?
                .args(["describe", "--tags", "--exact-match", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            let tag_output = str::from_utf8(&git_tag).unwrap().trim();

            let expected_output = format!("{commit_output} {tag_output}");

            let actual = ModuleRenderer::new("git_commit")
                .config(toml::toml! {
                    [git_commit]
                        only_detached = false
                        tag_disabled = false
                        tag_symbol = " "
                })
                .path(repo_dir.path())
                .collect();

            let expected = Some(format!(
                "{} ",
                Color::Green
                    .bold()
                    .paint(format!("({})", expected_output.trim()))
            ));

            assert_eq!(expected, actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_render_commit_hash_only_detached_on_detached_with_tag_enabled() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["checkout", "@~1"])
                .current_dir(repo_dir.path())
                .output()?;

            create_command("git")?
                .args(["tag", "tagOnDetached", "-m", "Testing tags on detached"])
                .current_dir(repo_dir.path())
                .output()?;

            let mut git_commit = create_command("git")?
                .args(["rev-parse", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            git_commit.truncate(7);
            let commit_output = str::from_utf8(&git_commit).unwrap().trim();

            let git_tag = create_command("git")?
                .args(["describe", "--tags", "--exact-match", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            let tag_output = str::from_utf8(&git_tag).unwrap().trim();

            let expected_output = format!("{commit_output} {tag_output}");

            let actual = ModuleRenderer::new("git_commit")
                .config(toml::toml! {
                    [git_commit]
                        tag_disabled = false
                        tag_symbol = " "
                })
                .path(repo_dir.path())
                .collect();

            let expected = Some(format!(
                "{} ",
                Color::Green
                    .bold()
                    .paint(format!("({})", expected_output.trim()))
            ));

            assert_eq!(expected, actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_latest_tag_shown_with_tag_enabled() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            let mut git_commit = create_command("git")?
                .args(["rev-parse", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            git_commit.truncate(7);
            let commit_output = str::from_utf8(&git_commit).unwrap().trim();

            create_command("git")?
                .args(["tag", "v2", "-m", "Testing tags v2"])
                .env("GIT_COMMITTER_DATE", "2022-01-01 00:00:00 +0000")
                .current_dir(repo_dir.path())
                .output()?;

            create_command("git")?
                .args(["tag", "v0", "-m", "Testing tags v0", "HEAD~1"])
                .env("GIT_COMMITTER_DATE", "2022-01-01 00:00:01 +0000")
                .current_dir(repo_dir.path())
                .output()?;

            create_command("git")?
                .args(["tag", "v1", "-m", "Testing tags v1"])
                .env("GIT_COMMITTER_DATE", "2022-01-01 00:00:01 +0000")
                .current_dir(repo_dir.path())
                .output()?;

            // Annotated tags are preferred over lightweight tags
            create_command("git")?
                .args(["tag", "l0"])
                .env("GIT_COMMITTER_DATE", "2022-01-01 00:00:02 +0000")
                .current_dir(repo_dir.path())
                .output()?;

            let git_tag = create_command("git")?
                .args(["describe", "--tags"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            let tag_output = str::from_utf8(&git_tag).unwrap().trim();

            let expected_output = format!("{commit_output} {tag_output}");

            let actual = ModuleRenderer::new("git_commit")
                .config(toml::toml! {
                    [git_commit]
                        only_detached = false
                        tag_disabled = false
                        tag_symbol = " "
                })
                .path(repo_dir.path())
                .collect();

            let expected = Some(format!(
                "{} ",
                Color::Green
                    .bold()
                    .paint(format!("({})", expected_output.trim()))
            ));

            assert_eq!(expected, actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_latest_tag_shown_with_tag_enabled_lightweight() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            let mut git_commit = create_command("git")?
                .args(["rev-parse", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            git_commit.truncate(7);
            let commit_output = str::from_utf8(&git_commit).unwrap().trim();

            // Lightweight tags are chosen lexicographically
            create_command("git")?
                .args(["tag", "v1"])
                .env("GIT_COMMITTER_DATE", "2022-01-01 00:00:00 +0000")
                .current_dir(repo_dir.path())
                .output()?;

            create_command("git")?
                .args(["tag", "v0", "HEAD~1"])
                .env("GIT_COMMITTER_DATE", "2022-01-01 00:00:01 +0000")
                .current_dir(repo_dir.path())
                .output()?;

            create_command("git")?
                .args(["tag", "v2"])
                .env("GIT_COMMITTER_DATE", "2022-01-01 00:00:01 +0000")
                .current_dir(repo_dir.path())
                .output()?;

            let git_tag = create_command("git")?
                .args(["describe", "--tags"])
                .current_dir(repo_dir.path())
                .output()?
                .stdout;
            let tag_output = str::from_utf8(&git_tag).unwrap().trim();

            let expected_output = format!("{commit_output} {tag_output}");

            let actual = ModuleRenderer::new("git_commit")
                .config(toml::toml! {
                    [git_commit]
                        only_detached = false
                        tag_disabled = false
                        tag_symbol = " "
                })
                .path(repo_dir.path())
                .collect();

            let expected = Some(format!(
                "{} ",
                Color::Green
                    .bold()
                    .paint(format!("({})", expected_output.trim()))
            ));

            assert_eq!(expected, actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    fn git_output(repo_dir: &std::path::Path, args: &[&str]) -> io::Result<String> {
        let output = create_command("git")?
            .args(args)
            .current_dir(repo_dir)
            .output()?
            .stdout;
        Ok(str::from_utf8(&output).unwrap().trim().to_string())
    }

    fn short_head_hash(repo_dir: &std::path::Path) -> io::Result<String> {
        let mut hash = git_output(repo_dir, &["rev-parse", "HEAD"])?;
        hash.truncate(7);
        Ok(hash)
    }

    fn render_git_commit(repo_dir: &std::path::Path, config: toml::Table) -> Option<String> {
        ModuleRenderer::new("git_commit")
            .config(config)
            .path(repo_dir)
            .collect()
    }

    fn expected_commit(content: &str) -> Option<String> {
        Some(format!("{} ", Color::Green.bold().paint(content)))
    }

    #[test]
    fn test_branch_lightweight_tag_with_only_detached_disabled() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["tag", "light-v1"])
                .current_dir(repo_dir.path())
                .output()?;

            let hash = short_head_hash(repo_dir.path())?;
            let tag = git_output(repo_dir.path(), &["describe", "--tags", "--exact-match"])?;

            let actual = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = false
                        tag_disabled = false
                        tag_symbol = " "
                },
            );

            assert_eq!(expected_commit(&format!("({hash} {tag})")), actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_branch_annotated_tag_with_only_detached_disabled() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["tag", "annotated-v1", "-m", "Testing annotated tags"])
                .current_dir(repo_dir.path())
                .output()?;

            let hash = short_head_hash(repo_dir.path())?;
            let tag = git_output(repo_dir.path(), &["describe", "--tags", "--exact-match"])?;

            let actual = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = false
                        tag_disabled = false
                        tag_symbol = " "
                },
            );

            assert_eq!(expected_commit(&format!("({hash} {tag})")), actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_branch_shows_tag_when_only_detached_enabled() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["tag", "light-v1"])
                .current_dir(repo_dir.path())
                .output()?;
            create_command("git")?
                .args(["tag", "annotated-v1", "-m", "Testing annotated tags"])
                .current_dir(repo_dir.path())
                .output()?;

            let tag = git_output(repo_dir.path(), &["describe", "--tags", "--exact-match"])?;

            let actual = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = true
                        tag_disabled = false
                        tag_symbol = " "
                },
            );

            // Hash stays hidden on a branch; the tag is still shown.
            assert_eq!(expected_commit(&format!("({tag})")), actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_branch_hides_module_when_only_detached_and_untagged() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            let actual = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = true
                        tag_disabled = false
                },
            );

            assert_eq!(None, actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_detached_head_shows_hash_and_tag() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["tag", "annotated-v1", "-m", "Testing annotated tags"])
                .current_dir(repo_dir.path())
                .output()?;
            create_command("git")?
                .args(["checkout", "--detach", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?;

            let hash = short_head_hash(repo_dir.path())?;
            let tag = git_output(repo_dir.path(), &["describe", "--tags", "--exact-match"])?;

            let actual = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = true
                        tag_disabled = false
                        tag_symbol = " "
                },
            );

            assert_eq!(expected_commit(&format!("({hash} {tag})")), actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_untagged_commit_omits_tag() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            let hash = short_head_hash(repo_dir.path())?;
            let actual = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = false
                        tag_disabled = false
                        tag_symbol = " "
                },
            );

            assert_eq!(expected_commit(&format!("({hash})")), actual);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_tag_disabled_hides_tag_on_branch_and_detached_head() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["tag", "annotated-v1", "-m", "Testing annotated tags"])
                .current_dir(repo_dir.path())
                .output()?;

            let hash = short_head_hash(repo_dir.path())?;
            let on_branch = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = false
                        tag_disabled = true
                },
            );
            assert_eq!(expected_commit(&format!("({hash})")), on_branch);

            create_command("git")?
                .args(["checkout", "--detach", "HEAD"])
                .current_dir(repo_dir.path())
                .output()?;

            let detached = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = true
                        tag_disabled = true
                },
            );
            assert_eq!(expected_commit(&format!("({hash})")), detached);
            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_tag_max_candidates_controls_non_exact_matches() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["tag", "v1", "-m", "Testing tags"])
                .current_dir(repo_dir.path())
                .output()?;
            create_command("git")?
                .args(["commit", "--allow-empty", "-m", "after tag"])
                .current_dir(repo_dir.path())
                .output()?;

            let hash = short_head_hash(repo_dir.path())?;
            // `git_commit` renders the nearest tag name, not the full describe suffix.
            let nearest_tag = "v1";

            let exact_only = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = false
                        tag_disabled = false
                        tag_symbol = " "
                        tag_max_candidates = 0
                },
            );
            assert_eq!(expected_commit(&format!("({hash})")), exact_only);

            let with_candidates = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = false
                        tag_disabled = false
                        tag_symbol = " "
                        tag_max_candidates = 10
                },
            );
            assert_eq!(
                expected_commit(&format!("({hash} {nearest_tag})")),
                with_candidates
            );

            let tag_only_on_branch = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = true
                        tag_disabled = false
                        tag_symbol = " "
                        tag_max_candidates = 10
                },
            );
            assert_eq!(
                expected_commit(&format!("({nearest_tag})")),
                tag_only_on_branch
            );

            repo_dir.close()?;
        }
        Ok(())
    }

    #[test]
    fn test_custom_format_and_tag_symbol() -> io::Result<()> {
        for &provider in COMMON_GIT_PROVIDERS {
            let repo_dir = fixture_repo(provider)?;

            create_command("git")?
                .args(["tag", "v1", "-m", "Testing tags"])
                .current_dir(repo_dir.path())
                .output()?;

            let hash = short_head_hash(repo_dir.path())?;
            let tag = git_output(repo_dir.path(), &["describe", "--tags", "--exact-match"])?;

            let on_branch = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = false
                        tag_disabled = false
                        tag_symbol = "TAG:"
                        format = "[$hash$tag]($style) "
                },
            );
            assert_eq!(expected_commit(&format!("{hash}TAG:{tag}")), on_branch);

            let tag_only = render_git_commit(
                repo_dir.path(),
                toml::toml! {
                    [git_commit]
                        only_detached = true
                        tag_disabled = false
                        tag_symbol = "TAG:"
                        format = "[$hash$tag]($style) "
                },
            );
            assert_eq!(expected_commit(&format!("TAG:{tag}")), tag_only);

            repo_dir.close()?;
        }
        Ok(())
    }
}
