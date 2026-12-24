//! Code OSS exchanges an alternating-axis grid. GPUI lays out two children
//! per divider. Preserve depth-first group order in both directions.
use super::*;
use anyhow::{Result, bail, ensure};
use groups::Layout;
mod neighbors;
mod resize;
pub(super) use neighbors::Direction;

const PREFIX: &str = "workbench.action.editorLayout";
const GET: &str = "vscode.getEditorLayout";
const SET: &str = "vscode.setEditorLayout";
const ALIAS: &str = "layoutEditorGroups";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, GET | SET | ALIAS) || id.starts_with(PREFIX)
}

fn preset(id: &str) -> Result<Value> {
    let (stacked, groups) = match id.strip_prefix(PREFIX).unwrap_or_default() {
        "Single" => (false, json!([{}])),
        "TwoColumns" => (false, json!([{}, {}])),
        "ThreeColumns" => (false, json!([{}, {}, {}])),
        "TwoRows" => (true, json!([{}, {}])),
        "ThreeRows" => (true, json!([{}, {}, {}])),
        "TwoByTwoGrid" => (false, json!([{"groups":[{},{}]},{"groups":[{},{}]}])),
        "TwoRowsRight" => (false, json!([{},{"groups":[{},{}]}])),
        "TwoColumnsBottom" => (true, json!([{},{"groups":[{},{}]}])),
        _ => bail!("Unknown editor layout command."),
    };
    Ok(json!({"orientation":u8::from(stacked),"groups":groups}))
}

fn parse(layout: &Value, default_stacked: bool) -> Result<(Layout, bool)> {
    let stacked = match layout.get("orientation") {
        None => default_stacked,
        Some(n) if n == 0 => false,
        Some(n) if n == 1 => true,
        _ => bail!("Invalid editor layout orientation."),
    };
    Ok((branch(&layout["groups"], stacked, 0, &mut 0)?, stacked))
}

fn branch(groups: &Value, stacked: bool, depth: usize, leaves: &mut usize) -> Result<Layout> {
    let list = groups
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Expected an editor group list."))?;
    ensure!(
        !list.is_empty() && list.len() <= 64 && depth < 16,
        "Invalid editor group count or nesting depth."
    );
    let mut children = Vec::with_capacity(list.len());
    let mut max = 0_f64;
    let mut blanks = 0;
    for child in list {
        ensure!(
            child.is_object() && child.get("orientation").is_none(),
            "Invalid editor group."
        );
        let size = match child.get("size") {
            Some(s) => s
                .as_f64()
                .filter(|s| s.is_finite() && *s >= 0.)
                .ok_or_else(|| anyhow::anyhow!("Invalid editor group size."))?,
            None => 0.,
        };
        max = max.max(size);
        blanks += usize::from(size == 0.);
        let part = if let Some(nested) = child.get("groups") {
            branch(nested, !stacked, depth + 1, leaves)?
        } else {
            *leaves += 1;
            ensure!(*leaves <= 64, "Editor layout exceeds 64 groups.");
            Layout::Leaf
        };
        children.push((part, size));
    }
    // Grid.sanitizeGridNodeDescriptor divides the sum of known sizes
    // among the unspecified siblings. Scale first to avoid f64 overflow.
    let unit = if max == 0. { 1. } else { max };
    let missing = if max == 0. {
        1.
    } else {
        children.iter().map(|(_, s)| *s / unit).sum::<f64>() / blanks.max(1) as f64
    };
    for (_, size) in &mut children {
        *size = if *size == 0. { missing } else { *size / unit };
    }
    Ok(combine(&mut children, stacked).0)
}

// Balance wide sibling lists to keep render and session serialization depth bounded.
pub(super) fn combine(nodes: &mut [(Layout, f64)], stacked: bool) -> (Layout, f64) {
    if nodes.len() == 1 {
        return std::mem::take(&mut nodes[0]);
    }
    let (left, right) = nodes.split_at_mut(nodes.len() / 2);
    let (a, x) = combine(left, stacked);
    let (b, y) = combine(right, stacked);
    let total = x + y;
    (
        Layout::Split {
            stacked,
            fraction: if total > 0. { (x / total) as f32 } else { 0.5 },
            children: Box::new([a, b]),
        },
        total,
    )
}

impl Layout {
    pub(super) fn split_fraction(&self, length: f32) -> f32 {
        let Self::Split {
            stacked,
            fraction,
            children,
        } = self
        else {
            return 1.;
        };
        let axis = usize::from(*stacked);
        let first = children[0].minimum()[axis];
        let second = children[1].minimum()[axis];
        if length <= first + second {
            first / (first + second)
        } else {
            (length * fraction).clamp(first, (length - second).max(first)) / length
        }
    }

    fn mixed(&self, root: bool) -> bool {
        match self {
            Self::Leaf => false,
            Self::Split {
                stacked, children, ..
            } => *stacked != root || children.iter().any(|c| c.mixed(root)),
        }
    }

    fn describe(&self, stacked: bool, extent: [f32; 2]) -> Value {
        let mut groups = vec![];
        self.collect_grid(stacked, extent, &mut groups);
        json!({"orientation":u8::from(stacked),"groups":groups})
    }

    fn collect_grid(&self, axis: bool, extent: [f32; 2], output: &mut Vec<Value>) {
        let i = usize::from(axis);
        let length = extent[i];
        if let Self::Split {
            stacked, children, ..
        } = self
            && *stacked == axis
        {
            let mut part = extent;
            part[i] = (length * self.split_fraction(length)).round();
            children[0].collect_grid(axis, part, output);
            part[i] = length - part[i];
            children[1].collect_grid(axis, part, output);
        } else {
            let mut child = json!({"size":length as u32});
            if matches!(self, Self::Split { .. }) {
                let mut nested = vec![];
                self.collect_grid(!axis, extent, &mut nested);
                child["groups"] = Value::Array(nested);
            }
            output.push(child);
        }
    }
}

impl Workbench {
    pub(super) fn editor_layout_command(
        &mut self,
        id: &str,
        input: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let root = self.groups.root_stacked();
        let layout = &self.groups.layout;
        if id == GET {
            let (_, mut extent) = self.editor_area(window);
            if let Some(widths) = self.centered_widths(extent[0]) {
                extent[0] = widths.editor;
            }
            return Ok(layout.describe(root, extent.map(|v| v.max(0.).round())));
        }
        let (next, stacked) = if matches!(id, SET | ALIAS) {
            parse(input, if layout.mixed(root) { root } else { !root })?
        } else {
            parse(&preset(id)?, false)?
        };
        self.arrange_groups(next, stacked, window, cx);
        Ok(Value::Null)
    }

    pub(super) fn arrange_groups(
        &mut self,
        next: Layout,
        stacked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.resizing = None;
        self.groups.sync(self.tabs.len(), self.active);
        self.groups.apply_layout(next, stacked);
        self.active = self.coalesce_views(self.active, window, cx);
        if self.active == NO_EDITOR
            && let Some(index) = self.groups.selected(self.groups.focused())
        {
            self.activate(index, window, cx);
        }
        // Extensions reading tabGroups immediately after await must see the
        // new columns before the command reply, including all empty groups.
        self.sync_tabs();
        self.sync_panels();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_layout_round_trips_mixed_axes_and_missing_sizes() {
        let (layout, root) = parse(
            &json!({"groups":[{"size":2},{"size":1},{"groups":[{},{}]}]}),
            false,
        )
        .unwrap();
        assert!(layout.mixed(root));
        let grid = layout.describe(root, [1800., 720.]);
        assert_eq!(
            grid,
            json!({"orientation":0,"groups":[{"size":600},{"size":300},{"size":900,"groups":[{"size":360},{"size":360}]}]})
        );
        let (next, root) = parse(&grid, true).unwrap();
        assert_eq!(next.describe(root, [1800., 720.]), grid);
        let (all, root) =
            parse(&json!({"orientation":1,"groups":[{},{},{"size":0}]}), false).unwrap();
        assert_eq!(
            all.describe(root, [1000., 900.])["groups"],
            json!([{"size":300},{"size":300},{"size":300}])
        );
    }

    #[test]
    fn sizing_observes_minimums_and_retains_singleton_wrappers() {
        let (layout, root) = parse(
            &json!({"orientation":1,"groups":[{"groups":[{"size":1},{"size":9}]}]}),
            false,
        )
        .unwrap();
        let out = layout.describe(root, [880., 700.]);
        assert_eq!(
            out,
            json!({"orientation":1,"groups":[{"size":700,"groups":[{"size":190},{"size":690}]}]})
        );
        assert_eq!(
            layout.describe(root, [300., 200.])["groups"][0]["groups"][0]["size"],
            150
        );
    }

    #[test]
    fn presets_have_correct_leaf_counts_and_round_trip() {
        let mut counts = vec![];
        for (id, _, _) in COMMANDS.iter().filter(|(id, _, _)| id.starts_with(PREFIX)) {
            let (layout, root) = parse(&preset(id).unwrap(), false).unwrap();
            let out = layout.describe(root, [1200., 900.]);
            let (again, axis) = parse(&out, !root).unwrap();
            assert_eq!(again.describe(axis, [1200., 900.]), out);
            counts.push(layout.count());
        }
        assert_eq!(counts, [1, 2, 3, 2, 3, 4, 3, 3]);
    }

    #[test]
    fn invalid_layouts_are_rejected_before_applying_any_changes() {
        let mut deep = json!({});
        for _ in 0..17 {
            deep = json!({"groups":[deep]});
        }
        for value in [
            json!({}),
            json!({"groups":[]}),
            json!({"orientation":2,"groups":[{}]}),
            json!({"groups":[{},false]}),
            json!({"groups":[{"groups":[]}] }),
            json!({"groups":[{"size":-1}]}),
            json!({"groups": vec![json!({});65]}),
            deep,
        ] {
            assert!(parse(&value, false).is_err());
        }
        let (wide, root) = parse(&json!({"groups":vec![json!({});64]}), false).unwrap();
        assert_eq!(
            wide.describe(root, [1280., 900.])["groups"]
                .as_array()
                .unwrap()
                .len(),
            64
        );
        let saved = serde_json::to_string(&wide).unwrap();
        assert_eq!(serde_json::from_str::<Layout>(&saved).unwrap(), wide);
    }
}
