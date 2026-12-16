use super::*;
use crate::model::{BOTH, Draft, Order, normalise};
use std::{fs, os::unix::fs::PermissionsExt, time::Instant};

pub(crate) struct Fixture {
    _temp: tempfile::TempDir,
    pub root: PathBuf,
    pub providers: [Installation; 2],
}
impl Fixture {
    pub fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?.join("project with spaces");
        fs::create_dir(&root)?;
        fs::write(root.join("app.txt"), "original\n")?;
        let exe = dir.path().join("cli");
        fs::write(
            &exe,
            include_str!("../../scripts/fixtures/rust-providers.py"),
        )?;
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700))?;
        let providers = BOTH.map(|_| Installation {
            exe: exe.clone(),
            signed_in: true,
            ..Default::default()
        });
        Ok(Self {
            _temp: dir,
            root,
            providers,
        })
    }
    pub fn launch(
        &self,
        s: &mut Session,
        route: Route,
        prompt: &str,
        ctx: &egui::Context,
    ) -> Result<Job> {
        let mut order = Order::new(route);
        order.compact = prompt == "/compact";
        let mut images = vec![];
        if prompt == "image" {
            images.push(crate::media::store(
                self._temp.path(),
                image::RgbaImage::new(1, 1),
            )?);
        }
        let pending = Pending {
            order,
            draft: Draft {
                text: prompt.into(),
                images,
                ..Draft::default()
            },
        };
        s.push(pending)?;
        let task = s.take_turn().unwrap();
        Ok(Job::start(
            Prepared::from(&task, s, &self.providers)?,
            ctx.clone(),
        ))
    }
}

pub(crate) fn wait_for(
    job: &mut Job,
    s: &mut Session,
    ctx: &egui::Context,
    ready: impl Fn(&Job) -> bool,
) -> Result<bool> {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let finished = job.drain(s, ctx);
        if finished || ready(job) {
            return Ok(finished);
        }
        ensure!(Instant::now() < deadline, "no response");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn duet_preflight_needs_both_providers_before_starting_either() -> Result<()> {
    let mut f = Fixture::new()?;
    let s = Session::new(vec![f.root.clone()], Route::Duet);
    let mut task = Pending {
        order: s.order.clone(),
        draft: Draft {
            text: "Review".into(),
            ..Default::default()
        },
    };
    for p in BOTH {
        f.providers[p as usize].signed_in = false;
        task.order.route = Route::Duet;
        assert!(Prepared::from(&task, &s, &f.providers).is_err());
        let other = BOTH[1 - p as usize];
        task.order.route = Route::Single(other);
        assert!(Prepared::from(&task, &s, &f.providers).is_ok());
        f.providers[p as usize].signed_in = true;
    }
    Ok(())
}
#[test]
fn actual_pipes_resume_deny_image_and_compact() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let mut s = Session::new(vec![f.root.clone()], Route::Duet);
    for text in ["  untouched\n", "resume", "image", "permission", "/compact"] {
        for p in BOTH {
            let i = p as usize;
            let mut j = f.launch(&mut s, Route::Single(p), text, &ctx)?;
            if text == "permission" {
                assert!(!wait_for(&mut j, &mut s, &ctx, |j| j.sides[i]
                    .ask
                    .is_some())?);
                let (_, tx) = j.sides[i].ask.take().unwrap();
                tx.send(false)?;
            }
            assert!(wait_for(&mut j, &mut s, &ctx, |_| false)?);
            let line = s.history.last().unwrap();
            assert!(!line.failed, "{}", line.body);
            assert_eq!(line.body, text);
            assert_eq!(s.threads[i].usage.used, Some(42));
            assert_eq!(s.threads[i].usage.limit, Some(100000));
            assert!(j.sides[i].agents.contains_key("child"));
        }
    }
    assert_eq!(s.threads[0].id.as_deref(), Some("claude-thread"));
    assert_eq!(s.threads[1].id.as_deref(), Some("codex-thread"));
    assert_eq!(s.subsessions.len(), 2);
    assert_eq!(s.ledger.records.len(), 10);
    let c = &s.ledger.records[0].charges[0];
    assert_eq!(c.usd, Some(0.012));
    assert_eq!(c.tokens.unwrap().total(), 45);
    assert_eq!(s.ledger.limits[0][0].used, Some(40.));
    let x = &s.ledger.records[1].charges[0];
    assert_eq!(x.model, "fixture-codex");
    assert_eq!(x.tokens.unwrap().total(), 42);
    Ok(())
}
#[test]
fn duet_waits_for_choice_and_applies_only_the_selected_provider() -> Result<()> {
    let ctx = egui::Context::default();
    for choice in [None, Some(Provider::Claude), Some(Provider::Codex)] {
        let f = Fixture::new()?;
        let app = f.root.join("app.txt");
        let mut s = Session::new(vec![f.root.clone()], Route::Duet);
        s.threads[0].id = Some("previous".into());
        let mut j = f.launch(&mut s, Route::Duet, "Implement the change.\n", &ctx)?;
        assert!(!wait_for(&mut j, &mut s, &ctx, |j| j.review.is_some())?);
        let review = j.review.as_ref().unwrap();
        assert_eq!(s.ledger.records.len(), 2);
        assert!(s.ledger.records.iter().all(|r| r.duet));
        assert_ne!(s.ledger.records[0].provider, s.ledger.records[1].provider);
        assert_eq!(review.errors, [None, None]);
        assert!(review.changes.iter().all(|c| c.len() == 1));
        assert_eq!(s.threads[0].id.as_deref(), Some("previous"));
        assert_eq!(s.threads[1].id, None);
        assert!(s.interrupted);
        assert_eq!(fs::read_to_string(&app)?, "original\n");
        if let Some(p) = choice {
            j.accept(p, ctx.clone())?;
            assert!(wait_for(&mut j, &mut s, &ctx, |_| false)?);
            assert!(s.history.iter().any(|entry| entry.files.contains(&app)));
            assert_eq!(
                fs::read_to_string(&app)?,
                format!("solution from {}\n", p.name())
            );
        } else {
            drop(j);
            assert_eq!(fs::read_to_string(&app)?, "original\n");
        }
    }
    Ok(())
}
#[test]
fn delayed_accept_protects_external_edits_and_keeps_review() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    let mut s = Session::new(vec![f.root.clone()], Route::Duet);
    let mut j = f.launch(&mut s, Route::Duet, "Implement the change.\n", &ctx)?;
    assert!(!wait_for(&mut j, &mut s, &ctx, |j| j.review.is_some())?);
    let file = f.root.join("app.txt");
    fs::write(&file, "outside editor")?;
    j.accept(Provider::Claude, ctx.clone())?;
    assert!(!wait_for(&mut j, &mut s, &ctx, |j| j.review.is_some())?);
    assert!(j.conflict.as_deref().unwrap().contains("Conflict"));
    assert_eq!(fs::read_to_string(file)?, "outside editor");
    assert!(s.interrupted);
    Ok(())
}
#[test]
fn stop_interrupts_both_kinds_of_child_and_pauses_queue() -> Result<()> {
    let f = Fixture::new()?;
    let ctx = egui::Context::default();
    for p in BOTH {
        let mut s = Session::new(vec![f.root.clone()], Route::Single(p));
        let mut j = f.launch(&mut s, Route::Single(p), "stop", &ctx)?;
        let start = Instant::now();
        while s.threads[p as usize].id.is_none() {
            assert!(!j.drain(&mut s, &ctx));
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(5));
        }
        j.stop();
        assert!(wait_for(&mut j, &mut s, &ctx, |_| false)?);
        assert!(s.paused && s.history.last().unwrap().failed);
    }
    Ok(())
}
