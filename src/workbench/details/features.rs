//! The features tab of an extension, read when the user opens it.
use super::*;
use crate::{installed, installed::features::Feature, registry};
use gpui::{ListAlignment, ListState, px};

/// How an extension runs now. This comes from the window, not from a package.
pub const RUNTIME: &str = "Runtime Status";

pub enum Features {
    Unloaded,
    Loading {
        _task: Task<()>,
    },
    Failed(String),
    Ready {
        list: Vec<Feature>,
        /// The label of the feature that the user chose.
        chosen: Option<&'static str>,
        rows: ListState,
    },
}

impl Features {
    fn ready(list: Vec<Feature>) -> Self {
        Self::Ready {
            list,
            chosen: None,
            rows: ListState::new(0, ListAlignment::Top, px(300.)),
        }
    }
}

impl ExtensionPage {
    pub(super) fn load_features(&mut self, cx: &mut Context<Workbench>) {
        let PageState::Ready { package, .. } = &self.state else {
            return;
        };
        if !matches!(self.features, Features::Unloaded | Features::Failed(_)) {
            return;
        }
        let (item, package) = (self.listing.clone(), package.clone());
        let load = cx.background_spawn(async move {
            match package.as_deref() {
                Some(path) => installed::features::fetch(&item, path),
                None => registry::features::fetch(&item),
            }
        });
        // The task goes away with this page.
        self.features = Features::Loading {
            _task: cx.spawn(async move |this, cx| {
                let result = load.await;
                let _ = this.update(cx, |app, cx| {
                    let page = app.tabs.iter_mut().find_map(|tab| match tab {
                        Tab::Extension(page) => Some(page),
                        _ => None,
                    });
                    if let Some(page) = page {
                        page.features = match result {
                            Ok(list) => Features::ready(list),
                            Err(error) => Features::Failed(format!("{error:#}")),
                        };
                        cx.notify();
                    }
                });
            }),
        };
    }
}

impl Workbench {
    pub(in crate::workbench) fn choose_feature(
        &mut self,
        label: &'static str,
        cx: &mut Context<Self>,
    ) {
        if let Some(Tab::Extension(page)) = self.tabs.get_mut(self.active)
            && let Features::Ready { chosen, rows, .. } = &mut page.features
        {
            *chosen = Some(label);
            // The other rows have other heights.
            rows.reset(0);
            cx.notify();
        }
    }
}
