//! SigmaOS-ed — ed(1)-compatible line editor engine.
//!
//! Implements the POSIX ed command language: line addressing
//! (`n`, `$`, `.`, `+n`, `-n`, `/re/`, `?re?`, `%`, ranges `a,b`),
//! text commands (`a i c d p n l =`), file commands (`e E f r w`),
//! `s` substitution, `m t k j z`, shell escape `!`, and `u` undo.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use regex::Regex;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

/// Errors raised by this component.
#[derive(Debug, thiserror::Error)]
pub enum ComponentError {
    /// I/O failure.
    #[error("{0}")]
    Io(#[from] io::Error),
    /// Invalid address or command.
    #[error("invalid address")]
    BadAddress,
    /// Command not implemented.
    #[error("not implemented: {0}")]
    Unimplemented(String),
}

/// Result alias.
pub type ComponentResult<T> = Result<T, ComponentError>;

/// Editor state: buffer + cursor + filename + dirty flag + undo.
#[derive(Debug)]
pub struct Editor {
    /// Buffer lines (no trailing newlines).
    pub lines: Vec<String>,
    /// Current line number (1-based; 0 = before first line).
    pub current: usize,
    /// Last line affected by `s`/`t` checks.
    pub last_repl: bool,
    /// File being edited.
    pub filename: Option<PathBuf>,
    /// Unsaved changes.
    pub modified: bool,
    /// Single-level undo snapshot.
    undo: Option<(Vec<String>, usize)>,
}

impl Editor {
    /// New empty editor.
    pub fn new() -> Self {
        Self {
            lines: Vec::new(),
            current: 0,
            last_repl: false,
            filename: None,
            modified: false,
            undo: None,
        }
    }

    /// Load file into buffer.
    pub fn load(&mut self, path: &PathBuf) -> ComponentResult<()> {
        let data = fs::read_to_string(path)?;
        self.lines = data.lines().map(|l| l.to_string()).collect();
        if data.ends_with('\n') || data.is_empty() {
            // lines() already drops the final empty; nothing extra needed
        }
        self.current = if self.lines.is_empty() { 0 } else { 1 };
        self.filename = Some(path.clone());
        self.modified = false;
        self.undo = None;
        Ok(())
    }

    /// Write buffer to file.
    pub fn write_to(&mut self, path: Option<&PathBuf>) -> ComponentResult<usize> {
        let target = path
            .cloned()
            .or_else(|| self.filename.clone())
            .ok_or_else(|| ComponentError::Unimplemented("no filename".into()))?;
        let mut data = self.lines.join("\n");
        if !data.is_empty() {
            data.push('\n');
        }
        fs::write(&target, data)?;
        if path.is_some() {
            self.filename = Some(target);
        }
        self.modified = false;
        Ok(self.lines.len())
    }

    fn len(&self) -> usize {
        self.lines.len()
    }

    fn last(&self) -> usize {
        self.len()
    }

    /// Resolve one address expression at `pos` in `s`; returns (line, new pos).
    fn parse_addr(&self, s: &str, pos: usize) -> Result<(usize, usize), ComponentError> {
        let b = s.as_bytes();
        if pos >= b.len() {
            return Err(ComponentError::BadAddress);
        }
        let c = b[pos] as char;
        match c {
            '0'..='9' => {
                let mut n = pos;
                while n < b.len() && b[n].is_ascii_digit() {
                    n += 1;
                }
                let v: usize = s[pos..n].parse().map_err(|_| ComponentError::BadAddress)?;
                Ok((v, n))
            }
            '$' => Ok((self.last().max(1), pos + 1)),
            '.' => Ok((self.current.max(1), pos + 1)),
            '+' | '-' => {
                let sign = if c == '-' { -1i64 } else { 1 };
                let mut n = pos + 1;
                let mut v: i64 = 0;
                while n < b.len() && b[n].is_ascii_digit() {
                    v = v * 10 + (b[n] - b'0') as i64;
                    n += 1;
                }
                if n == pos + 1 {
                    return Err(ComponentError::BadAddress);
                }
                let base = if sign < 0 {
                    self.current.max(1) as i64
                } else {
                    self.current.max(1) as i64
                };
                let target = (base + sign * v).clamp(1, self.last().max(1) as i64) as usize;
                Ok((target, n))
            }
            '/' | '?' => {
                let delim = c;
                let start = pos + 1;
                let end = s[start..]
                    .find(delim)
                    .map(|i| start + i)
                    .ok_or(ComponentError::BadAddress)?;
                let pat = &s[start..end];
                let re = Regex::new(pat).map_err(|_| ComponentError::BadAddress)?;
                // Search from current line in direction.
                let dir_forward = delim == '/';
                let cur = self.current.max(1);
                let found = if dir_forward {
                    (cur + 1..=self.last())
                        .find(|&i| re.is_match(&self.lines[i - 1]))
                        .or_else(|| (1..cur).find(|&i| re.is_match(&self.lines[i - 1])))
                } else {
                    (1..cur)
                        .rev()
                        .find(|&i| re.is_match(&self.lines[i - 1]))
                        .or_else(|| {
                            (cur + 1..=self.last())
                                .rev()
                                .find(|&i| re.is_match(&self.lines[i - 1]))
                        })
                };
                match found {
                    Some(i) => Ok((i, end + 1)),
                    None => Err(ComponentError::Unimplemented("pattern not found".into())),
                }
            }
            '%' => Ok((1, pos + 1)), // only meaningful as full range start
            _ => Err(ComponentError::BadAddress),
        }
    }

    /// Parse leading address(es) `a[,b]`; returns (first, last, rest-pos).
    pub fn parse_addresses(&self, s: &str) -> Result<(usize, usize, usize), ComponentError> {
        let b = s.as_bytes();
        let mut pos = 0;
        // Skip leading whitespace? ed doesn't allow spaces before addr.
        if s.starts_with('%') {
            // % = whole file range; rest of line is the command.
            return Ok((1, self.last().max(1), 1));
        }
        let (a1, p1) = self.parse_addr(s, pos)?;
        pos = p1;
        if pos < b.len() && b[pos] == b',' {
            pos += 1;
            match self.parse_addr(s, pos) {
                Ok((a2, p2)) => return Ok((a1, a2, p2)),
                Err(_) => return Ok((a1, a1, pos)),
            }
        }
        Ok((a1, a1, pos))
    }

    /// Read text lines until a lone `.`.
    fn read_text<R: BufRead>(&self, input: &mut R, out: &mut dyn Write) -> io::Result<Vec<String>> {
        let mut text = Vec::new();
        loop {
            let mut line = String::new();
            if input.read_line(&mut line)? == 0 {
                break; // EOF ends input mode
            }
            let trimmed = line.trim_end_matches(['\n', '\r']);
            if trimmed == "." {
                break;
            }
            if trimmed.starts_with("\\") {
                // \-escapes first char in input mode
                text.push(trimmed[1..].to_string());
            } else {
                text.push(trimmed.to_string());
            }
        }
        let _ = out;
        Ok(text)
    }

    /// Execute one ed command line; returns Ok(true) to continue, Ok(false) to quit.
    pub fn execute<R: BufRead, W: Write>(
        &mut self,
        cmdline: &str,
        input: &mut R,
        out: &mut W,
    ) -> Result<bool, ComponentError> {
        // Blank line repeats last command — we don't track it; treat as no-op.
        if cmdline.trim().is_empty() {
            return Ok(true);
        }
        // Leading /re/ or ?re? is a search command, not an address.
        let first = cmdline.chars().next().unwrap_or('\0');
        if first == '/' || first == '?' {
            let delim = first;
            let bytes = cmdline.as_bytes();
            let mut i = 1;
            let mut pat = String::new();
            let mut closed = false;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    pat.push(bytes[i] as char);
                    pat.push(bytes[i + 1] as char);
                    i += 2;
                    continue;
                }
                if bytes[i] == delim as u8 {
                    closed = true;
                    i += 1;
                    break;
                }
                pat.push(bytes[i] as char);
                i += 1;
            }
            if !closed {
                let _ = writeln!(out, "?");
                return Ok(true);
            }
            let rest = &cmdline[i..];
            match Regex::new(&pat) {
                Ok(re) => {
                    let cur = self.current.max(1);
                    let found = if delim == '/' {
                        (cur + 1..=self.last())
                            .find(|&k| re.is_match(&self.lines[k - 1]))
                            .or_else(|| {
                                (1..=self.last()).find(|&k| re.is_match(&self.lines[k - 1]))
                            })
                    } else {
                        (1..cur)
                            .rev()
                            .find(|&k| re.is_match(&self.lines[k - 1]))
                            .or_else(|| {
                                (cur..=self.last())
                                    .rev()
                                    .find(|&k| re.is_match(&self.lines[k - 1]))
                            })
                    };
                    match found {
                        Some(k) => {
                            self.current = k;
                            if rest.is_empty() {
                                let _ = writeln!(out, "{}", self.lines[k - 1]);
                            } else {
                                // Execute remainder as a command at this line.
                                return self.execute(rest, input, out);
                            }
                        }
                        None => {
                            let _ = writeln!(out, "?");
                        }
                    }
                }
                Err(_) => {
                    let _ = writeln!(out, "?");
                }
            }
            return Ok(true);
        }
        // Find command letter: first non-address char. If the line starts
        // with a command letter (no address), default to current line.
        let (a1, a2, pos) = match self.parse_addresses(cmdline) {
            Ok(t) => t,
            Err(_) if first.is_ascii_alphabetic() || first == '!' => {
                (self.current.max(1), self.current.max(1), 0)
            }
            Err(e) => {
                let _ = writeln!(out, "?");
                let _ = e;
                return Ok(true);
            }
        };
        let rest = &cmdline[pos..];
        let cmd = rest.chars().next().unwrap_or('\0');
        let arg = &rest[cmd.len_utf8()..];
        let range = (a1.min(a2), a1.max(a2));
        match cmd {
            'a' => {
                let text = self.read_text(input, out)?;
                let at = range.1.min(self.len());
                self.checkpoint();
                for (i, l) in text.iter().enumerate() {
                    self.lines.insert(at + i, l.clone());
                }
                self.current = at + text.len();
                self.modified = true;
            }
            'i' => {
                let text = self.read_text(input, out)?;
                let at = range.0.saturating_sub(1);
                self.checkpoint();
                for (i, l) in text.iter().enumerate() {
                    self.lines.insert(at + i, l.clone());
                }
                self.current = at + text.len();
                self.modified = true;
            }
            'c' => {
                let text = self.read_text(input, out)?;
                self.checkpoint();
                self.lines.drain(range.0 - 1..range.1.min(self.len()));
                let at = range.0 - 1;
                for (i, l) in text.iter().enumerate() {
                    self.lines.insert(at + i, l.clone());
                }
                self.current = (at + text.len()).max(1);
                self.modified = true;
            }
            'd' => {
                self.checkpoint();
                self.lines.drain(range.0 - 1..range.1.min(self.len()));
                self.current = range.0.min(self.len().max(1));
                self.modified = true;
            }
            'p' => {
                for i in range.0..=range.1.min(self.len()) {
                    let _ = writeln!(out, "{}", self.lines[i - 1]);
                }
                self.current = range.1.min(self.len().max(1));
            }
            'n' => {
                for i in range.0..=range.1.min(self.len()) {
                    let _ = writeln!(out, "{:>6}\t{}", i, self.lines[i - 1]);
                }
                self.current = range.1.min(self.len().max(1));
            }
            'l' => {
                for i in range.0..=range.1.min(self.len()) {
                    let _ = writeln!(out, "{}$", self.list_line(&self.lines[i - 1]));
                }
                self.current = range.1.min(self.len().max(1));
            }
            '=' => {
                let _ = writeln!(out, "{}", range.0);
            }
            's' => {
                self.last_repl = self.substitute(arg, range, out)?;
                self.current = range.1.min(self.len().max(1));
            }
            '/' | '?' => {
                // Search command with embedded pattern.
                let (a1x, a2x, p2) = match self.parse_addresses(&format!("{},{}", cmdline, cmdline))
                {
                    _ => (range.0, range.1, pos),
                };
                let _ = (a1x, a2x, p2);
                // Re-search using pattern after cmd char until same delim.
                let pat_end = arg.find(cmd).unwrap_or(arg.len());
                let pat = &arg[..pat_end];
                if let Ok(re) = Regex::new(pat) {
                    let cur = self.current.max(1);
                    let found = if cmd == '/' {
                        (cur + 1..=self.last())
                            .find(|&i| re.is_match(&self.lines[i - 1]))
                            .or_else(|| {
                                (1..=self.last()).find(|&i| re.is_match(&self.lines[i - 1]))
                            })
                    } else {
                        (1..cur)
                            .rev()
                            .find(|&i| re.is_match(&self.lines[i - 1]))
                            .or_else(|| {
                                (cur..=self.last())
                                    .rev()
                                    .find(|&i| re.is_match(&self.lines[i - 1]))
                            })
                    };
                    match found {
                        Some(i) => {
                            self.current = i;
                            let _ = writeln!(out, "{}", self.lines[i - 1]);
                        }
                        None => {
                            let _ = writeln!(out, "?");
                        }
                    }
                } else {
                    let _ = writeln!(out, "?");
                }
            }
            'w' => {
                let fname = arg.trim();
                let p = if fname.is_empty() {
                    None
                } else {
                    Some(&PathBuf::from(fname))
                };
                match self.write_to(p) {
                    Ok(n) => {
                        let _ = writeln!(out, "{n}");
                    }
                    Err(_) => {
                        let _ = writeln!(out, "?");
                    }
                }
            }
            'r' => {
                let fname = arg.trim();
                match fs::read_to_string(fname) {
                    Ok(data) => {
                        self.checkpoint();
                        let at = range.1.min(self.len());
                        let new: Vec<String> = data.lines().map(|l| l.to_string()).collect();
                        for (i, l) in new.iter().enumerate() {
                            self.lines.insert(at + i, l.clone());
                        }
                        self.current = at + new.len();
                        self.modified = true;
                    }
                    Err(_) => {
                        let _ = writeln!(out, "?");
                    }
                }
            }
            'e' | 'E' => {
                let fname = arg.trim();
                if fname.is_empty() {
                    let f = self.filename.clone();
                    if let Some(f) = f {
                        let _ = self.load(&f);
                    }
                } else {
                    let _ = self.load(&PathBuf::from(fname));
                }
            }
            'f' => {
                let _ = writeln!(
                    out,
                    "{}",
                    self.filename
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                );
            }
            'm' => {
                // Move range after address `arg`.
                let dest = self
                    .parse_addr(arg.trim_start(), 0)
                    .map(|t| t.0)
                    .unwrap_or(range.1);
                self.checkpoint();
                let block: Vec<String> = self
                    .lines
                    .drain(range.0 - 1..range.1.min(self.len()))
                    .collect();
                let adj = if dest > range.1 {
                    dest - block.len()
                } else {
                    dest
                };
                let at = adj.min(self.lines.len());
                for (i, l) in block.iter().enumerate() {
                    self.lines.insert(at + i, l.clone());
                }
                self.current = at + block.len();
                self.modified = true;
            }
            't' => {
                if self.last_repl {
                    let dest = self
                        .parse_addr(arg.trim_start(), 0)
                        .map(|t| t.0)
                        .unwrap_or(range.1);
                    self.checkpoint();
                    let block: Vec<String> =
                        self.lines[range.0 - 1..range.1.min(self.len())].to_vec();
                    let at = dest.min(self.lines.len());
                    for (i, l) in block.iter().enumerate() {
                        self.lines.insert(at + i, l.clone());
                    }
                    self.current = at + block.len();
                    self.modified = true;
                }
            }
            'k' => {
                let _ = self.parse_addr(arg.trim_start(), 0);
                self.current = range.1.min(self.len().max(1));
            }
            'j' => {
                let dest = self
                    .parse_addr(arg.trim_start(), 0)
                    .map(|t| t.0)
                    .unwrap_or(range.1);
                self.checkpoint();
                let block: Vec<String> = self
                    .lines
                    .drain(range.0 - 1..range.1.min(self.len()))
                    .collect();
                let joined = block.join(" ");
                let adj = if dest > range.1 {
                    dest - block.len() + 1
                } else {
                    dest
                };
                let at = adj.saturating_sub(1).min(self.lines.len());
                self.lines.insert(at, joined);
                self.current = at + 1;
                self.modified = true;
            }
            'z' => {
                // Print window starting at range.0.
                let start = range.0;
                let end = (start + 23).min(self.len());
                for i in start..=end.max(start) {
                    if i >= 1 && i <= self.len() {
                        let _ = writeln!(out, "{}", self.lines[i - 1]);
                    }
                }
                self.current = start.min(self.len().max(1));
            }
            '!' => {
                let _ = std::process::Command::new("sh")
                    .arg("-c")
                    .arg(arg.trim())
                    .status();
            }
            'u' => {
                if let Some((lines, cur)) = self.undo.take() {
                    self.lines = lines;
                    self.current = cur;
                    self.modified = true;
                }
            }
            'q' | 'Q' => return Ok(false),
            'h' | 'H' => {
                let _ = writeln!(out, "{}", HELP);
            }
            _ => {
                let _ = writeln!(out, "?");
            }
        }
        Ok(true)
    }

    fn checkpoint(&mut self) {
        self.undo = Some((self.lines.clone(), self.current));
    }

    /// `l` command escaping: non-printing → escapes, `$` marks EOL.
    fn list_line(&self, line: &str) -> String {
        let mut out = String::new();
        for ch in line.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 32 || (c as u32) == 127 => {
                    out.push_str(&format!("\\{:03o}", c as u32));
                }
                c => out.push(c),
            }
        }
        out
    }

    /// `s/old/new/flags` substitution over the range.
    fn substitute<W: Write>(
        &mut self,
        arg: &str,
        range: (usize, usize),
        out: &mut W,
    ) -> ComponentResult<bool> {
        let bytes = arg.as_bytes();
        if bytes.is_empty() || bytes[0] != b'/' {
            let _ = writeln!(out, "?");
            return Ok(false);
        }
        let mut parts = Vec::new();
        let mut cur = String::new();
        let mut i = 1;
        let bs = arg.as_bytes();
        while i < bs.len() {
            match bs[i] {
                b'\\' if i + 1 < bs.len() => {
                    cur.push(bs[i] as char);
                    cur.push(bs[i + 1] as char);
                    i += 2;
                }
                b'/' => {
                    parts.push(cur.clone());
                    cur.clear();
                    i += 1;
                }
                c => {
                    cur.push(c as char);
                    i += 1;
                }
            }
        }
        parts.push(cur);
        if parts.len() < 2 {
            let _ = writeln!(out, "?");
            return Ok(false);
        }
        let pat = parts[0].replace("\\/", "/");
        let rep = parts[1].replace("\\/", "/").replace("\\&", "&");
        let flags = parts.get(2).cloned().unwrap_or_default();
        let re = match Regex::new(&pat) {
            Ok(r) => r,
            Err(_) => {
                let _ = writeln!(out, "?");
                return Ok(false);
            }
        };
        let global = flags.contains('g');
        let print = flags.contains('p');
        let nth: Option<usize> = flags
            .chars()
            .find(|c| c.is_ascii_digit())
            .and_then(|c| c.to_digit(10).map(|d| d as usize));
        let mut any = false;
        self.checkpoint();
        for ln in range.0..=range.1.min(self.len()) {
            let line = &self.lines[ln - 1];
            let mut count = 0usize;
            let replaced = re
                .replace_all(line, |caps: &regex::Captures| {
                    count += 1;
                    if let Some(n) = nth {
                        if count != n {
                            return caps[0].to_string();
                        }
                    } else if !global && count > 1 {
                        return caps[0].to_string();
                    }
                    // & expands to whole match
                    let mut r = rep.clone();
                    if r.contains('&') {
                        r = r.replace('&', &caps[0]);
                    }
                    r
                })
                .to_string();
            if replaced != *line {
                self.lines[ln - 1] = replaced;
                any = true;
                self.modified = true;
                if print {
                    let _ = writeln!(out, "{}", self.lines[ln - 1]);
                }
            }
        }
        if !any {
            let _ = writeln!(out, "?");
        }
        Ok(any)
    }
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

const HELP: &str = "ed commands:
  (.)a   append text      (.)i   insert text    (.)c   change text
  (.)d   delete lines     (.)p   print lines    (.)n   print numbered
  (.)l   list unambiguously  (.)=  line number  s/x/y/  substitute
  /re/   search forward   ?re?  search backward  w [f]  write  r f  read
  e|E f  edit file        f     print filename  m a    move   t a   copy
  k a    mark line        j a    join lines     z     window  u     undo
  !cmd  shell command     q|Q   quit          h|H   this help";

/// Run the ed REPL over `input`/`out`.
pub fn run<R: BufRead, W: Write>(input: &mut R, out: &mut W, files: &[String]) -> io::Result<()> {
    let mut ed = Editor::new();
    if let Some(f) = files.first() {
        let _ = ed.load(&PathBuf::from(f));
    }
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        let cmd = line.trim_end_matches(['\n', '\r']);
        match ed.execute(cmd, input, out) {
            Ok(true) => {}
            Ok(false) => break,
            Err(_) => {
                let _ = writeln!(out, "?");
            }
        }
    }
    Ok(())
}
