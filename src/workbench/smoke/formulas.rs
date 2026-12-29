//! Formulas in the cells of a notebook, which the window draws, and in the
//! preview of a Markdown file, which its page draws.
use super::markdown_preview_probe::Page;
use super::*;
use gpui::AsyncApp;

const CELLS: [&str; 7] = [
    "# Formulas\n\nThe area $A = \\pi r^2$ of a circle, $e^{i\\pi} + 1 = 0$, $\\frac{a+b}{c}$ and $\\sqrt{x^2 + y^2}$ stand in the text. It costs $5 or $10.\n\n$$\\int_0^\\infty e^{-x^2}\\,dx = \\frac{\\sqrt{\\pi}}{2} \\qquad \\sum_{n=1}^{\\infty} \\frac{1}{n^2} = \\frac{\\pi^2}{6} \\qquad \\lim_{x \\to 0} \\frac{\\sin x}{x} = 1$$\n\n$$\nx = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}\n$$",
    "\\begin{align}\nf(x) &= \\begin{cases} x & \\text{if } x > 0 \\\\ -x & \\text{otherwise} \\end{cases} \\\\\nM &= \\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix} \\begin{bmatrix} 1 & 0 \\\\ 0 & 1 \\end{bmatrix}\n\\end{align}\n\nand then\n\n```math\n\\left( \\frac{\\partial f}{\\partial x} \\middle| \\frac{c}{d} \\right] \\left\\{ \\frac{\\frac{1}{2}}{3} \\right\\} \\left\\langle x \\middle| \\frac{y}{2} \\right\\rangle \\left\\lfloor \\frac{n}{2} \\right\\rfloor \\left\\lVert \\frac{v}{2} \\right\\rVert\n```",
    "$$\\newcommand{\\R}{\\mathbb{R}} \\underbrace{1 + 2 + \\cdots + n}_{\\frac{n(n+1)}{2}} \\quad \\overbrace{a + b}^{c} \\quad \\overline{AB} \\quad \\underline{x+y} \\quad \\hat{x} \\ \\widehat{xyz} \\ \\vec{v} \\ \\dot{x} \\ \\tilde{n} \\ \\bar{y} \\ \\overrightarrow{AB}$$\n\nHere $x \\in \\R$, $\\mathcal{L}$, $\\mathfrak{g}$, $\\mathbf{v}$, $\\mathrm{d}x$, $\\boldsymbol{\\alpha}$, $\\mathsf{Ab}$, $\\mathtt{x1}$, $f'(x)$, $f''$, $x'^2_1$, $\\int_a^b x$, $\\sum_i a_i$, $\\binom{n}{k}$, $\\sqrt[3]{x}$.",
    "$$A \\xrightarrow[below]{above\\ long} B \\xleftarrow{} C \\Rightarrow \\color{red} x + \\textcolor{#00aa00}{y} \\quad \\boxed{E = mc^2} \\quad \\cancel{x+y} \\quad \\colorbox{yellow}{\\textcolor{black}{a b}}$$\n\n$$\\begin{array}{|c|cr|} \\hline 1 & 2 & 3 \\\\ \\hdashline 4 & 5 & 666 \\\\ \\hline \\end{array} \\quad \\Bigg( \\bigg( \\Big( \\big( ( \\quad \\Bigg\\{ \\Bigg[ \\Bigg\\langle \\Bigg| \\Bigg\\| \\Bigg/ \\Bigg\\uparrow \\sum_{\\substack{i<n \\\\ j<m}} a_{ij} \\tag{*}$$",
    "Wrong: $\\undefined{x}$ and $x^2^3$.\n\n$$\\frac{1}$$",
    "$$\\oint_C \\vec{F} \\cdot d\\vec{r} = \\iint_S (\\nabla \\times \\vec{F}) \\cdot d\\vec{S} \\qquad \\prod_{i=1}^n x_i \\qquad \\det A = \\operatorname{tr} B + \\operatorname*{arg\\,max}_x f$$\n\n- one $a_1$\n- two\n\n  $$b^{2^{2^2}}_{i_{j_k}}$$\n\n> $$\\frac{1}{1 + \\frac{1}{1 + \\frac{1}{x}}}$$",
    "| Name | Formula |\n|---|---|\n| Mass | $E = mc^2$ |\n| Wave | $\\lambda = \\frac{h}{p}$ |\n\n## $\\Gamma(n) = (n-1)!$",
];

fn example() -> Value {
    let markup = CELLS.iter().enumerate();
    let mut cells: Vec<Value> = markup
        .map(|(ix, text)| {
            let id = format!("m{ix}");
            json!({"cell_type": "markdown", "id": id, "metadata": {}, "source": text})
        })
        .collect();
    let shows = |mime: &str, text: &str| json!({"output_type": "display_data", "metadata": {}, "data": {mime: text}});
    cells.push(
        json!({"cell_type": "code", "execution_count": 1, "id": "code", "metadata": {},
        "source": "show()", "outputs": [
            shows("text/latex", "$\\displaystyle \\frac{x^{2}}{2} + \\sin{\\left(x \\right)}$"),
            shows("text/markdown", "The *result* is $x = \\frac{1}{2}$.\n\n$$y = \\sqrt{2}$$"),
            shows("text/latex", "\\left[ 1, \\ \\frac{1}{2}\\right]"),
            shows("text/markdown", "It costs $5 or $10."),
        ]}),
    );
    json!({"cells": cells, "metadata": {"language_info": {"name": "python"}}, "nbformat": 4, "nbformat_minor": 5})
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("formulas");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let settings = json!({"markdown.math.macros": {"\\half": "\\frac{1}{2}"},
        "git.openRepositoryInParentFolders": "never",
        "notebook.output.openInPreviewEditor.enabled": true});
    fs::write(base.join(".vscode/settings.json"), settings.to_string()).unwrap();
    fs::write(base.join("math.ipynb"), example().to_string()).unwrap();
    let mut text = CELLS.join("\n\n");
    text += "\n\nThe own one: $\\half$\n";
    fs::write(base.join("math.md"), text).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![],
    }
}

fn book(app: &Workbench) -> Option<&notebook::Notebook> {
    app.tabs.get(app.active).and_then(Tab::book)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let base = workspace::canonicalize(root.with_file_name("formulas")).unwrap();
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&path, None, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    open(cx, "math.ipynb");
    // Each cell has so many formulas that can be read, and so many that can't.
    let counts = |app: &Workbench| book(app).map(notebook::Notebook::formula_counts);
    // The last one has them in its outputs.
    let wanted = [
        (6, 0),
        (2, 0),
        (16, 0),
        (2, 0),
        (0, 3),
        (4, 0),
        (3, 0),
        (4, 0),
    ];
    wait_for!(|app: &Workbench, _: &App| counts(app).is_some_and(|counts| counts == wanted));
    for part in 0..4 {
        view.update(cx, |app, cx| {
            let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
                panic!("The notebook is not in front");
            };
            book.scroll_page_to(part as f32 * 560.);
            cx.notify();
        });
        for _ in 0..4 {
            draw(cx, "");
        }
        draw(cx, &format!("formulas-{part}"));
    }

    // One output has a tab of its own.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.click_output(CELLS.len(), 1, cx);
            app.command(&Cmd(notebook::output_preview::OPEN), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let shown = app.output_preview();
        shown.is_some_and(|text| text.starts_with("markdown with formulas"))
    });
    draw(cx, "formulas-alone");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("close"), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == 1 && book(app).is_some());

    // Words beside the formulas can be found, also in the outputs.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("actions.find"), w, cx))
        .unwrap();
    draw(cx, "");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let book = book(app).unwrap();
            book.write_in_find_box("result", w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| {
        let found = book(app).unwrap().found(cx);
        found == "1 of 1: 7 Output(1) result"
    });
    for _ in 0..8 {
        draw(cx, "");
    }
    assert!(view.read_with(cx, |app, _| book(app).unwrap().shows_match()));
    draw(cx, "formulas-found");

    // The preview has the same ones, and those of the settings.
    open(cx, "math.md");
    let palette = |app: &Workbench, cx: &App| {
        app.palette_entries(cx)
            .any(|(command, _)| command.id == "markdown.showPreview")
    };
    wait_for!(palette);
    view.read_with(cx, |app, _| app.execute("markdown.showPreview"));
    let pane = |app: &Workbench| {
        let panes = app.tabs.iter().filter_map(Tab::pane);
        let mut panes = panes.filter(|pane| pane.view_type.as_deref() == Some("markdown.preview"));
        panes.next().map(|pane| pane.id.clone())
    };
    wait_for!(|app: &Workbench, _: &App| pane(app).is_some());
    let page = Page {
        view,
        id: view.read_with(cx, |app, _| pane(app).unwrap()),
    };
    page.until(cx, "document.querySelectorAll('.tex-error').length === 3 && document.querySelectorAll('math').length === 34").await;
    page.until(cx, "document.querySelector('#code-csp-warning') === null")
        .await;
    page.until(
        cx,
        "[...document.querySelectorAll('mfrac')].at(-1).textContent === '12'",
    )
    .await;
    page.until(
        cx,
        "document.querySelector('.tex-display math').getBoundingClientRect().height > 40",
    )
    .await;
    draw(cx, "formulas-preview");
    #[cfg(drawn_pages)]
    for part in 0..3 {
        page.until(cx, &format!("(scrollTo(0, {part} * 900), true)"))
            .await;
        page.picture(cx, &format!("formulas-page-{part}")).await;
    }
    println!(
        "Verified formulas in the cells and outputs of a notebook and in the preview of a Markdown file, with macros, mistakes, and dollars that are none."
    );
}
