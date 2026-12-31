use super::*;
use std::fs;
use std::io::Write;

fn write_file(dir: &std::path::Path, name: &str, contents: &[u8]) {
    let mut f = fs::File::create(dir.join(name)).expect("create test file");
    f.write_all(contents).expect("write test file contents");
}

// SPEC-0300-0009 AC-20 (R-33): name sort is case-insensitive.
#[test]
fn ac20_name_sort_is_case_insensitive() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(dir.path(), "banana.txt", b"1");
    write_file(dir.path(), "Apple.txt", b"1");
    write_file(dir.path(), "cherry.txt", b"1");

    let entries = fs_list_dir(dir.path(), false, "name", "asc").expect("fs_list_dir");
    let names: Vec<_> = entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, vec!["Apple.txt", "banana.txt", "cherry.txt"]);
}

#[test]
fn ac20_name_sort_desc_reverses_the_case_insensitive_order() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(dir.path(), "banana.txt", b"1");
    write_file(dir.path(), "Apple.txt", b"1");
    write_file(dir.path(), "cherry.txt", b"1");

    let entries = fs_list_dir(dir.path(), false, "name", "desc").expect("fs_list_dir");
    let names: Vec<_> = entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, vec!["cherry.txt", "banana.txt", "Apple.txt"]);
}

// SPEC-0300-0009 AC-21 (R-33): size sort is a numeric byte-count comparison.
#[test]
fn ac21_size_sort_is_numeric_not_lexicographic() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(dir.path(), "small.bin", &[0u8; 9]); // 9 bytes
    write_file(dir.path(), "large.bin", &[0u8; 100]); // 100 bytes (lexicographically "1..." < "9...")
    write_file(dir.path(), "medium.bin", &[0u8; 20]); // 20 bytes

    let entries = fs_list_dir(dir.path(), false, "size", "asc").expect("fs_list_dir");
    let names: Vec<_> = entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, vec!["small.bin", "medium.bin", "large.bin"]);
}

// SPEC-0300-0009 AC-13: directories show an empty size, never a numeric one.
#[test]
fn ac13_directory_size_is_empty() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir(dir.path().join("subdir")).expect("create subdir");

    let entries = fs_list_dir(dir.path(), false, "name", "asc").expect("fs_list_dir");
    let subdir = entries
        .iter()
        .find(|e| e.name == "subdir")
        .expect("subdir entry present");
    assert_eq!(
        subdir.size, 0,
        "directory entries must not carry a file size"
    );
    assert!(matches!(subdir.entry_type, EntryType::Dir));
}

// SPEC-0300-0009 AC-22 (R-33): type sort groups directories first, then
// orders by (lowercased) extension, then by (lowercased) name.
#[test]
fn ac22_type_sort_groups_dirs_first_then_ext_then_name() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir(dir.path().join("zdir")).expect("create dir");
    fs::create_dir(dir.path().join("adir")).expect("create dir");
    write_file(dir.path(), "b.TXT", b"1"); // ext should be compared case-insensitively
    write_file(dir.path(), "a.txt", b"1");
    write_file(dir.path(), "c.md", b"1");

    let entries = fs_list_dir(dir.path(), false, "type", "asc").expect("fs_list_dir");
    let names: Vec<_> = entries.iter().map(|e| e.name.clone()).collect();
    // Directories first (alphabetical among themselves via the 3rd-stage name
    // comparison), then files grouped by extension (md before txt), then by
    // name within the same extension.
    assert_eq!(names, vec!["adir", "zdir", "c.md", "a.txt", "b.TXT"]);
}

// SPEC-0300-0009 R-74: `show_hidden` controls whether dotfiles are enumerated.
#[test]
fn show_hidden_false_excludes_dotfiles() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(dir.path(), "visible.txt", b"1");
    write_file(dir.path(), ".hidden.txt", b"1");

    let entries = fs_list_dir(dir.path(), false, "name", "asc").expect("fs_list_dir");
    let names: Vec<_> = entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, vec!["visible.txt"]);
}

#[test]
fn show_hidden_true_includes_dotfiles_and_marks_hidden_flag() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(dir.path(), "visible.txt", b"1");
    write_file(dir.path(), ".hidden.txt", b"1");

    let entries = fs_list_dir(dir.path(), true, "name", "asc").expect("fs_list_dir");
    let hidden_entry = entries
        .iter()
        .find(|e| e.name == ".hidden.txt")
        .expect(".hidden.txt present");
    assert!(hidden_entry.hidden);
    let visible_entry = entries
        .iter()
        .find(|e| e.name == "visible.txt")
        .expect("visible.txt present");
    assert!(!visible_entry.hidden);
}

// SPEC-0300-0009 AC-56 / R-71: Entry carries exactly the 7 specified fields,
// and fs_list_dir is the single enumeration command (4-argument signature).
#[test]
fn ac56_entry_has_the_seven_specified_fields() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(dir.path(), "a.txt", b"hello");

    let entries = fs_list_dir(dir.path(), false, "name", "asc").expect("fs_list_dir");
    let entry = entries.into_iter().next().expect("one entry");

    // Field access below is itself the compile-time assertion that Entry
    // exposes exactly these 7 fields with plausible types.
    let _name: String = entry.name;
    let _path: std::path::PathBuf = entry.path;
    let _entry_type: EntryType = entry.entry_type;
    let _size: u64 = entry.size;
    let _modified: String = entry.modified;
    let _hidden: bool = entry.hidden;
    let _ext: String = entry.ext;
}

#[test]
fn ac56_ext_is_extracted_without_the_leading_dot() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(dir.path(), "a.txt", b"hello");

    let entries = fs_list_dir(dir.path(), false, "name", "asc").expect("fs_list_dir");
    let entry = entries
        .into_iter()
        .find(|e| e.name == "a.txt")
        .expect("a.txt present");
    assert_eq!(entry.ext, "txt");
}

#[test]
fn natural_sort_orders_numbers_numerically() {
    assert_eq!(compare_natural("file2.txt", "file10.txt"), Ordering::Less);
    assert_eq!(
        compare_natural("file10.txt", "file2.txt"),
        Ordering::Greater
    );
    assert_eq!(compare_natural("file1.txt", "file2.txt"), Ordering::Less);
    assert_eq!(compare_natural("file1.txt", "file1.txt"), Ordering::Equal);
}

#[test]
fn dirs_first_groups_directories_ahead_of_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::create_dir(dir.path().join("z_dir")).expect("create dir");
    write_file(dir.path(), "a_file.txt", b"1");

    // With dirs_first = true
    let entries =
        fs_list_dir_with_options(dir.path(), false, "name", "asc", true, true).expect("fs_list");
    let names: Vec<_> = entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, vec!["z_dir", "a_file.txt"]);

    // With dirs_first = false
    let entries =
        fs_list_dir_with_options(dir.path(), false, "name", "asc", false, true).expect("fs_list");
    let names: Vec<_> = entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, vec!["a_file.txt", "z_dir"]);
}

// Differential tests preserve the previous rules, including stable ties,
// Unicode case folding, numeric padding and overflow.
fn sample_entries() -> Vec<Entry> {
    let names = [
        "a",
        "A",
        "a2",
        "a02",
        "a10",
        "日本語2",
        "日本語10",
        "İ",
        "i\u{307}",
        "Σ.txt",
        "σ.TXT",
        "ς.txt",
        "ß",
        "SS",
        ".hidden",
        "é",
        "É",
        "😀10",
        "a18446744073709551616",
        "a99999999999999999999",
        "a0",
        "a00",
        "a٢",
        "a２",
    ];
    names
        .iter()
        .enumerate()
        .map(|(i, name)| Entry {
            name: (*name).to_string(),
            path: PathBuf::from(name),
            entry_type: if i % 3 == 0 {
                EntryType::Dir
            } else {
                EntryType::File
            },
            size: (i % 4) as u64,
            modified: format!("{:020}", i % 5),
            hidden: name.starts_with('.'),
            ext: extract_ext(name, i % 3 == 0),
        })
        .collect()
}

#[test]
fn natural_comparison_preserves_unicode_numbers_and_ties() {
    let entries = sample_entries();
    for a in &entries {
        for b in &entries {
            assert_eq!(
                compare_natural(&a.name, &b.name),
                legacy_natural(&a.name, &b.name),
                "{} vs {}",
                a.name,
                b.name
            );
        }
    }
}

#[test]
fn all_sort_options_preserve_previous_order_and_stable_ties() {
    for key in ["name", "type", "size", "modified", "unknown"] {
        for order in ["asc", "desc"] {
            for dirs_first in [false, true] {
                for natural in [false, true] {
                    let mut actual = sample_entries();
                    let mut expected = actual.clone();
                    expected.sort_by(|a, b| {
                        if dirs_first {
                            let group = (a.entry_type != EntryType::Dir)
                                .cmp(&(b.entry_type != EntryType::Dir));
                            if group != Ordering::Equal {
                                return group;
                            }
                        }
                        let text = |a: &str, b: &str| {
                            if natural {
                                legacy_natural(a, b)
                            } else {
                                a.to_lowercase().cmp(&b.to_lowercase())
                            }
                        };
                        let cmp = match key {
                            "size" => a.size.cmp(&b.size),
                            "modified" => a.modified.cmp(&b.modified),
                            "type" => text(&a.ext, &b.ext).then_with(|| text(&a.name, &b.name)),
                            _ => text(&a.name, &b.name),
                        };
                        if order == "desc" {
                            cmp.reverse()
                        } else {
                            cmp
                        }
                    });
                    sort_entries_with_options(&mut actual, key, order, dirs_first, natural);
                    assert_eq!(
                        actual.iter().map(|e| &e.path).collect::<Vec<_>>(),
                        expected.iter().map(|e| &e.path).collect::<Vec<_>>(),
                        "{key} {order} dirs_first={dirs_first} natural={natural}"
                    );
                }
            }
        }
    }
}

fn legacy_natural(a: &str, b: &str) -> Ordering {
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();

    while let (Some(&ca), Some(&cb)) = (a_chars.peek(), b_chars.peek()) {
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let mut na: u64 = 0;
            let mut num_digits_a = 0;
            while let Some(&c) = a_chars.peek() {
                if let Some(d) = c.to_digit(10) {
                    na = na.saturating_mul(10).saturating_add(d as u64);
                    num_digits_a += 1;
                    a_chars.next();
                } else {
                    break;
                }
            }

            let mut nb: u64 = 0;
            let mut num_digits_b = 0;
            while let Some(&c) = b_chars.peek() {
                if let Some(d) = c.to_digit(10) {
                    nb = nb.saturating_mul(10).saturating_add(d as u64);
                    num_digits_b += 1;
                    b_chars.next();
                } else {
                    break;
                }
            }

            if na != nb {
                return na.cmp(&nb);
            }
            if num_digits_a != num_digits_b {
                return num_digits_a.cmp(&num_digits_b);
            }
        } else {
            let lower_a = ca.to_lowercase().collect::<Vec<_>>();
            let lower_b = cb.to_lowercase().collect::<Vec<_>>();
            if lower_a != lower_b {
                return lower_a.cmp(&lower_b);
            }
            a_chars.next();
            b_chars.next();
        }
    }

    match (a_chars.peek(), b_chars.peek()) {
        (None, None) => a.cmp(b),
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(_), Some(_)) => unreachable!(),
    }
}
