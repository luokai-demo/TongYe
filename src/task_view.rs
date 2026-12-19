use super::*;
use std::{collections::HashMap, rc::Rc, sync::Weak};

// Positions are valid only in the immutable Board used to build the index.
// Each list captures that same snapshot when it is handed to GPUI.
#[derive(Default)]
pub(super) struct Lane {
    pub rows: Rc<Vec<usize>>,
    // Cumulative row bottoms for regular and narrow cards. Rebuilt with
    // filtering, never on pointer movement or scrolling.
    pub bottoms: [Rc<Vec<u32>>; 2],
    pub count: usize,
    pub done: usize,
}

#[derive(Default, PartialEq)]
pub(super) struct Filter {
    pub page: Page,
    pub query: String,
    pub only_files: bool,
    pub hide_done: bool,
    pub marker: Option<Id>,
}

#[derive(Default)]
pub(super) struct TaskView {
    source: Weak<Board>,
    pub filter: Filter,
    pub completion: (usize, usize),
    pub file_count: usize,
    pub blob_count: usize,
    pub lanes: HashMap<Id, Lane>,
    pub rows: Rc<Vec<usize>>,
    pub files: Rc<Vec<(usize, usize)>>,
}

impl TaskView {
    fn matches(&self, board: &Arc<Board>, filter: &Filter) -> bool {
        self.source.as_ptr() == Arc::as_ptr(board) && &self.filter == filter
    }

    pub fn rebuild(&mut self, board: &Arc<Board>, filter: Filter) {
        if self.matches(board, &filter) {
            return;
        }
        let mut next = TaskView {
            source: Arc::downgrade(board),
            ..Self::default()
        };
        let mut rows = Vec::new();
        let mut files = Vec::new();
        if filter.page == Page::Board {
            next.lanes.extend(
                board
                    .settings
                    .columns
                    .iter()
                    .map(|c| (c.id.clone(), Lane::default())),
            );
        }
        let q = &filter.query;
        for (i, t) in board.tasks.iter().enumerate() {
            if t.deleted {
                if filter.page == Page::Trash && t.matches(q, false) {
                    rows.push(i);
                }
                continue;
            }
            next.completion.0 += usize::from(t.done);
            next.completion.1 += 1;
            next.file_count += t.files.len();
            match filter.page {
                Page::Board => {
                    let lane = next.lanes.get_mut(&t.col);
                    let visible = (!filter.hide_done || !t.done)
                        && filter.marker.as_ref().is_none_or(|key| {
                            board.settings.mark_ids.get(t.mark.wrapping_sub(1)) == Some(key)
                                || (key.is_empty() && t.mark == 0)
                        })
                        && t.matches(q, filter.only_files);
                    if visible {
                        rows.push(i);
                    }
                    if let Some(lane) = lane {
                        lane.count += 1;
                        lane.done += usize::from(t.done);
                        if visible {
                            Rc::make_mut(&mut lane.rows).push(i);
                            for narrow in [false, true] {
                                let ends = Rc::make_mut(&mut lane.bottoms[usize::from(narrow)]);
                                let y = ends.last().copied().unwrap_or_default();
                                ends.push(y + u32::from(ui::task_height(t, narrow)));
                            }
                        }
                    }
                }
                Page::Files if !t.files.is_empty() => {
                    let matches = t.matches(q, false);
                    for (j, file) in t.files.iter().enumerate() {
                        if matches || file.name.to_lowercase().contains(q) {
                            files.push((i, j))
                        }
                    }
                }
                _ => {}
            }
        }
        if filter.page == Page::Logs {
            next.blob_count = board.refs().len();
        }
        next.filter = filter;
        next.rows = Rc::new(rows);
        next.files = Rc::new(files);
        *self = next;
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Board, Filter, Item, Page, Rc, TaskView, store::FileRef};

    fn example() -> Arc<Board> {
        let mut b = Board::default();
        let c = &b.settings.columns;
        let mut t = Item::new(&c[0], "Alpha");
        t.due = "2027-03-07".into();
        t.mark = 1;
        t.files.push(FileRef {
            name: "Notes.txt".into(),
            ..Default::default()
        });
        let mut done = Item::new(&c[1], "Beta");
        done.done = true;
        let mut trash = Item::new(&c[0], "Old");
        trash.deleted = true;
        let mut last = Item::new(&c[0], "Gamma");
        last.tags.push("Alpha".into());
        b.tasks = vec![t, done, trash, last]
            .into_iter()
            .map(Arc::new)
            .collect();
        Arc::new(b)
    }

    #[test]
    fn reuse_rows_until_snapshot_or_filter_changes() {
        let b = example();
        let mut view = TaskView::default();
        view.rebuild(&b, Filter::default());
        let rows = view.rows.clone();
        let id = &b.settings.columns[0].id;
        let lane = &view.lanes[id];
        assert_eq!(*lane.rows, [0, 3]);
        assert_eq!(*rows, [0, 1, 3]);
        assert_eq!(view.completion, (1, 3));
        let lane = lane.rows.clone();
        view.rebuild(&b, Filter::default());
        assert!(Rc::ptr_eq(&rows, &view.rows));
        assert!(Rc::ptr_eq(&lane, &view.lanes[id].rows));
        view.rebuild(
            &b,
            Filter {
                hide_done: true,
                ..Filter::default()
            },
        );
        assert_eq!(*view.rows, [0, 3]);
        assert_eq!(view.completion, (1, 3));
        view.rebuild(
            &b,
            Filter {
                only_files: true,
                ..Filter::default()
            },
        );
        assert_eq!(*view.rows, [0]);
        view.rebuild(
            &b,
            Filter {
                marker: Some(String::new()),
                ..Filter::default()
            },
        );
        assert_eq!(*view.rows, [1, 3]);
        view.rebuild(
            &b,
            Filter {
                marker: Some(b.settings.mark_ids[0].clone()),
                ..Filter::default()
            },
        );
        assert_eq!(*view.rows, [0]);
        let search = || Filter {
            query: "alpha".into(),
            ..Filter::default()
        };
        view.rebuild(&b, search());
        assert_eq!(*view.rows, [0, 3]);
        let mut next = (*b).clone();
        next.tasks.swap(0, 1);
        view.rebuild(&Arc::new(next), search());
        assert_eq!(*view.rows, [1, 3]);
    }

    #[test]
    fn switching_pages_keeps_unfiltered_counts_and_search_scope() {
        let b = example();
        let mut view = TaskView::default();
        view.rebuild(
            &b,
            Filter {
                page: Page::Trash,
                query: "old".into(),
                ..Filter::default()
            },
        );
        assert_eq!(*view.rows, [2]);
        view.rebuild(
            &b,
            Filter {
                page: Page::Files,
                query: "notes".into(),
                ..Filter::default()
            },
        );
        assert_eq!(*view.files, [(0, 0)]);
        view.rebuild(
            &b,
            Filter {
                page: Page::Files,
                query: "missing".into(),
                ..Filter::default()
            },
        );
        assert!(view.files.is_empty());
        assert_eq!(view.file_count, 1);
        assert_eq!(view.completion, b.completion());
        view.rebuild(&b, Filter::default());
        assert_eq!(view.lanes[&b.settings.columns[1].id].done, 1);
    }
}
