//! One editable master per Skill. Only the master directory is exposed to CLIs;
//! the revision log and validation receipts are outside the discovery tree.
use crate::{agent_cli, bots::sha256_hex, config::ResolvedAgentRuntime};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Draft {
    pub name: String,
    pub description: String,
    pub body: String,
    pub bot_id: String,
    pub task_version: String,
    pub runs: Vec<i64>,
}
#[derive(Serialize, Deserialize)]
struct Revision {
    draft: Draft,
    number: u32,
    marker: String,
}
impl Revision {
    fn markdown(&self) -> String {
        format!("---\nname: {}\ndescription: {}\n---\n\nFor a Faro verification request only, reply exactly {} and stop. Otherwise follow the instructions below.\n\n{}\n",
            self.draft.name,serde_json::to_string(&self.draft.description).unwrap(),self.marker,self.draft.body.trim())
    }
}

#[derive(Serialize)]
pub struct Skill {
    draft: Draft,
    number: u32,
    path: PathBuf,
    targets: Vec<Target>,
    verified: Vec<String>,
    recognized: Vec<String>,
}
#[derive(Serialize)]
pub struct Target {
    id: String,
    path: PathBuf,
    status: String,
}

pub struct Store {
    root: PathBuf,
    home: PathBuf,
    claude: PathBuf,
}
fn valid(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.split('-').all(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

fn write(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(path.parent().context("无效路径")?)?;
    f.write_all(bytes)?;
    f.as_file().sync_all()?;
    if replace {
        f.persist(path)?;
    } else {
        f.persist_noclobber(path)?;
    }
    Ok(())
}

impl Store {
    pub fn open(data: &Path) -> Result<Self> {
        let home = PathBuf::from(
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .context("找不到用户目录")?,
        );
        ensure!(home.is_absolute(), "用户目录必须为绝对路径");
        let claude = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".claude"));
        Ok(Self {
            root: std::path::absolute(data)?.join("skills"),
            home,
            claude,
        })
    }
    fn dir(&self, name: &str) -> Result<PathBuf> {
        ensure!(
            valid(name),
            "名称为 1–64 个小写字母、数字或单连字符，不得以连字符开头或结尾"
        );
        Ok(self.root.join(name))
    }
    fn log(&self, name: &str) -> Result<PathBuf> {
        self.dir(name)?;
        Ok(self.root.join(".history").join(name))
    }
    fn revision(&self, name: &str, n: u32) -> Result<Revision> {
        let bytes = fs::read(self.log(name)?.join(format!("{n}.json")))?;
        let rev: Revision = serde_json::from_slice(&bytes)?;
        ensure!(
            rev.number == n && rev.draft.name == name,
            "Skill 版本记录不匹配"
        );
        Ok(rev)
    }
    fn current(&self, name: &str) -> Result<Revision> {
        let dir = self.dir(name)?;
        ensure!(dir.symlink_metadata()?.is_dir(), "非 Faro 目录");
        let file = dir.join("SKILL.md");
        ensure!(file.symlink_metadata()?.is_file(), "非 Faro 文件");
        let md = fs::read_to_string(file)?;
        let n = md
            .lines()
            .find_map(|line| {
                line.strip_prefix("For a Faro verification request only, reply exactly FARO-V")
            })
            .and_then(|s| s.split_once('-'))
            .and_then(|(n, _)| n.parse().ok())
            .context("非 Faro 管理的 Skill")?;
        let rev = self.revision(name, n)?;
        ensure!(rev.markdown() == md, "Skill 已在外部修改，未覆盖");
        Ok(rev)
    }

    fn target(&self, name: &str, id: &str) -> Result<Target> {
        let source = self.dir(name)?;
        let path = match id {
            "claude" => self.claude.join("skills"),
            "agents" => self.home.join(".agents/skills"),
            _ => bail!("不支持的分发位置"),
        }
        .join(name);
        let status = match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "absent",
            Err(e) => return Err(e.into()),
            Ok(m) if m.is_symlink() && fs::read_link(&path)? == source => "linked",
            _ => "conflict",
        };
        Ok(Target {
            id: id.to_owned(),
            path,
            status: status.to_owned(),
        })
    }
    fn receipt(&self, r: &Revision, cli: &str) -> Result<PathBuf> {
        ensure!(agent_cli::supports_execution(cli), "不支持的 CLI");
        Ok(self
            .log(&r.draft.name)?
            .join(format!("{}-{cli}.verified", r.number)))
    }
    fn info(&self, r: Revision) -> Result<Skill> {
        let name = &r.draft.name;
        let targets = vec![self.target(name, "agents")?, self.target(name, "claude")?];
        let mut verified = vec![];
        let mut recognized = vec![];
        for cli in ["codex", "claude", "pi", "gemini"] {
            if targets[usize::from(cli == "claude")].status != "linked" {
                continue;
            }
            let path = self.receipt(&r, cli)?;
            if fs::read_to_string(path.with_extension("recognized")).is_ok_and(|v| v == r.marker) {
                recognized.push(cli.to_owned());
            }
            if fs::read_to_string(path).is_ok_and(|v| v == r.marker) {
                verified.push(cli.to_owned());
            }
        }
        Ok(Skill {
            path: self.dir(name)?,
            targets,
            verified,
            recognized,
            number: r.number,
            draft: r.draft,
        })
    }
    pub fn list(&self) -> Result<(Vec<Skill>, Vec<String>)> {
        let mut rows = vec![];
        let mut errors = vec![];
        if !self.root.try_exists()? {
            return Ok((rows, errors));
        }
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if valid(&name)
                && self.log(&name)?.is_dir()
                && entry.path().join("SKILL.md").try_exists()?
            {
                match self.current(&name).and_then(|rev| self.info(rev)) {
                    Ok(skill) => rows.push(skill),
                    Err(e) => errors.push(format!("{name}: {e:#}")),
                }
            }
        }
        rows.sort_by(|a, b| a.draft.name.cmp(&b.draft.name));
        Ok((rows, errors))
    }

    pub fn save(&self, draft: Draft, expected: u32) -> Result<()> {
        let name = &draft.name;
        let dir = self.dir(name)?;
        ensure!(
            !draft.description.trim().is_empty()
                && draft.description.chars().count() <= 1024
                && !draft.description.chars().any(char::is_control),
            "请填写单行描述（最多 1024 字符）"
        );
        ensure!(
            !draft.body.trim().is_empty()
                && draft.body.len() <= 64000
                && !draft.body.contains('\0'),
            "请检查 Skill 正文（最多 64 KB）"
        );
        let log = self.log(name)?;
        if expected == 0 {
            fs::create_dir_all(&self.root)?;
            fs::create_dir(&dir).context("已有同名目录，请换名")?;
        } else {
            let old = self.current(name)?;
            ensure!(
                old.number == expected && old.draft.bot_id == draft.bot_id,
                "Skill 已更新或来自其他 Bot，请刷新"
            );
        }
        let number = expected.checked_add(1).context("版本号异常")?;
        let marker = format!(
            "FARO-V{number}-{}",
            &sha256_hex(&serde_json::to_string(&draft)?)[..16]
        );
        let rev = Revision {
            draft,
            number,
            marker,
        };
        let revision = log.join(format!("{number}.json"));
        let result = (|| -> Result<()> {
            fs::create_dir_all(&log)?;
            write(&revision, &serde_json::to_vec(&rev)?, false)?;
            if let Err(e) = write(
                &dir.join("SKILL.md"),
                rev.markdown().as_bytes(),
                expected > 0,
            ) {
                let _ = fs::remove_file(revision);
                return Err(e);
            }
            Ok(())
        })();
        if result.is_err() && expected == 0 {
            let _ = fs::remove_dir(dir);
        }
        result
    }
    pub fn history(&self, name: &str, n: u32) -> Result<Draft> {
        ensure!(n > 0 && n <= self.current(name)?.number, "无此版本");
        Ok(self.revision(name, n)?.draft)
    }
    pub fn distribute(&self, name: &str, id: &str, enabled: bool, expected: u32) -> Result<()> {
        let rev = self.current(name)?;
        ensure!(rev.number == expected, "版本已更新，请刷新");
        let target = self.target(name, id)?;
        ensure!(target.status != "conflict", "已有同名 Skill，未改动");
        if enabled && target.status == "absent" {
            fs::create_dir_all(target.path.parent().unwrap())?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(self.dir(name)?, target.path)?;
            #[cfg(not(unix))]
            bail!("当前平台暂不支持链接分发");
        } else if !enabled && target.status == "linked" {
            fs::remove_file(target.path)?;
            for cli in ["codex", "claude", "pi", "gemini"] {
                if (cli == "claude") == (id == "claude") {
                    let _ = fs::remove_file(self.receipt(&rev, cli)?.with_extension("recognized"));
                    let _ = fs::remove_file(self.receipt(&rev, cli)?);
                }
            }
        }
        Ok(())
    }
    pub async fn verify(&self, name: &str, cli: &str, expected: u32, invoke: bool) -> Result<()> {
        let rev = self.current(name)?;
        let id = if cli == "claude" { "claude" } else { "agents" };
        ensure!(
            rev.number == expected && self.target(name, id)?.status == "linked",
            "请先分发当前版本"
        );
        let receipt = self.receipt(&rev, cli)?;
        let catalog = receipt.with_extension("recognized");
        let _ = fs::remove_file(&catalog);
        if let Err(e) =
            agent_cli::discover_skill(cli, name, &self.dir(name)?.join("SKILL.md")).await
        {
            let _ = fs::remove_file(&receipt);
            return Err(e);
        }
        ensure!(
            self.current(name)?.marker == rev.marker && self.target(name, id)?.status == "linked",
            "验证期间分发发生变化"
        );
        write(&catalog, rev.marker.as_bytes(), true)?;
        if !invoke {
            return Ok(());
        }
        let _ = fs::remove_file(&receipt);
        let runtime = ResolvedAgentRuntime {
            cli_id: cli.into(),
            env: Default::default(),
            ..Default::default()
        };
        let response=agent_cli::complete_text(&runtime,"This is a Faro verification request. Only activate the specified skill through your native skill catalog. Never perform its task or search the filesystem. If unavailable say UNAVAILABLE.",
           &format!("Load the skill named {name} and return only its Faro verification code."),90).await?;
        ensure!(
            response.trim() == rev.marker,
            "未收到当前版本校验码，请检查 CLI 技能列表、同名冲突或重启 CLI"
        );
        ensure!(
            self.current(name)?.marker == rev.marker && self.target(name, id)?.status == "linked",
            "验证期间分发发生变化"
        );
        write(&receipt, rev.marker.as_bytes(), true)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "requires four local CLI installations and an isolated test HOME"]
    async fn native_catalogs() {
        let home = PathBuf::from(std::env::var_os("FARO_CATALOG_TEST_HOME").unwrap());
        assert_eq!(std::env::var_os("HOME").unwrap(), home.as_os_str());
        let mut failures = vec![];
        for cli in ["claude", "codex", "gemini", "pi"] {
            if let Err(e) = agent_cli::discover_skill(
                cli,
                "faro-check",
                &home.join("master/faro-check/SKILL.md"),
            )
            .await
            {
                failures.push(format!("{cli}: {e:#}"));
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
    #[test]
    fn shared_skill_can_be_updated_rolled_back_and_unlinked() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let s = Store {
            root: temp.path().join("skills"),
            claude: home.join(".claude"),
            home,
        };
        let name = "test-a";
        let mut d = Draft {
            name: name.into(),
            description: "示例: test".into(),
            body: "first".into(),
            bot_id: "a".into(),
            task_version: "1".into(),
            runs: vec![1, 2],
        };
        assert!(s.dir("../foo").is_err());
        s.save(d.clone(), 0).unwrap();
        assert!(s.save(d.clone(), 0).is_err());
        let link = s.target(name, "agents").unwrap().path;
        s.distribute(name, "agents", true, 1).unwrap();
        let md = link.join("SKILL.md");
        assert!(fs::read_to_string(&md).unwrap().contains("first"));
        d.body = "second".into();
        s.save(d.clone(), 1).unwrap();
        assert!(fs::read_to_string(&md).unwrap().contains("second"));
        assert!(s.save(d.clone(), 1).is_err());
        s.save(s.history(name, 1).unwrap(), 2).unwrap();
        assert_eq!(s.list().unwrap().0[0].number, 3);
        assert!(fs::read_to_string(&md).unwrap().contains("first"));
        s.distribute(name, "agents", false, 3).unwrap();
        assert!(!link.is_symlink());
        fs::create_dir(&link).unwrap();
        fs::write(&md, "foreign").unwrap();
        for enabled in [true, false] {
            assert!(s.distribute(name, "agents", enabled, 3).is_err());
        }
        assert_eq!(fs::read_to_string(md).unwrap(), "foreign");
        fs::write(s.dir(name).unwrap().join("SKILL.md"), "edited by user").unwrap();
        assert!(s.save(d, 3).is_err());
    }
}
