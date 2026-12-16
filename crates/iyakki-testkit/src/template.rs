//! Cheap fixtures (docs/development/TEST-FRAMEWORK.md, rule 5f). A prepared data folder (a profile store with accounts, an unpacked image)
//! is made ONCE per test program as a read-only template and then copied into each test's private root. The copy is a reflink where the
//! file system can do it (btrfs, XFS, APFS: instant, and a write to the copy never reaches the template) and a plain copy elsewhere. Big
//! files that no test writes in place can be hard-linked instead ([`Template::link_into`]: the links are read-only).

use std::path::{Path, PathBuf};

/// A read-only folder that tests copy from.
#[derive(Clone, Debug)]
pub struct Template {
    dir: PathBuf,
}

/// How a copy was made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CopyStats {
    pub files: usize,
    pub reflinked: usize,
    pub copied: usize,
    pub linked: usize,
}

fn set_mode(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode));
}

fn each_file(dir: &Path, rel: &Path, f: &mut dyn FnMut(&Path, bool)) {
    let Ok(rd) = std::fs::read_dir(dir.join(rel)) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let r = rel.join(e.file_name());
        let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
        f(&r, is_dir);
        if is_dir {
            each_file(dir, &r, f);
        }
    }
}

impl Template {
    /// The template named `key`: `populate` fills an empty folder the first time a test of this program asks; the files are then made
    /// read-only so that no test changes what the others copy.
    pub fn build(key: &str, populate: impl FnOnce(&Path)) -> Template {
        let dir = crate::build::build_once(&format!("template:{key}"), |root| {
            let dir = root.join("t");
            std::fs::create_dir_all(&dir).expect("the template folder");
            populate(&dir);
            each_file(&dir, Path::new(""), &mut |rel, is_dir| {
                if !is_dir {
                    set_mode(&dir.join(rel), 0o444);
                }
            });
            dir
        });
        Template { dir }
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }

    fn place(&self, dest: &Path, link: bool) -> CopyStats {
        let mut st = CopyStats::default();
        std::fs::create_dir_all(dest).unwrap_or_else(|e| panic!("testkit template: {}: {e}", dest.display()));
        each_file(&self.dir, Path::new(""), &mut |rel, is_dir| {
            let (from, to) = (self.dir.join(rel), dest.join(rel));
            if is_dir {
                std::fs::create_dir_all(&to).unwrap_or_else(|e| panic!("testkit template: {}: {e}", to.display()));
                return;
            }
            st.files += 1;
            if link && std::fs::hard_link(&from, &to).is_ok() {
                st.linked += 1;
            } else if crate::os::reflink(&from, &to) {
                st.reflinked += 1;
                set_mode(&to, 0o644);
            } else {
                std::fs::copy(&from, &to).unwrap_or_else(|e| panic!("testkit template: copy {} to {}: {e}", from.display(), to.display()));
                st.copied += 1;
                set_mode(&to, 0o644);
            }
        });
        st
    }

    /// Copies the template into `dest` (created). The copies are the test's own: writable, and a write never reaches the template.
    pub fn copy_into(&self, dest: &Path) -> CopyStats {
        self.place(dest, false)
    }

    /// Hard-links the template's files into `dest`: instant on every file system, for data that is only READ or replaced as a whole (a
    /// rename over the link). The links are read-only: a write in place would change the template for every test, so it is refused.
    pub fn link_into(&self, dest: &Path) -> CopyStats {
        self.place(dest, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn a_template_is_made_once_and_every_test_gets_a_copy_of_its_own_that_it_may_change() {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let make = || {
            Template::build("selftest-profiles", |d| {
                MADE.fetch_add(1, Ordering::SeqCst);
                std::fs::create_dir_all(d.join("users/alice")).unwrap();
                std::fs::write(d.join("users/alice/profile.json"), br#"{"name":"alice"}"#).unwrap();
                std::fs::write(d.join("image.bin"), vec![7u8; 4096]).unwrap();
            })
        };
        let (a, b) = (crate::root::TestRoot::new("ta"), crate::root::TestRoot::new("tb"));
        let st = make().copy_into(&a.join("data"));
        make().copy_into(&b.join("data"));
        assert_eq!((MADE.load(Ordering::SeqCst), st.files, st.reflinked + st.copied), (1, 2, 2));
        // one test changes its copy: the other test and the template still read the original
        std::fs::write(a.join("data/users/alice/profile.json"), b"changed").unwrap();
        assert_eq!(std::fs::read(b.join("data/users/alice/profile.json")).unwrap(), br#"{"name":"alice"}"#);
        assert_eq!(std::fs::read(make().path().join("users/alice/profile.json")).unwrap(), br#"{"name":"alice"}"#);
        // links: instant, read-only (a write in place is refused, so the template cannot be changed through one)
        let c = crate::root::TestRoot::new("tc");
        let st = make().link_into(&c.join("img"));
        assert_eq!(st.files, 2);
        if st.linked == 2 {
            // SAFETY: geteuid has no arguments and cannot fail (root may write a read-only file: the check is for everybody else).
            let root = unsafe { libc::geteuid() } == 0;
            assert!(std::fs::OpenOptions::new().write(true).open(c.join("img/image.bin")).is_err() || root, "a linked file is read-only");
        }
        assert_eq!(std::fs::read(c.join("img/image.bin")).unwrap().len(), 4096);
    }
}
