use sigmaos_ed::Editor;
use std::io::Cursor;

fn ed_with(lines: &[&str]) -> Editor {
    let mut e = Editor::new();
    e.lines = lines.iter().map(|s| s.to_string()).collect();
    e.current = 1;
    e
}

fn exec(e: &mut Editor, cmd: &str, input: &str) -> String {
    let mut inp = Cursor::new(input.as_bytes().to_vec());
    let mut out = Cursor::new(Vec::new());
    let _ = e.execute(cmd, &mut inp, &mut out);
    String::from_utf8(out.into_inner()).unwrap()
}

#[test]
fn append_and_print() {
    let mut e = ed_with(&["one", "two"]);
    e.current = 2;
    let _ = exec(&mut e, "a", "three\nfour\n.\n");
    assert_eq!(e.lines, vec!["one", "two", "three", "four"]);
    assert_eq!(e.current, 4);
    let out = exec(&mut e, "1,2p", "");
    assert_eq!(out, "one\ntwo\n");
}

#[test]
fn insert_and_delete() {
    let mut e = ed_with(&["a", "b", "c"]);
    let _ = exec(&mut e, "2i", "X\n.\n");
    assert_eq!(e.lines, vec!["a", "X", "b", "c"]);
    let _ = exec(&mut e, "2d", "");
    assert_eq!(e.lines, vec!["a", "b", "c"]);
}

#[test]
fn change_range() {
    let mut e = ed_with(&["a", "b", "c", "d"]);
    let _ = exec(&mut e, "2,3c", "NEW\n.\n");
    assert_eq!(e.lines, vec!["a", "NEW", "d"]);
}

#[test]
fn numbered_and_equals() {
    let mut e = ed_with(&["x", "y", "z"]);
    let out = exec(&mut e, "2n", "");
    assert!(out.contains('2'));
    assert!(out.contains("y"));
    let out = exec(&mut e, "$=", "");
    assert_eq!(out.trim(), "3");
}

#[test]
fn substitute_basic() {
    let mut e = ed_with(&["hello world", "hello again"]);
    let changed = {
        let mut inp = Cursor::new(Vec::new());
        let mut out = Cursor::new(Vec::new());
        e.execute("%s/hello/hi/g", &mut inp, &mut out).unwrap();
        true
    };
    let _ = changed;
    assert_eq!(e.lines[0], "hi world");
    assert_eq!(e.lines[1], "hi again");
}

#[test]
fn substitute_no_match_errors() {
    let mut e = ed_with(&["abc"]);
    let mut inp = Cursor::new(Vec::new());
    let mut out = Cursor::new(Vec::new());
    e.execute("s/zzz/yyy/", &mut inp, &mut out).unwrap();
    assert_eq!(String::from_utf8(out.into_inner()).unwrap().trim(), "?");
    assert_eq!(e.lines[0], "abc");
}

#[test]
fn search_forward() {
    let mut e = ed_with(&["foo", "bar", "baz"]);
    e.current = 1;
    let out = exec(&mut e, "/baz/", "");
    assert!(out.contains("baz"));
    assert_eq!(e.current, 3);
}

#[test]
fn write_and_read_file() {
    let dir = std::env::temp_dir().join(format!("edtest{}", std::process::id()));
    let f = dir.join("t.txt");
    std::fs::create_dir_all(&dir).unwrap();
    let mut e = ed_with(&["line1", "line2"]);
    {
        let mut inp = Cursor::new(Vec::new());
        let mut out = Cursor::new(Vec::new());
        e.execute(&format!("w {}", f.display()), &mut inp, &mut out)
            .unwrap();
    }
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "line1\nline2\n");
    let mut e2 = Editor::new();
    e2.load(&f).unwrap();
    assert_eq!(e2.lines, vec!["line1", "line2"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn move_and_join() {
    let mut e = ed_with(&["a", "b", "c", "d"]);
    let _ = exec(&mut e, "1m3", ""); // move line1 after line3
    assert_eq!(e.lines, vec!["b", "c", "a", "d"]);
    let _ = exec(&mut e, "1,2j$", "");
    assert_eq!(e.lines, vec!["a", "d", "b c"]);
}

#[test]
fn undo_restores() {
    let mut e = ed_with(&["a", "b"]);
    let _ = exec(&mut e, "1d", "");
    assert_eq!(e.lines, vec!["b"]);
    let _ = exec(&mut e, "u", "");
    assert_eq!(e.lines, vec!["a", "b"]);
}
