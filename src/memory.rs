//! Giving memory back while the popup is hidden.

/// A read-only file mapping of this process.
#[derive(Debug, PartialEq, Eq)]
pub struct FileMapping {
    pub start: usize,
    pub end: usize,
    /// No page of it is a private copy: every page is the file's own, so unmapping it loses nothing.
    pub clean: bool,
}

/// Gives back this process's file-backed pages (the binary, fonts, libraries). The kernel is asked
/// to reclaim them, which reads them back from disk on the next show and skips pages other processes
/// map too; mappings with no private copies are then unmapped, which drops their pages from this
/// process whoever else maps them, and the next touch faults them in from the page cache.
pub fn drop_file_pages() {
    let Ok(smaps) = std::fs::read_to_string("/proc/self/smaps") else {
        return;
    };
    for m in file_mappings(&smaps) {
        let len = m.end - m.start;
        // SAFETY: MADV_PAGEOUT only reclaims pages; contents stay valid and are faulted back in.
        unsafe {
            libc::madvise(m.start as *mut libc::c_void, len, libc::MADV_PAGEOUT);
        }
        if m.clean {
            // SAFETY: a mapping without a private copy holds only the file's pages, which fault
            // back in unchanged. A relocated or written page would be lost, hence the check.
            unsafe {
                libc::madvise(m.start as *mut libc::c_void, len, libc::MADV_DONTNEED);
            }
        }
    }
}

/// The mappings of `/proc/PID/smaps` text that map a file and are not writable: code, read-only
/// data and mapped fonts. Writable private mappings (relocated data, the heap) are left.
fn file_mappings(smaps: &str) -> Vec<FileMapping> {
    let mut out: Vec<FileMapping> = Vec::new();
    let mut current: Option<FileMapping> = None;
    for line in smaps.lines() {
        if let Some(field) = line.strip_prefix("Anonymous:") {
            if let Some(m) = current.as_mut() {
                m.clean = field.trim().starts_with("0 kB");
            }
            continue;
        }
        let mut f = line.split_whitespace();
        let (Some(range), Some(perms)) = (f.next(), f.next()) else {
            continue;
        };
        if !range.contains('-') || perms.len() != 4 {
            continue; // a field line such as "Rss:    4 kB"
        }
        out.extend(current.take());
        let _offset = f.next();
        let _dev = f.next();
        let inode: Option<u64> = f.next().and_then(|i| i.parse().ok());
        let path = f.next();
        let wanted = inode.is_some_and(|i| i != 0)
            && path.is_some_and(|p| p.starts_with('/'))
            && perms.as_bytes()[1] != b'w';
        let (a, b) = range.split_once('-').unwrap_or(("", ""));
        if let (true, Ok(start), Ok(end)) = (
            wanted,
            usize::from_str_radix(a, 16),
            usize::from_str_radix(b, 16),
        ) {
            current = Some(FileMapping {
                start,
                end,
                clean: false,
            });
        }
    }
    out.extend(current);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMAPS: &str = "\
55d0c8a00000-55d0c8a21000 r--p 00000000 08:01 1234 /usr/bin/prog
Size:                132 kB
Rss:                 132 kB
Anonymous:             0 kB
55d0c8a21000-55d0c9400000 r-xp 00021000 08:01 1234 /usr/bin/prog
Rss:                4000 kB
Anonymous:             0 kB
55d0c9400000-55d0c9500000 rw-p 00a00000 08:01 1234 /usr/bin/prog
Anonymous:            64 kB
55d0c9500000-55d0c9600000 rw-p 00000000 00:00 0 [heap]
Anonymous:           900 kB
7f0000000000-7f0000100000 r--s 00000000 08:01 99 /usr/share/fonts/x.ttf
Anonymous:             0 kB
7f0000200000-7f0000300000 r--p 00000000 08:01 77 /usr/lib/libz.so
Anonymous:            12 kB
7f0000400000-7f0000500000 r--p 00000000 00:00 0
Anonymous:             0 kB
7ffd00000000-7ffd00021000 rw-p 00000000 00:00 0 [stack]
Anonymous:             8 kB
";

    fn m(start: usize, end: usize, clean: bool) -> FileMapping {
        FileMapping { start, end, clean }
    }

    #[test]
    fn only_read_only_file_mappings_are_listed() {
        assert_eq!(
            file_mappings(SMAPS),
            vec![
                m(0x55d0c8a00000, 0x55d0c8a21000, true),
                m(0x55d0c8a21000, 0x55d0c9400000, true),
                m(0x7f0000000000, 0x7f0000100000, true),
                // Relocated data: a private copy exists, so it must not be unmapped.
                m(0x7f0000200000, 0x7f0000300000, false),
            ]
        );
    }

    #[test]
    fn a_line_without_a_path_or_with_a_bad_number_is_skipped() {
        assert!(file_mappings("garbage\n\nzz-yy r--p 0 0:0 1 /x\nAnonymous: 0 kB\n").is_empty());
    }
}
