//! Shell scripts the scenes run instead of the login shell.

/// A prompt and a listing, then `cat` to stay open.
pub const PROMPT: &str = r#"printf '\033[32m~/Codes/terminal\033[0m on \033[35mfeat/window-chrome\033[0m\r\n\033[1m$\033[0m ls\r\n'
printf 'AGENTS.md  Cargo.lock  Cargo.toml  \033[34mapp\033[0m  \033[34mdocs\033[0m  \033[34mscripts\033[0m  \033[34msnapshots\033[0m  \033[34mxtask\033[0m\r\n\033[1m$\033[0m '
exec cat"#;

/// An inactive tab that prints one line and waits.
pub const IDLE: &str = "printf '$ '; exec cat";

/// A remote prompt, then `cat` to stay open.
pub const REMOTE: &str = r#"printf 'Last login: Tue Dec 15 09:12:44 2026 from 10.0.4.1\r\n\033[31mdeploy@web-1\033[0m:\033[34m~\033[0m$ uptime\r\n 14:32:07 up 41 days,  3:02,  1 user,  load average: 0.08, 0.11, 0.09\r\n\033[31mdeploy@web-1\033[0m:\033[34m~\033[0m$ '
exec cat"#;

/// `sudo` asking for a password; the scene's saved passwords offer one.
pub const SUDO: &str = r#"printf '\033[1m$\033[0m sudo softwareupdate -l\r\n[sudo] password for me: '
exec cat"#;

/// An agent's last lines, asking for permission, then `cat` to stay open.
pub const AGENT: &str = r#"printf '\342\217\272 Update(app/src/tab.rs)\r\n  Added 12 lines, removed 3\r\n\r\n'
printf 'Bash command: cargo test --workspace\r\nDo you want to proceed? 1. Yes  2. No\r\n'
exec cat"#;

/// A short prompt with `git status`, then `cat` to stay open.
pub const GIT_STATUS: &str = r#"printf '\033[1m$\033[0m git status\r\nOn branch \033[35mfeat/splits\033[0m\r\nnothing to commit, working tree clean\r\n\033[1m$\033[0m '
exec cat"#;

/// Colors, attributes, wide glyphs and box drawing, then `cat` to echo scripted input.
pub const BASICS: &str = r#"printf '\033[1mbold\033[0m \033[31mred\033[0m \033[32mgreen\033[0m \033[38;5;214m256-color\033[0m \033[38;2;97;175;239mtruecolor\033[0m \033[7minverse\033[0m\r\n'
for i in $(seq 0 15); do printf "\033[48;5;${i}m  "; done; printf '\033[0m\r\n'
printf '┌──────┐ ▁▂▃▄▅▆▇█ λ → 漢字 ✓ \356\202\240 \357\220\230 \363\260\212\242 \356\202\260\r\n└──────┘\r\n'
exec cat"#;

/// Echoes typed input; its script types Spanish accents through the input method and leaves a
/// composition open.
pub const KEYBOARD: &str = "printf 'teclado: '; exec cat";

/// Each text attribute on its own and combined, ligatures and Nerd Font icons.
pub const ATTRIBUTES: &str = r#"printf 'plain \033[1mbold\033[0m \033[3mitalic\033[0m \033[1;3mbold italic\033[0m \033[2mdim\033[0m \033[2;31mdim red\033[0m\r\n'
printf '\033[4munderline\033[0m \033[4:3;58;2;224;108;117mcurly red\033[0m \033[4;32mgreen\033[0m \033[3;4;34mitalic underlined\033[0m\r\n'
printf 'ligatures: -> => != === <= >= :: www /* */ |>\r\n'
printf 'icons: \356\202\240 main \357\220\230 \363\260\212\242 \356\230\225 \357\200\223 \356\202\260\r\n'
exec cat"#;

/// An OSC 8 hyperlink and URLs in plain text; the scene hovers the first one with Cmd held.
pub const LINKS: &str = r#"printf 'see \033]8;;https://example.com/docs\033\\the docs\033]8;;\033\\ or \033[34mhttps://example.com/a?b=1\033[0m.\r\n'
printf 'mail mailto:me@example.com, file:///tmp/notes.txt (http://x.org/wiki/A_(b))\r\n'
exec cat"#;

/// A commit, a URL, paths, an address and references to pick with quick select; its script
/// presses ⌘⇧Space.
pub const QUICK: &str = r#"printf '\033[1m$\033[0m git log --oneline -2\r\n\033[33m4be1d59\033[0m test: snapshot a tab split into three panes\r\n\033[33m3e7262e\033[0m feat(app): split a tab into panes (ABC-42)\r\n'
printf '\033[1m$\033[0m cargo run\r\n   Compiling terminal v0.0.0 (/Users/me/Codes/terminal/app)\r\nerror: see app/src/main.rs:120 and https://doc.rust-lang.org/error-index.html\r\n'
printf 'listening on 127.0.0.1:8080, fixes Zovaris/terminal#12\r\n\033[1m$\033[0m '
exec cat"#;

/// A log whose hashes start their lines, and matches with punctuation right against them, for
/// quick select's letters; its script presses ⌘⇧Space.
pub const QUICK_LOG: &str = r#"printf '\033[1m$\033[0m git log --oneline -5\r\n'
printf '\033[33m4be1d59\033[0m test: snapshot a tab split into three panes\r\n\033[33m3e7262e\033[0m feat(app): split a tab into panes (ABC-42)\r\n'
printf '\033[33ma41c9e2\033[0m fix: keep the cursor in sight\r\n\033[33m9d0f3b7\033[0m docs: say where links open\r\n\033[33mc58e01a\033[0m chore: first commit\r\n'
printf 'app/src/tab.rs|app/src/main.rs [10.0.0.4] "docs/i18n.md"\r\n\033[1m$\033[0m '
exec cat"#;

/// Four commands at prompts marked with OSC 133, as the shell integration marks them: one that
/// succeeds (picked, so lit), one that fails, one slow enough to show its time, then a prompt.
pub const BLOCKS: &str = r#"p() { printf '\033]133;A\007\033[32m~/Codes/terminal\033[0m \033[1m$\033[0m \033]133;B\007%s\r\n\033]133;C\007' "$1"; }
p 'ls'
printf 'AGENTS.md  Cargo.lock  Cargo.toml  \033[34mapp\033[0m  \033[34mdocs\033[0m  \033[34mxtask\033[0m\r\n\033]133;D;0\007'
p 'cargo test -p terminal blocks'
printf '   Compiling terminal v0.1.0\r\ntest blocks::tests::trimmed ... \033[31mFAILED\033[0m\r\n\r\ntest result: \033[31mFAILED\033[0m. 7 passed; 1 failed\r\n\033[31merror\033[0m: test failed\r\n\033]133;D;101\007'
p 'sleep 2 && echo done'
i=0; while [ $i -lt 15 ]; do printf '.'; sleep 0.2; i=$((i + 1)); done
printf '\r\ndone\r\n\033]133;D;0\007'
printf '\033]133;A\007\033[32m~/Codes/terminal\033[0m \033[1m$\033[0m \033]133;B\007'
exec cat"#;

/// Three hundred numbered lines to scroll back and search through, then `cat`.
pub const SCROLLBACK: &str = r#"i=1; while [ $i -le 300 ]; do printf 'row %03d \033[2mof the scrollback\033[0m\r\n' $i; i=$((i + 1)); done
exec cat"#;

/// About 56 MB of long colored lines: a file printed twenty times with `cat`.
pub const FLOOD_CAT: &str = r#"f=$(mktemp)
awk 'BEGIN { for (i = 0; i < 20000; i++) printf "\033[3%dmline %06d\033[0m the quick brown fox jumps over the lazy dog %080d\n", i % 7 + 1, i, i }' >"$f"
for n in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do cat "$f"; done; rm -f "$f"; exec cat"#;

/// lazygit on a small repository with fixed history and a fresh config, as the reference.
pub const LAZYGIT: &str = r#"work=$(mktemp -d); repo="$work/repo"; git init -q -b main "$repo"
for n in 1 2 3; do
  echo "line $n" >>"$repo/notes.txt"; git -C "$repo" add notes.txt
  GIT_AUTHOR_DATE="2026-01-0${n}T12:00:00Z" GIT_COMMITTER_DATE="2026-01-0${n}T12:00:00Z" \
    git -C "$repo" -c user.name=reference -c user.email=reference@example.com commit -q -m "docs: add line $n"
done
echo draft >"$repo/draft.txt"; mkdir -p "$work/lazygit"
printf 'startuppopupversion: 5\nlastversion: %s\n' "$(lazygit --version | sed -n 's/.*, version=\([^,]*\),.*/\1/p')" >"$work/lazygit/state.yml"
: >"$work/lazygit/config.yml"; cd "$repo" && exec lazygit --use-config-dir "$work/lazygit""#;

/// Zellij with a plain prompt; the session quits when the terminal closes.
pub const ZELLIJ: &str = "cd /tmp && PS1='$ ' exec zellij options --default-shell /bin/sh --show-startup-tips false \
    --show-release-notes false --on-force-close quit";
