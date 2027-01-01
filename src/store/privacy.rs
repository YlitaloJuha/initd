//! Profiles contain plaintext transcripts, not just application preferences.
//! Never change the ACL of LocalAppData, project folders or linked targets.
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io,
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT, SetSecurityInfo},
        *,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ALL_ACCESS, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

struct Descriptor(PSECURITY_DESCRIPTOR);

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: this is the single allocation returned by GetSecurityInfo.
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

// SAFETY: the caller must keep the entire ACL allocation live during the query.
unsafe fn entry_count(acl: *const ACL) -> Result<u32> {
    let mut info = ACL_SIZE_INFORMATION::default();
    // Reject malformed lists before using their counts to index entries.
    unsafe {
        ensure!(IsValidAcl(acl) != 0, "Invalid Windows access control list");
        check(GetAclInformation(
            acl,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
            AclSizeInformation,
        ))?;
    }
    Ok(info.AceCount)
}

// DWORD-aligned room for an ACL header and three full-size access-allowed ACEs.
#[repr(align(4))]
struct PrivateAcl([u8; 256]);

impl PrivateAcl {
    fn new(directory: bool) -> Result<Self> {
        let mut acl = Self([0; 256]);
        let flags = if directory {
            OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE
        } else {
            0
        };
        let mut token = null_mut();
        let mut size = 0;
        // SAFETY: the aligned token buffer holds TOKEN_USER plus a maximum-size SID.
        // AddAccessAllowedAceEx copies each SID into the bounded ACL before reuse.
        unsafe {
            check(OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_QUERY,
                &mut token,
            ))?;
            let token = OwnedHandle::from_raw_handle(token);
            let mut user = [0usize; 24];
            check(GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                user.as_mut_ptr().cast(),
                size_of_val(&user) as u32,
                &mut size,
            ))?;
            let sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            let ptr = acl.0.as_mut_ptr().cast();
            check(InitializeAcl(ptr, acl.0.len() as u32, ACL_REVISION))?;
            check(AddAccessAllowedAceEx(
                ptr,
                ACL_REVISION,
                flags,
                FILE_ALL_ACCESS,
                sid,
            ))?;
            for kind in [WinLocalSystemSid, WinBuiltinAdministratorsSid] {
                let mut buf = [0u32; 17];
                size = size_of_val(&buf) as u32;
                let sid = buf.as_mut_ptr().cast();
                check(CreateWellKnownSid(kind, null_mut(), sid, &mut size))?;
                check(AddAccessAllowedAceEx(
                    ptr,
                    ACL_REVISION,
                    flags,
                    FILE_ALL_ACCESS,
                    sid,
                ))?;
            }
        }
        Ok(acl)
    }

    fn matches(&self, file: &File, root: bool) -> Result<bool> {
        let mut descriptor = null_mut();
        let mut actual = null_mut();
        let mut owner = null_mut();
        // SAFETY: GetSecurityInfo returns one LocalFree allocation. The ACL and
        // all ACEs borrowed from it remain valid until the comparison is over.
        unsafe {
            let code = GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                &mut actual,
                null_mut(),
                &mut descriptor,
            );
            if code != 0 {
                return Err(io::Error::from_raw_os_error(code as i32).into());
            }
            let descriptor = Descriptor(descriptor);
            let mut control = 0;
            let mut revision = 0;
            check(GetSecurityDescriptorControl(
                descriptor.0,
                &mut control,
                &mut revision,
            ))?;
            let expected = self.0.as_ptr().cast::<ACL>();
            let expected_count = entry_count(expected)?;
            // An unrecognized owner could change the ACL back. Accept only the
            // three principals in the generated ACL, including admin-owned restores.
            ensure!(
                !owner.is_null()
                    && (0..expected_count).any(|i| {
                        let mut ace = null_mut();
                        GetAce(expected, i, &mut ace) != 0
                            && !ace.is_null()
                            && EqualSid(
                                owner,
                                std::ptr::addr_of_mut!(
                                    (*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart
                                )
                                .cast(),
                            ) != 0
                    }),
                "Unexpected profile owner. Check the restored folder's ownership."
            );
            if actual.is_null() {
                return Ok(false);
            }
            let actual_count = entry_count(actual)?;
            let mut same =
                (!root || control & SE_DACL_PROTECTED != 0) && actual_count == expected_count;
            for index in 0..actual_count {
                let mut a = null_mut();
                check(GetAce(actual, index, &mut a))?;
                let a =
                    std::ptr::NonNull::new(a).context("Missing Windows access control entry")?;
                // Do not discard deny rules or conditional enterprise policies.
                ensure!(
                    (*a.cast::<ACE_HEADER>().as_ptr()).AceType == 0,
                    "Custom profile access policy. Ask your administrator to review this folder."
                );
                if !same {
                    continue;
                }
                let mut b = null_mut();
                check(GetAce(expected, index, &mut b))?;
                let b =
                    std::ptr::NonNull::new(b).context("Missing Windows access control entry")?;
                let n = (*b.cast::<ACE_HEADER>().as_ptr()).AceSize;
                ensure!(
                    usize::from(n) >= size_of::<ACE_HEADER>(),
                    "Truncated Windows access control entry"
                );
                if (*a.cast::<ACE_HEADER>().as_ptr()).AceSize != n {
                    same = false;
                    continue;
                }
                let a = std::slice::from_raw_parts(a.cast::<u8>().as_ptr(), n.into());
                let b = std::slice::from_raw_parts(b.cast::<u8>().as_ptr(), n.into());
                // Inherited children carry the same grants plus this marker.
                same = a[1] & !(INHERITED_ACE as u8) == b[1] && a[2..] == b[2..];
            }
            Ok(same)
        }
    }

    fn apply(&self, file: &File, root: bool) -> Result<()> {
        if self.matches(file, root)? {
            return Ok(());
        }
        // SAFETY: only the DACL is replaced. No owner, group or SACL changes.
        let code = unsafe {
            SetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                self.0.as_ptr().cast(),
                std::ptr::null(),
            )
        };
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code as i32).into());
        }
        ensure!(
            self.matches(file, true)?,
            "Windows did not apply the private permissions"
        );
        Ok(())
    }
}

fn open(path: &Path) -> Result<File> {
    // MAXIMUM_ALLOWED avoids SetSecurityInfo's automatic tree propagation.
    // Visit existing records explicitly, without crossing junctions or hard links.
    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    let file = File::options()
        .access_mode(MAXIMUM_ALLOWED)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file is open and the output buffer is writable.
    check(unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) })?;
    ensure!(
        info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 && info.nNumberOfLinks <= 1,
        "Linked profile entry: {}",
        path.display()
    );
    Ok(file)
}

pub(super) fn protect(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let directories = PrivateAcl::new(true)?;
    let files = PrivateAcl::new(false)?;
    let root = open(dir)?;
    directories.apply(&root, true)?;
    // Also cover files restored into an already secured profile. Leave runtime
    // caches and third-party installations to their own permission managers.
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_ascii_lowercase();
        if matches!(name.to_str(), Some("history" | "media" | "workflows")) {
            for item in walkdir::WalkDir::new(&path).follow_root_links(false) {
                let item = item?;
                let acl = if item.file_type().is_dir() {
                    &directories
                } else {
                    &files
                };
                acl.apply(&open(item.path())?, false)
                    .with_context(|| format!("Securing {}", item.path().display()))?;
            }
        } else if name.to_str().is_some_and(|s| {
            matches!(
                s,
                "sessions.json"
                    | "sessions.previous.json"
                    | "code-usage.json"
                    | "closed-sites.json"
                    | "secrets.json"
                    | "session.lock"
            ) || (s.starts_with("recovered-") && s.ends_with(".json"))
        }) {
            files.apply(&open(&path)?, false)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn validates_acl_before_reading_entry_count() -> Result<()> {
        let mut buffer = PrivateAcl([0; 256]);
        let populated = PrivateAcl::new(false)?;
        // SAFETY: both aligned buffers remain in scope throughout these calls.
        unsafe {
            let acl = buffer.0.as_mut_ptr().cast::<ACL>();
            check(InitializeAcl(acl, buffer.0.len() as u32, ACL_REVISION))?;
            assert_eq!(entry_count(acl)?, 0);
            assert_eq!(entry_count(populated.0.as_ptr().cast())?, 3);
            // The ACL revision must be valid even when it contains no entries.
            (*acl).AclRevision = 0;
            assert!(entry_count(acl).is_err());
        }
        Ok(())
    }

    // Restrict the owner's token to files also readable by BUILTIN\Users.
    // Keep impersonation on this thread and revert before any assertion.
    fn restricted_read(path: &Path) -> Result<io::Result<Vec<u8>>> {
        let mut process = null_mut();
        let mut restricted = null_mut();
        let mut buf = [0u32; 17];
        let mut size = size_of_val(&buf) as u32;
        // SAFETY: token handles transfer to OwnedHandle on success. The SID
        // buffer and list remain live for the entire CreateRestrictedToken call.
        let token = unsafe {
            check(OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_QUERY | TOKEN_DUPLICATE,
                &mut process,
            ))?;
            let process = OwnedHandle::from_raw_handle(process);
            let sid = buf.as_mut_ptr().cast();
            check(CreateWellKnownSid(
                WinBuiltinUsersSid,
                null_mut(),
                sid,
                &mut size,
            ))?;
            let group = SID_AND_ATTRIBUTES {
                Sid: sid,
                Attributes: 0,
            };
            check(CreateRestrictedToken(
                process.as_raw_handle(),
                DISABLE_MAX_PRIVILEGE,
                0,
                null_mut(),
                0,
                null_mut(),
                1,
                &group,
                &mut restricted,
            ))?;
            OwnedHandle::from_raw_handle(restricted)
        };
        // SAFETY: the token remains open until this thread reverts.
        unsafe { check(ImpersonateLoggedOnUser(token.as_raw_handle()))? };
        let result = fs::read(path);
        unsafe { check(RevertToSelf())? };
        Ok(result)
    }

    #[test]
    fn restricted_reader_loses_access_on_restore_and_restart() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("profile");
        let (mut store, mut desk) = Store::open(root.clone())?;
        desk.session_mut().note("saved", false);
        desk.session_mut().draft.text = "draft".into();
        store.save(&mut desk)?;
        store.save(&mut desk)?;
        drop(store);
        let control = temp.path().join("control");
        fs::write(&control, "control")?;
        let paths = [
            root.join("sessions.json"),
            root.join("sessions.previous.json"),
            super::super::log_path(&root, &desk.session().id)?,
            root.join("code-usage.json"),
            root.join("closed-sites.json"),
            root.join("secrets.json"),
            root.join("media/restored.png"),
            root.join("history/restored.tool.txt"),
            root.join("recovered-test.json"),
            root.join("workflows/restored/nested/baseline.bin"),
        ];
        fs::create_dir_all(root.join("workflows/restored/nested"))?;
        for path in &paths[3..] {
            fs::write(path, "restored")?;
        }
        let mut originals = Vec::new();
        for path in paths.iter().chain([&control]) {
            ensure!(
                std::process::Command::new("icacls.exe")
                    .arg(path)
                    .args(["/grant", "*S-1-5-32-545:R"])
                    .output()?
                    .status
                    .success()
            );
            let bytes = fs::read(path)?;
            assert_eq!(restricted_read(path)??, bytes);
            originals.push(bytes);
        }
        for pass in 0..3 {
            let start = std::time::Instant::now();
            let (mut store, mut desk) = Store::open(root.clone())?;
            eprintln!("Restored profile open {pass}: {:?}", start.elapsed());
            assert_eq!(desk.session().history[0].body, "saved");
            assert_eq!(desk.session().draft.text, "draft");
            for (path, original) in paths.iter().zip(&originals) {
                if pass < 2 {
                    assert_eq!(fs::read(path)?, *original);
                }
                assert_eq!(
                    restricted_read(path)?.unwrap_err().kind(),
                    io::ErrorKind::PermissionDenied
                );
            }
            assert_eq!(restricted_read(&control)??, b"control");
            if pass == 1 {
                store.save(&mut desk)?;
            }
        }
        Ok(())
    }

    #[test]
    fn new_and_restored_profile_records_are_private() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("profile");
        let (mut store, mut desk) = Store::open(root.clone())?;
        desk.session_mut().draft.text = "draft".into();
        desk.session_mut().note("saved", false);
        store.save(&mut desk)?;
        store.save(&mut desk)?;
        drop(store);
        let files = PrivateAcl::new(false)?;
        let dirs = PrivateAcl::new(true)?;
        assert!(dirs.matches(&open(&root)?, true)?);
        for item in walkdir::WalkDir::new(&root).min_depth(1) {
            let item = item?;
            let acl = if item.file_type().is_dir() {
                &dirs
            } else {
                &files
            };
            assert!(
                acl.matches(&open(item.path())?, false)?,
                "{}",
                item.path().display()
            );
        }
        let restored = temp.path().join("restored");
        fs::write(&restored, "attachment")?;
        let target = root.join("media").join("restored.png");
        fs::rename(restored, &target)?;
        let (_store, desk) = Store::open(root.clone())?;
        assert_eq!(desk.session().draft.text, "draft");
        assert_eq!(desk.session().history[0].body, "saved");
        assert_eq!(fs::read_to_string(&target)?, "attachment");
        assert!(files.matches(&open(&target)?, false)?);
        Ok(())
    }

    #[test]
    fn existing_private_records_migrate_without_changing_siblings() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("profile");
        let pending = dir.join("workflows").join("edit.pending");
        fs::create_dir_all(&pending)?;
        let original = pending.join("0.before");
        fs::write(&original, "baseline")?;
        let outside = temp.path().join("project.txt");
        fs::write(&outside, "unchanged")?;
        let files = PrivateAcl::new(false)?;
        let before = files.matches(&open(&outside)?, false)?;
        protect(&dir)?;
        assert!(files.matches(&open(&original)?, false)?);
        assert_eq!(fs::read_to_string(&original)?, "baseline");
        assert_eq!(before, files.matches(&open(&outside)?, false)?);
        Ok(())
    }

    #[test]
    fn refuses_hard_link_without_restricting_the_external_file() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("profile");
        fs::create_dir_all(root.join("history"))?;
        let outside = temp.path().join("project.txt");
        fs::write(&outside, "unrelated")?;
        let files = PrivateAcl::new(false)?;
        let handle = open(&outside)?;
        let before = files.matches(&handle, false)?;
        fs::hard_link(&outside, root.join("history").join("alias"))?;
        assert!(protect(&root).is_err());
        assert_eq!(before, files.matches(&handle, false)?);
        assert_eq!(fs::read_to_string(&outside)?, "unrelated");
        Ok(())
    }
}
