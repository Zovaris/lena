//! Searching the scrollback, a slice at a time between batches.

use std::time::{Duration, Instant};

use ghostty_vt::search::{Search, Status};
use ghostty_vt::selection::Selection;
use ghostty_vt::terminal::PointSpace;

use super::screen::Screen;
use super::types::{Find, Found, Mark};

/// The longest the thread searches between batches, so a search over a full scrollback never
/// holds up output.
const SEARCH_BUDGET: Duration = Duration::from_millis(2);

impl Screen {
    pub(super) fn find(&mut self, find: Find) -> ghostty_vt::error::Result<()> {
        match find {
            Find::Query(text) => {
                let search = match &mut self.search {
                    Some(search) => search,
                    None => self.search.insert(Search::new(&self.term)?),
                };
                search.set_needle(&self.term, (!text.is_empty()).then_some(text.as_str()))?;
                search.feed(&self.term)?;
            }
            Find::Next | Find::Prev => {
                if let Some(search) = &mut self.search {
                    search.run(&self.term)?;
                    if find == Find::Next {
                        search.select_next(&self.term)?;
                    } else {
                        search.select_prev(&self.term)?;
                    }
                }
            }
            Find::Close => self.search = None,
        }
        Ok(())
    }

    /// Lets the open search see output written since it last looked.
    pub(super) fn feed(&mut self) {
        if let Some(search) = &mut self.search {
            search.feed(&self.term).ok();
        }
    }

    /// Searches for up to [`SEARCH_BUDGET`]; true when the search is still going, so the
    /// results the next batch carries have changed.
    pub(super) fn search_step(&mut self) -> ghostty_vt::error::Result<bool> {
        let Some(search) = &mut self.search else {
            return Ok(false);
        };
        let start = Instant::now();
        let mut status = search.status()?;
        let busy = status != Status::Complete;
        while status != Status::Complete && start.elapsed() < SEARCH_BUDGET {
            status = match status {
                Status::FeedRequired => {
                    search.feed(&self.term)?;
                    search.tick()?
                }
                _ => search.tick()?,
            };
        }
        Ok(busy)
    }

    /// The search results on screen, in screen rows.
    pub(super) fn found(&self, cols: u16) -> ghostty_vt::error::Result<Option<Found>> {
        let Some(search) = &self.search else { return Ok(None) };
        if search.needle()?.is_none() {
            return Ok(Some(Found::default()));
        }
        let total = search.total_matches()?;
        let selected = search.selected_match(&self.term)?;
        let mut marks = Vec::new();
        for m in search.viewport_matches(&self.term)? {
            let current = match &selected {
                Some(s) => m.equals(&self.term, s)?,
                None => false,
            };
            self.mark(&m, cols, current, &mut marks)?;
        }
        Ok(Some(Found {
            total,
            current: search.selected_index()?.map(|i| total.saturating_sub(i)),
            searching: search.status()? != Status::Complete,
            marks,
        }))
    }

    /// Adds the screen rows `m` covers to `marks`, clipped to the screen.
    pub(super) fn mark(
        &self,
        m: &Selection<'_>,
        cols: u16,
        current: bool,
        marks: &mut Vec<Mark>,
    ) -> ghostty_vt::error::Result<()> {
        let rows = u32::from(self.term.rows()?);
        let at = |r| self.term.point_from_grid_ref(r, PointSpace::Screen);
        let (Some(a), Some(b), Some(top)) = (at(&m.start())?, at(&m.end())?, self.top()?) else {
            return Ok(());
        };
        for y in a.y.max(top)..=b.y.min(top + rows - 1) {
            let from = if y == a.y { a.x } else { 0 };
            let to = if y == b.y { b.x + 1 } else { cols };
            marks.push(Mark {
                y: (y - top) as u16,
                from,
                to: to.min(cols),
                current,
            });
        }
        Ok(())
    }
}
