//! What the view does: selecting and scrolling, staging, discarding, committing, pushing and
//! pulling, switching views, and the pull request actions.

use super::*;

impl View {
    /// Selects a file from a click; in one column that opens its diff.
    pub fn click_file(&mut self, i: usize) {
        self.focus = if self.single.get() { Focus::Diff } else { Focus::Files };
        self.select(i);
    }

    /// In one column, whether what the list selects shows instead of the list.
    pub fn shows_selected(&self) -> bool {
        match self.mode {
            // The commit box is under the files.
            Mode::Changes => self.focus == Focus::Diff && self.commit.is_none(),
            Mode::History | Mode::Prs => self.opened,
        }
    }

    /// In one column, shows the selected commit or pull request; false when both columns show
    /// or it is open already.
    pub fn open_selected(&mut self) -> bool {
        let opens = self.single.get() && !self.opened;
        self.opened |= opens;
        opens
    }

    /// In one column, goes back to the list; false when it already shows.
    pub fn back(&mut self) -> bool {
        if !self.single.get() || !self.shows_selected() {
            return false;
        }
        self.focus = Focus::Files;
        self.anchor = None;
        self.opened = false;
        true
    }

    /// Puts the cursor on a diff row from a click.
    pub fn click_row(&mut self, i: usize) {
        self.focus = Focus::Diff;
        self.cursor = i.min(self.rows.len().saturating_sub(1));
        self.anchor = None;
        // What was pressed is in sight; a tall line must not jump back to its start.
        self.follow.set(false);
    }

    /// Scrolls the diff by `lines` from the wheel, leaving the cursor where it is.
    pub fn scroll(&mut self, lines: isize) {
        Self::scroll_in(&self.diff_rows(), &self.diff_top, self.sight.get().h, lines);
        self.follow.set(false);
    }

    /// Scrolls `rows` drawn from `top` in `h` points by `lines`, their end stopping at the bottom.
    fn scroll_in(rows: &Rows, top: &Cell<Top>, h: f32, lines: isize) {
        top.set(rows.step(top.get(), lines).min(rows.last_top(h)));
    }

    /// The diff's rows as last drawn, unified or side by side.
    pub fn diff_rows(&self) -> Rows<'_> {
        if !self.sight.get().split {
            return self.unified_rows();
        }
        let w = self.sight.get().text_w;
        Rows {
            len: self.pairs.len(),
            size: Box::new(move |i| {
                let pair = self.pairs[i];
                let lines = [pair.left, pair.right]
                    .into_iter()
                    .flatten()
                    .filter_map(|l| self.diff_line(pair.hunk, l))
                    .map(|l| l.height_in(w));
                (lines.max().unwrap_or(1), look::LINE)
            }),
        }
    }

    /// The diff's unified rows, whichever way it is drawn: the cursor moves by them.
    fn unified_rows(&self) -> Rows<'_> {
        let w = self.sight.get().text_w;
        Rows {
            len: self.rows.len(),
            size: Box::new(move |i| {
                let r = self.rows[i];
                let line = r.line.and_then(|l| self.diff_line(r.hunk, l));
                (line.map_or(1, |l| l.height_in(w)), look::LINE)
            }),
        }
    }

    fn diff_line(&self, hunk: usize, line: usize) -> Option<&git::Line> {
        self.diff.as_ref()?.1.hunks.get(hunk)?.lines.get(line)
    }

    /// The diff's row under the cursor, as it is drawn: the side-by-side one when `split`.
    pub fn cursor_row(&self) -> usize {
        if !self.sight.get().split {
            return self.cursor;
        }
        let Some(r) = self.rows.get(self.cursor) else { return 0 };
        self.pairs
            .iter()
            .position(|p| {
                p.hunk == r.hunk
                    && (r.line.is_none() && p.header || r.line.is_some() && (p.left == r.line || p.right == r.line))
            })
            .unwrap_or(0)
    }

    /// Scrolls the file list by `rows` (`lines` long, as drawn) from the wheel, leaving the
    /// selection where it is.
    pub fn scroll_files(&mut self, rows: isize, lines: usize) {
        let max = lines.saturating_sub(self.files_fit.get().max(1));
        let top = (self.files_top.get() as isize + rows).clamp(0, max as isize);
        self.files_top.set(top as usize);
        self.files_follow.set(false);
    }

    /// Scrolls the stream by `lines` from the wheel.
    pub fn scroll_stream(&mut self, lines: isize) {
        Self::scroll_in(&self.stream_rows(), &self.s_top, self.sight.get().h, lines);
        self.follow.set(false);
    }

    /// Scrolls the files of the commit shown by `lines` from the wheel.
    pub fn scroll_shown(&mut self, lines: isize) {
        if let Some((_, files)) = &self.shown {
            let sight = self.sight.get();
            let rows = stream::commit_rows(files, sight.text_w);
            Self::scroll_in(&rows, &self.shown_top, sight.h, lines);
        }
    }

    pub(super) fn first_change(&self) -> usize {
        let Some((_, diff)) = &self.diff else { return 0 };
        self.rows
            .iter()
            .position(|r| {
                r.line
                    .is_some_and(|l| diff.hunks[r.hunk].lines[l].kind != Kind::Context)
            })
            .unwrap_or(0)
    }

    /// The paths a file operation acts on: a rename's old path too, so both sides move.
    pub(super) fn paths(file: &File) -> Vec<String> {
        let mut out = vec![file.path.clone()];
        out.extend(file.orig.clone());
        out
    }

    pub(super) fn act(&mut self, op: Op) {
        if self.link.is_none() {
            // A scene or test: nothing to run, so say what would happen.
            self.say(op.done(), true);
            return;
        }
        self.ask(Ask::Do(op));
    }

    pub(super) fn act_pr(&mut self, act: Act) {
        if self.link.is_none() {
            self.say(format!("{act:?}"), true);
            return;
        }
        self.ask(Ask::Pr(act));
    }

    /// Space on a file: stages it, or unstages it when staged.
    pub fn toggle_file(&mut self) {
        let Some(file) = self.file().cloned() else { return };
        self.toggle(&file);
    }

    pub(super) fn toggle(&mut self, file: &File) {
        let op = match file.section {
            Section::Staged => Op::Unstage(Self::paths(file)),
            _ => Op::Stage(Self::paths(file)),
        };
        self.act(op);
    }

    /// `a`: stages everything, or unstages everything when nothing is left to stage.
    pub fn toggle_all(&mut self) {
        let unstaged = self.status.files.iter().any(|f| f.section != Section::Staged);
        self.stage_all(unstaged);
    }

    /// Stages every change, or unstages every staged one.
    pub fn stage_all(&mut self, stage: bool) {
        let all = vec![".".to_string()];
        self.act(if stage { Op::Stage(all) } else { Op::Unstage(all) });
    }

    /// The lines of the hunk under the cursor that the next stage acts on: the range from the
    /// anchor, or the cursor's line; `None` for the whole hunk (the cursor on its header).
    pub(super) fn picked(&self) -> Option<(usize, Option<Vec<usize>>)> {
        let row = *self.rows.get(self.cursor)?;
        let Some(line) = row.line else {
            return Some((row.hunk, None));
        };
        let (a, b) = match self.anchor {
            Some(anchor) => (anchor.min(self.cursor), anchor.max(self.cursor)),
            None => (self.cursor, self.cursor),
        };
        let lines: Vec<usize> = self.rows[a..=b]
            .iter()
            .filter(|r| r.hunk == row.hunk)
            .filter_map(|r| r.line)
            .collect();
        Some((row.hunk, Some(if lines.is_empty() { vec![line] } else { lines })))
    }

    /// How many lines the range picks, for the hunk header's "3 lines selected".
    pub fn picked_lines(&self) -> usize {
        match self.layout {
            Layout::List if self.anchor.is_some() => self.picked().and_then(|(_, l)| l).map_or(0, |l| l.len()),
            Layout::Stream if self.s_anchor.is_some() => {
                self.stream_picked().and_then(|(.., l)| l).map_or(0, |l| l.len())
            }
            _ => 0,
        }
    }

    /// Space in the diff: stages (or unstages, in the staged list) the picked lines; `whole`
    /// takes the cursor's whole hunk.
    pub fn toggle_lines(&mut self, whole: bool) {
        let (Some((file, diff)), Some((hunk, lines))) = (self.diff.clone(), self.picked()) else {
            return;
        };
        self.anchor = None;
        self.stage_pick(&file, &diff, hunk, if whole { None } else { lines });
    }

    /// Stages (or unstages, in the staged list) `lines` of hunk `hunk` of `file`, or the
    /// whole hunk.
    pub(super) fn stage_pick(&mut self, file: &File, diff: &Diff, hunk: usize, lines: Option<Vec<usize>>) {
        let op = match file.section {
            // Git applies a patch only to a file it knows: an untracked one is added with
            // intent to add first, so a line or a hunk of it can be staged.
            Section::Untracked if lines.is_some() || diff.hunks.len() > 1 => {
                let Some(patch) = git::patch(diff, hunk, lines.as_deref(), Way::Forward) else {
                    self.say(crate::t!("git.say.nothing-to-stage"), false);
                    return;
                };
                Op::StageNew {
                    path: file.path.clone(),
                    patch,
                }
            }
            Section::Untracked => Op::Stage(vec![file.path.clone()]),
            section => {
                let way = if section == Section::Staged {
                    Way::Reverse
                } else {
                    Way::Forward
                };
                let Some(patch) = git::patch(diff, hunk, lines.as_deref(), way) else {
                    self.say(crate::t!("git.say.nothing-to-stage"), false);
                    return;
                };
                Op::Apply {
                    patch,
                    cached: true,
                    way,
                }
            }
        };
        self.act(op);
    }

    /// `d` or `x`: asks before throwing away the selected file's changes, or, in the diff, the
    /// picked lines.
    pub fn discard(&mut self) {
        if self.layout == Layout::Stream {
            return self.discard_stream();
        }
        let Some(file) = self.file().cloned() else { return };
        let lines = (self.focus == Focus::Diff).then(|| self.picked()).flatten();
        let diff = self.diff.as_ref().map(|(_, d)| d.clone());
        self.ask_discard(&file, diff.as_ref(), lines);
    }

    pub(super) fn ask_discard(&mut self, file: &File, diff: Option<&Diff>, lines: Option<(usize, Option<Vec<usize>>)>) {
        if file.section == Section::Staged {
            self.say(crate::t!("git.say.unstage-first"), false);
            return;
        }
        let untracked = file.section == Section::Untracked;
        let lines = lines.filter(|_| !untracked);
        let confirm = match (lines, diff) {
            (Some((hunk, lines)), Some(diff)) => {
                let Some(patch) = git::patch(diff, hunk, lines.as_deref(), Way::Reverse) else {
                    return;
                };
                Confirm {
                    question: if lines.is_some() {
                        crate::t!("git.confirm.discard-lines", path = file.path)
                    } else {
                        crate::t!("git.confirm.discard-hunk", path = file.path)
                    },
                    what: Confirmed::Git(Op::Apply {
                        patch,
                        cached: false,
                        way: Way::Reverse,
                    }),
                }
            }
            _ => Confirm {
                question: if untracked {
                    crate::t!("git.confirm.delete", path = file.path)
                } else {
                    crate::t!("git.confirm.discard-all", path = file.path)
                },
                what: Confirmed::Git(Op::Discard {
                    path: file.path.clone(),
                    untracked,
                }),
            },
        };
        self.confirm = Some(confirm);
    }

    /// Runs what a confirmation asked about.
    pub fn confirmed(&mut self, what: Confirmed) {
        match what {
            Confirmed::Git(op) => self.act(op),
            Confirmed::Pr(act) => self.act_pr(act),
        }
    }

    /// Opens the commit box, with what was written in it before.
    pub fn open_commit(&mut self) {
        if self.commit.is_none() {
            self.commit = Some(std::mem::take(&mut self.draft));
        }
    }

    /// Leaves the commit box, keeping what it holds.
    pub fn close_commit(&mut self) {
        if let Some(c) = self.commit.take() {
            self.draft = c;
        }
    }

    /// Commits with the message written; amending with an empty one keeps the last message.
    pub fn send_commit(&mut self) {
        let commit = self.commit.take().unwrap_or_else(|| std::mem::take(&mut self.draft));
        let staged = self.status.count(Section::Staged) > 0;
        if !commit.amend && !staged {
            self.say(crate::t!("git.say.nothing-staged"), false);
            self.commit = Some(commit);
            return;
        }
        if !commit.amend && commit.message().trim().is_empty() {
            self.say(crate::t!("git.say.write-message"), false);
            self.commit = Some(commit);
            return;
        }
        self.act(Op::Commit {
            message: commit.message().trim().to_string(),
            amend: commit.amend,
        });
    }

    /// Flips the amend switch; amending with no message yet starts from the last one.
    pub fn toggle_amend(&mut self) {
        let last = self.last.clone();
        let Some(commit) = &mut self.commit else { return };
        commit.amend = !commit.amend;
        if commit.amend && commit.message().is_empty() {
            commit.set(last);
        }
    }

    /// Text pasted or composed while the commit box is open, in place of the selection.
    pub fn type_text(&mut self, text: &str) {
        if let Some(commit) = &mut self.commit {
            let clean: String = text.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
            commit.edit.insert(&clean);
        }
    }

    pub fn push(&mut self) {
        if self.busy.is_none() {
            self.act(Op::Push);
        }
    }

    pub fn pull(&mut self) {
        if self.busy.is_none() {
            self.act(Op::Pull);
        }
    }

    /// Switches to `mode`, asking for what it shows.
    pub fn set_mode(&mut self, mode: Mode) {
        self.close_commit();
        self.mode = mode;
        self.opened = false;
        match mode {
            Mode::Changes => self.show_commit(),
            Mode::History => self.show_commit(),
            Mode::Prs if self.gh == Gh::Ready || self.gh == Gh::Unknown => self.ask(Ask::Prs),
            Mode::Prs => {}
        }
    }

    /// Switches between the list and the stream, and remembers the choice.
    pub fn toggle_layout(&mut self) {
        self.layout = match self.layout {
            Layout::List => Layout::Stream,
            Layout::Stream => Layout::List,
        };
        if self.link.is_some() {
            self.layout.save();
        }
        self.ask_diffs();
        self.rebuild_stream();
    }

    /// Looks again for `git`, the repository and `gh`.
    pub fn recheck(&mut self) {
        self.ask(Ask::Recheck);
        if self.mode == Mode::Prs {
            self.ask(Ask::Prs);
        }
    }

    /// Asks the app to run `command` in a new pane beside the view.
    pub fn run_in_pane(&mut self, command: impl Into<String>) {
        self.run = Some(command.into());
    }

    pub(super) fn move_file(&mut self, by: isize) {
        let n = self.status.files.len();
        if n == 0 {
            return;
        }
        let to = (self.sel as isize + by).clamp(0, n as isize - 1) as usize;
        if to != self.sel {
            self.select(to);
        }
    }

    /// Moves the diff's cursor by `by` rows; in a line taller than the view, first scrolls
    /// through the rest of it.
    pub(super) fn move_cursor(&mut self, by: isize) {
        let n = self.rows.len();
        if n > 0 && !self.scroll_through(by) {
            self.cursor = (self.cursor as isize + by).clamp(0, n as isize - 1) as usize;
        }
    }

    /// Moves the diff's cursor by about `lines` lines as drawn, so a page never skips over
    /// wrapped ones.
    pub(super) fn page_cursor(&mut self, lines: isize) {
        if self.scroll_through(lines) {
            return;
        }
        let to = self.unified_rows().step(Top::row(self.cursor), lines).row;
        if to == self.cursor {
            self.move_cursor(lines.signum());
        } else {
            self.cursor = to;
        }
    }

    fn scroll_through(&self, by: isize) -> bool {
        let to = self
            .diff_rows()
            .through(self.diff_top.get(), self.cursor_row(), self.sight.get().h, by);
        to.map(|to| self.diff_top.set(to)).is_some()
    }

    /// Moves to the next (or previous) hunk's header.
    pub(super) fn jump_hunk(&mut self, forward: bool) {
        let at = self.rows.get(self.cursor).map_or(0, |r| r.hunk);
        let target = if forward { at + 1 } else { at.saturating_sub(1) };
        let header = if !forward && self.rows.get(self.cursor).is_some_and(|r| r.line.is_some()) {
            at
        } else {
            target
        };
        if let Some(i) = self.rows.iter().position(|r| r.hunk == header && r.line.is_none()) {
            self.cursor = i;
        }
    }

    pub fn select_commit(&mut self, i: usize) {
        self.log_sel = i.min(self.log.len().saturating_sub(1));
        self.show_commit();
    }

    pub fn select_pr(&mut self, i: usize) {
        let n = self.prs.as_ref().map_or(0, Lists::len);
        self.pr_sel = i.min(n.saturating_sub(1));
        if let Some(n) = self.selected_pr()
            && self.detail.as_ref().is_none_or(|d| d.number != n)
        {
            self.detail = None;
            self.ask(Ask::PrDetail(n));
        }
    }

    /// Checks out the selected pull request's branch, unless it is the one checked out.
    pub fn checkout_pr(&mut self) {
        let Some(d) = self.detail.as_deref() else { return };
        if self.status.branch.as_deref() == Some(d.head.as_str()) {
            self.say(crate::t!("git.say.already-checked-out"), false);
            return;
        }
        let n = d.number;
        self.act_pr(Act::Checkout(n));
    }

    pub fn open_pr(&mut self) {
        if let Some(url) = self.detail.as_ref().map(|d| d.url.clone()).filter(|u| !u.is_empty()) {
            self.act_pr(Act::Open(url));
        }
    }

    /// Asks before merging the selected pull request, or says why it cannot be merged yet.
    pub fn merge_pr(&mut self) {
        let Some(d) = self.detail.as_deref() else { return };
        if let Some(why) = d.merge_blocked() {
            self.say(why, false);
            return;
        }
        self.confirm = Some(Confirm {
            question: crate::t!("git.confirm.merge", number = d.number, base = d.base),

            what: Confirmed::Pr(Act::Merge(d.number)),
        });
    }
}

/// Runs what the view in the focused pane asked the app for: a command in a new pane below
/// it, and text on the clipboard.
pub fn serve(s: &mut crate::State, tx: &mut rune::Tx) {
    let tab = &mut s.tabs[s.active];
    let Some(git) = tab.focused_mut().git.as_deref_mut() else {
        return;
    };
    let (run, copy) = (git.run.take(), git.copy.take());
    if let Some(text) = copy {
        tx.copy(text);
    }
    if let Some(command) = run {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let script = format!("{command}; exec \"${{SHELL:-/bin/zsh}}\" -l");
        let wake = s.wake.clone();
        s.tabs[s.active].split_running(
            vec![shell, "-lc".into(), script],
            crate::panes::Split::Down,
            wake.as_ref(),
        );
    }
}
