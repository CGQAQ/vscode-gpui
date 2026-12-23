//! The most popular extensions, for a window where nothing is installed. They
//! come from the registry, so nothing happens before the user opens the shelf.
use super::*;
use crate::registry::search::{self, Search, Sort as Order};

#[derive(Default)]
pub(in crate::workbench) struct Popular {
    pub items: Vec<Listing>,
    pub loaded: bool,
    pub loading: bool,
    pub error: Option<String>,
    task: Option<Task<()>>,
}

impl Workbench {
    pub(in crate::workbench) fn load_popular(&mut self, again: bool, cx: &mut Context<Self>) {
        let state = &mut self.gallery.shelves.popular;
        if self.disable_extensions || state.loading || state.loaded && !again {
            return;
        }
        state.loading = true;
        state.error = None;
        let found = cx.background_spawn(async move {
            let search = Search {
                sort: Order::Downloads,
                ..Default::default()
            };
            search::find(&search, 0)
        });
        state.task = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |app, cx| {
                let state = &mut app.gallery.shelves.popular;
                state.loading = false;
                match found {
                    Ok(found) => {
                        state.items = found.page.items;
                        state.loaded = true;
                    }
                    Err(error) => state.error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}
