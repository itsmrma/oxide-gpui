use std::sync::{Arc, Mutex};
use std::time::Instant;

use alacritty_terminal::Term;
use alacritty_terminal::term::Config as TermConfig;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::vte;
use gpui_kit::{KeyDownEvent, SharedString};
use oxide_core::LockExt as _;

use crate::grid_element::TerminalEventProxy;

/// Maximum number of live command blocks retained in a terminal tab.
pub const MAX_LIVE_BLOCKS: usize = 24;

/// Maximum output bytes retained per command block (256 KiB).
pub const MAX_BLOCK_OUTPUT_BYTES: usize = 256 * 1024;

/// Maximum number of blocks persisted for session restore.
pub const MAX_PERSISTED_BLOCKS: usize = 10;

/// Maximum output tail bytes persisted per restored block (16 KiB).
pub const MAX_PERSISTED_TAIL_BYTES: usize = 16 * 1024;

/// Maximum number of history commands persisted per project.
pub const MAX_HISTORY_ENTRIES: usize = 300;

const TRUNCATION_NOTICE: &[u8] = b"\r\n\x1b[2m[output truncated at 256 KiB]\x1b[0m\r\n";

/// Events parsed from the OSC 633 Oxide shell integration stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Osc633Event {
    Start {
        token: String,
    },
    End {
        token: String,
        exit_code: Option<i32>,
        cwd: String,
    },
    Prompt {
        cwd: String,
    },
    Closed,
}

/// Output produced by feeding a PTY byte chunk into [`Osc633Parser`].
#[derive(Debug, Default)]
pub struct ParsedPtyChunk {
    /// Clean VT bytes with OSC 633 Oxide markers stripped, ready for `vte::ansi::Processor`.
    pub display_bytes: Vec<u8>,
    /// Ordered OSC 633 events discovered in this chunk.
    pub events: Vec<Osc633Event>,
    /// True if a `\x1b[6n` Device Status Report (Cursor Position) probe was seen.
    pub dsr_probe_seen: bool,
}

/// Incremental parser for `ESC ] 633;Oxide;... BEL` markers and `\x1b[6n` across split reads.
#[derive(Default)]
pub struct Osc633Parser {
    pending: Vec<u8>,
}

impl Osc633Parser {
    const PREFIX: &'static [u8] = b"\x1b]633;Oxide;";
    const DSR_PROBE: &'static [u8] = b"\x1b[6n";
    const MAX_PENDING: usize = 16 * 1024;

    /// Pushes a raw PTY chunk and returns stripped display bytes + parsed protocol events.
    pub fn push(&mut self, chunk: &[u8]) -> ParsedPtyChunk {
        self.pending.extend_from_slice(chunk);
        let mut out = ParsedPtyChunk::default();
        let mut cursor = 0;

        while cursor < self.pending.len() {
            let remaining = &self.pending[cursor..];
            if let Some(rel_start) = find_subslice(remaining, Self::PREFIX) {
                let start = cursor + rel_start;
                if start > cursor {
                    let slice = &self.pending[cursor..start];
                    if find_subslice(slice, Self::DSR_PROBE).is_some() {
                        out.dsr_probe_seen = true;
                    }
                    out.display_bytes.extend_from_slice(slice);
                }

                let body_start = start + Self::PREFIX.len();
                let Some(rel_end) = self.pending[body_start..].iter().position(|&b| b == 0x07)
                else {
                    // Unterminated marker; keep from `start` for the next chunk unless oversized.
                    cursor = start;
                    break;
                };

                let body_end = body_start + rel_end;
                let marker = String::from_utf8_lossy(&self.pending[body_start..body_end]);
                if let Some(event) = parse_marker_body(&marker) {
                    out.events.push(event);
                }
                cursor = body_end + 1;
            } else {
                // Keep at most `PREFIX.len() - 1` trailing bytes in case a prefix spans chunks.
                let safe_end = self
                    .pending
                    .len()
                    .saturating_sub(Self::PREFIX.len().saturating_sub(1));
                if safe_end > cursor {
                    let slice = &self.pending[cursor..safe_end];
                    if find_subslice(slice, Self::DSR_PROBE).is_some() {
                        out.dsr_probe_seen = true;
                    }
                    out.display_bytes.extend_from_slice(slice);
                    cursor = safe_end;
                }
                break;
            }
        }

        self.pending.drain(..cursor);
        if self.pending.len() > Self::MAX_PENDING {
            out.display_bytes.extend_from_slice(&self.pending);
            self.pending.clear();
        }

        out
    }
}

fn parse_marker_body(body: &str) -> Option<Osc633Event> {
    if body == "closed" {
        return Some(Osc633Event::Closed);
    }
    if let Some(cwd) = body.strip_prefix("prompt;") {
        return Some(Osc633Event::Prompt {
            cwd: cwd.to_string(),
        });
    }
    if body.starts_with("complete;") {
        // Completion markers are handled by Core's completion subscriber; strip from display.
        return None;
    }

    let mut parts = body.splitn(4, ';');
    let token = parts.next()?;
    let kind = parts.next()?;
    match kind {
        "start" if parts.next().is_none() => Some(Osc633Event::Start {
            token: token.to_string(),
        }),
        "end" => {
            let exit_raw = parts.next()?;
            let cwd = parts.next().unwrap_or_default();
            let exit_code = exit_raw.trim().parse::<i32>().ok();
            Some(Osc633Event::End {
                token: token.to_string(),
                exit_code,
                cwd: cwd.to_string(),
            })
        }
        _ => None,
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Live or restored command block backed by an `alacritty_terminal::Term`.
pub struct CommandBlock {
    pub id: u64,
    pub token: String,
    pub command: SharedString,
    pub cwd: SharedString,
    pub started_at: Option<Instant>,
    pub duration_ms: Option<u64>,
    pub exit_code: Option<i32>,
    pub running: bool,
    pub restored: bool,
    pub truncated: bool,
    pub output_bytes: usize,
    pub alt_screen: bool,
    pub raw_tail: Vec<u8>,
    pub term: Arc<Mutex<Term<TerminalEventProxy>>>,
    pub processor: Arc<Mutex<vte::ansi::Processor>>,
}

#[derive(Clone, Copy)]
pub struct RestoredBlockData<'a> {
    pub command: &'a str,
    pub cwd: &'a str,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub tail_bytes: &'a [u8],
}

impl CommandBlock {
    pub fn new(
        id: u64,
        token: impl Into<String>,
        command: impl Into<SharedString>,
        cwd: impl Into<SharedString>,
        cols: usize,
        rows: usize,
        proxy: TerminalEventProxy,
    ) -> Self {
        let size = TermSize::new(cols.max(20), rows.max(4));
        let config = TermConfig {
            scrolling_history: 2_000,
            ..Default::default()
        };
        let term = Term::new(config, &size, proxy);
        Self {
            id,
            token: token.into(),
            command: command.into(),
            cwd: cwd.into(),
            started_at: Some(Instant::now()),
            duration_ms: None,
            exit_code: None,
            running: true,
            restored: false,
            truncated: false,
            output_bytes: 0,
            alt_screen: false,
            raw_tail: Vec::new(),
            term: Arc::new(Mutex::new(term)),
            processor: Arc::new(Mutex::new(vte::ansi::Processor::new())),
        }
    }

    pub fn from_restored(
        id: u64,
        data: RestoredBlockData<'_>,
        cols: usize,
        rows: usize,
        proxy: TerminalEventProxy,
    ) -> Self {
        let mut block = Self::new(
            id,
            format!("restored-{id}"),
            data.command.to_string(),
            data.cwd.to_string(),
            cols,
            rows,
            proxy,
        );
        block.running = false;
        block.restored = true;
        block.started_at = None;
        block.exit_code = data.exit_code;
        block.duration_ms = data.duration_ms;
        if !data.tail_bytes.is_empty() {
            block.append_output(data.tail_bytes);
        }
        block
    }

    /// Feeds VT bytes into the block's terminal state, enforcing the 256 KiB cap in normal mode.
    pub fn append_output(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }

        let mut term = self.term.lock_recover();
        let mut processor = self.processor.lock_recover();

        if self.alt_screen {
            processor.advance(&mut *term, bytes);
            self.alt_screen = term
                .mode()
                .contains(alacritty_terminal::term::TermMode::ALT_SCREEN);
            return;
        }

        if self.truncated {
            return;
        }

        let remaining = MAX_BLOCK_OUTPUT_BYTES.saturating_sub(self.output_bytes);
        if bytes.len() <= remaining {
            processor.advance(&mut *term, bytes);
            self.output_bytes += bytes.len();
            push_tail(&mut self.raw_tail, bytes);
        } else {
            if remaining > 0 {
                let slice = &bytes[..remaining];
                processor.advance(&mut *term, slice);
                self.output_bytes += remaining;
                push_tail(&mut self.raw_tail, slice);
            }
            processor.advance(&mut *term, TRUNCATION_NOTICE);
            self.truncated = true;
        }

        self.alt_screen = term
            .mode()
            .contains(alacritty_terminal::term::TermMode::ALT_SCREEN);
    }

    pub fn finish(&mut self, exit_code: Option<i32>, cwd: Option<&str>) {
        self.running = false;
        self.exit_code = exit_code;
        if let Some(started) = self.started_at.take() {
            self.duration_ms = Some(started.elapsed().as_millis() as u64);
        }
        if let Some(cwd) = cwd
            && !cwd.is_empty()
        {
            self.cwd = SharedString::from(cwd.to_string());
        }
    }

    pub fn is_failed(&self) -> bool {
        !self.running && self.exit_code.is_some_and(|code| code != 0)
    }

    /// Number of non-empty lines in the visible/scrollback content for compact block sizing.
    pub fn content_lines(&self) -> usize {
        let term = self.term.lock_recover();
        let grid = term.grid();
        let screen_lines = alacritty_terminal::grid::Dimensions::screen_lines(grid);
        let mut last_non_empty = 0usize;
        for row_idx in 0..screen_lines {
            let line = alacritty_terminal::index::Line(row_idx as i32);
            let row = &grid[line];
            let has_content = (0..row.len()).any(|col| {
                let cell = &row[alacritty_terminal::index::Column(col)];
                cell.c != ' '
                    || cell.bg != vte::ansi::Color::Named(vte::ansi::NamedColor::Background)
            });
            if has_content {
                last_non_empty = row_idx + 1;
            }
        }
        last_non_empty.max(1)
    }
}

fn push_tail(raw_tail: &mut Vec<u8>, bytes: &[u8]) {
    raw_tail.extend_from_slice(bytes);
    if raw_tail.len() > MAX_PERSISTED_TAIL_BYTES {
        let excess = raw_tail.len() - MAX_PERSISTED_TAIL_BYTES;
        raw_tail.drain(..excess);
    }
}

/// Formats a command duration in milliseconds into `ms`, `s`, or `m s`.
pub fn format_duration(ms: u64) -> String {
    if ms < 1_000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        let tenths = ms / 100;
        let secs = tenths / 10;
        let frac = tenths % 10;
        if frac == 0 {
            format!("{secs}s")
        } else {
            format!("{secs}.{frac}s")
        }
    } else {
        let total_secs = ms / 1_000;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        if secs == 0 {
            format!("{mins}m")
        } else {
            format!("{mins}m {secs}s")
        }
    }
}

/// Quotes a file path for insertion into a shell command line.
pub fn quote_path_for_shell(path: &str, is_powershell: bool) -> String {
    if is_powershell {
        let needs_quotes = path.is_empty()
            || path
                .chars()
                .any(|c| c.is_whitespace() || "'\"`$&|;()<>@#{}".contains(c));
        if needs_quotes {
            format!("'{}'", path.replace('\'', "''"))
        } else {
            path.to_string()
        }
    } else {
        let needs_quotes = path.is_empty()
            || path
                .chars()
                .any(|c| c.is_whitespace() || "'\"\\$`!&|;()<>*?[]{}~#".contains(c));
        if needs_quotes {
            format!("'{}'", path.replace('\'', "'\"'\"'"))
        } else {
            path.to_string()
        }
    }
}

/// Shortens `$HOME` / `USERPROFILE` prefix to `~` for compact header display.
pub fn readable_cwd(cwd: &str) -> String {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|p| p.to_string_lossy().into_owned());
    if let Some(home) = home
        && !home.is_empty()
    {
        if cwd == home {
            return "~".to_string();
        }
        if let Some(rest) = cwd.strip_prefix(&home)
            && (rest.starts_with('/') || rest.starts_with('\\'))
        {
            return format!("~{rest}");
        }
    }
    cwd.to_string()
}

/// Encodes a GPUI [`KeyDownEvent`] into VT escape bytes for a running PTY process.
pub fn encode_key_event(event: &KeyDownEvent, app_cursor: bool) -> Option<Vec<u8>> {
    let key = event.keystroke.key.as_str();
    let mods = event.keystroke.modifiers;

    if mods.control
        && !mods.alt
        && !mods.platform
        && key.len() == 1
        && let Some(ch) = key.chars().next()
    {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() {
            return Some(vec![(lower as u8) - b'a' + 1]);
        }
        return match ch {
            '[' => Some(vec![0x1b]),
            '\\' => Some(vec![0x1c]),
            ']' => Some(vec![0x1d]),
            '^' | '6' => Some(vec![0x1e]),
            '_' | '/' => Some(vec![0x1f]),
            ' ' | '@' => Some(vec![0x00]),
            _ => None,
        };
    }

    let ss3_or_csi = |letter: u8| -> Vec<u8> {
        if app_cursor {
            vec![0x1b, b'O', letter]
        } else {
            vec![0x1b, b'[', letter]
        }
    };

    match key {
        "enter" => Some(vec![b'\r']),
        "backspace" => Some(vec![0x7f]),
        "tab" => {
            if mods.shift {
                Some(b"\x1b[Z".to_vec())
            } else {
                Some(vec![b'\t'])
            }
        }
        "escape" => Some(vec![0x1b]),
        "up" => Some(ss3_or_csi(b'A')),
        "down" => Some(ss3_or_csi(b'B')),
        "right" => Some(ss3_or_csi(b'C')),
        "left" => Some(ss3_or_csi(b'D')),
        "home" => Some(ss3_or_csi(b'H')),
        "end" => Some(ss3_or_csi(b'F')),
        "insert" => Some(b"\x1b[2~".to_vec()),
        "delete" => Some(b"\x1b[3~".to_vec()),
        "pageup" => Some(b"\x1b[5~".to_vec()),
        "pagedown" => Some(b"\x1b[6~".to_vec()),
        _ => {
            if let Some(key_char) = &event.keystroke.key_char
                && !mods.control
                && !mods.platform
            {
                if mods.alt {
                    let mut bytes = vec![0x1b];
                    bytes.extend_from_slice(key_char.as_bytes());
                    return Some(bytes);
                }
                return Some(key_char.as_bytes().to_vec());
            }
            if key.len() == 1 && !mods.control && !mods.platform {
                if mods.alt {
                    let mut bytes = vec![0x1b];
                    bytes.extend_from_slice(key.as_bytes());
                    return Some(bytes);
                }
                return Some(key.as_bytes().to_vec());
            }
            None
        }
    }
}
