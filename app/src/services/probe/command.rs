//! Command lines: the program, the SSH host and a short title.

/// The program's name from its command line, without its folder or a login shell's dash.
pub(super) fn program(command: &str) -> Option<String> {
    let first = command.split_whitespace().next()?;
    let name = first.rsplit('/').next()?.trim_start_matches('-');
    (!name.is_empty()).then(|| name.to_string())
}

/// The host an `ssh` command line connects to, without the user.
pub(super) fn ssh_host(command: &str) -> Option<String> {
    ssh_parts(command).map(|(host, _)| host.to_string())
}

/// An `ssh` command line's host, without the user, and the remote command after it.
pub(super) fn ssh_parts(command: &str) -> Option<(&str, Vec<&str>)> {
    const WITH_VALUE: &str = "BbcDEeFIiJLlmOoPpQRSWw";
    let mut words = command.split_whitespace();
    if program(words.next()?)? != "ssh" {
        return None;
    }
    while let Some(word) = words.next() {
        match word.strip_prefix('-') {
            Some(flags) => {
                let last = flags.chars().last();
                if flags.len() == 1 && last.is_some_and(|c| WITH_VALUE.contains(c)) {
                    words.next();
                }
            }
            None => return Some((word.rsplit('@').next()?, words.collect())),
        }
    }
    None
}

/// Subcommands that only say "run what follows", so the title keeps the word after them too.
pub(super) const RUNNERS: &[&str] = &["run", "exec", "x", "dlx", "compose"];

/// A short title for a command line: the program and its first meaningful argument, as
/// `nvim tab.rs` for `nvim app/src/tab.rs` or `bun run dev`. Options are skipped and paths keep
/// their last part. On SSH it is the remote command the same way, `btop` for `ssh mini btop`,
/// and `None` for a plain login.
pub fn short_command(command: &str) -> Option<String> {
    if let Some((_, remote)) = ssh_parts(command) {
        return (!remote.is_empty()).then(|| short_command(&remote.join(" "))).flatten();
    }
    let mut words = command.split_whitespace();
    let mut title = program(words.next()?)?;
    for arg in words.filter(|w| !w.starts_with('-')) {
        let arg = arg.trim_end_matches('/');
        let arg = arg.rsplit('/').next().unwrap_or(arg);
        if arg.is_empty() {
            continue;
        }
        title.push(' ');
        title.push_str(arg);
        if !RUNNERS.contains(&arg) {
            break;
        }
    }
    Some(title)
}

/// A command line as a list of running things names it: `ssh db-prod` for a login, else its
/// [`short_command`].
pub fn label(command: &str) -> Option<String> {
    short_command(command).or_else(|| Some(format!("ssh {}", ssh_host(command)?))) // i18n: verbatim
}
