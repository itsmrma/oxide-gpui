//! Native GPUI block-based PTY terminal surface powered by `alacritty_terminal`.

mod agent_icons;
mod blocks;
mod grid_element;
mod input;
mod session;
mod workbench;

pub use agent_icons::{detect_cli_agent, program_name};
pub use workbench::{TerminalEvent, TerminalWorkbench};

#[cfg(test)]
mod tests {
    use gpui_kit::{KeyDownEvent, Keystroke, Modifiers};

    use crate::agent_icons::{detect_cli_agent, program_name};
    use crate::blocks::{
        Osc633Event, Osc633Parser, encode_key_event, format_duration, quote_path_for_shell,
    };

    #[test]
    fn osc633_parses_across_split_chunks_and_strips_markers() {
        let mut parser = Osc633Parser::default();
        let c1 = parser.push(b"hello \x1b]633;Oxide;tok-1;st");
        assert_eq!(c1.display_bytes, b"hello ");
        assert!(c1.events.is_empty());

        let c2 = parser.push(b"art\x07world\r\n\x1b[6n\x1b]633;Oxide;tok-1;end;0;/tmp/repo");
        assert_eq!(c2.display_bytes, b"world\r\n\x1b[6n");
        assert!(c2.dsr_probe_seen);
        assert_eq!(
            c2.events,
            vec![Osc633Event::Start {
                token: "tok-1".into()
            }]
        );

        let c3 = parser.push(b"\x07\x1b]633;Oxide;closed\x07");
        assert!(c3.display_bytes.is_empty());
        assert_eq!(
            c3.events,
            vec![
                Osc633Event::End {
                    token: "tok-1".into(),
                    exit_code: Some(0),
                    cwd: "/tmp/repo".into(),
                },
                Osc633Event::Closed,
            ]
        );
    }

    #[test]
    fn formats_durations_in_ms_s_and_m() {
        assert_eq!(format_duration(0), "0ms");
        assert_eq!(format_duration(420), "420ms");
        assert_eq!(format_duration(1_000), "1s");
        assert_eq!(format_duration(1_250), "1.2s");
        assert_eq!(format_duration(60_000), "1m");
        assert_eq!(format_duration(65_000), "1m 5s");
    }

    #[test]
    fn detects_cli_agents_and_program_names() {
        assert_eq!(
            program_name("FOO=1 /usr/local/bin/claude --help"),
            Some("claude".into())
        );
        assert_eq!(program_name("npx -y codex"), Some("codex".into()));
        assert_eq!(detect_cli_agent("claude"), Some("claude"));
        assert_eq!(detect_cli_agent("FOO=bar npx -y gemini"), Some("gemini"));
        assert_eq!(detect_cli_agent("python -m aider"), Some("aider"));
        assert_eq!(detect_cli_agent("cargo test"), None);
    }

    #[test]
    fn quotes_paths_for_posix_and_powershell() {
        assert_eq!(quote_path_for_shell("/tmp/simple", false), "/tmp/simple");
        assert_eq!(
            quote_path_for_shell("/tmp/my file's.txt", false),
            "'/tmp/my file'\"'\"'s.txt'"
        );
        assert_eq!(
            quote_path_for_shell("C:\\My Files\\a'b.txt", true),
            "'C:\\My Files\\a''b.txt'"
        );
    }

    #[test]
    fn encodes_vt_keys_and_control_sequences() {
        let ctrl_c = KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Modifiers {
                    control: true,
                    ..Default::default()
                },
                key: "c".into(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        };
        assert_eq!(encode_key_event(&ctrl_c, false), Some(vec![0x03]));

        let up = KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Modifiers::default(),
                key: "up".into(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        };
        assert_eq!(encode_key_event(&up, false), Some(b"\x1b[A".to_vec()));
        assert_eq!(encode_key_event(&up, true), Some(b"\x1bOA".to_vec()));
    }
}
