# HTML, CSS and Emmet

This help is part of the editor. It works in folders that you don't trust, too, and in new files as soon as they have a language. It reads the text as it is in the editor, doesn't load anything from the web and doesn't run code of a page.

## HTML

Type `<` and a few letters, and press Ctrl+Space for the names of tags. `>` adds the closing tag, and `=` after an attribute adds quotes. In the path of `src` or `href`, Ctrl+Space offers files and folders.

- Hover over a tag or an attribute to read about it.
- **Go to Definition** goes from a tag to its partner, and from `#id` to the element.
- **Rename Symbol** changes both tags. With `editor.linkedEditing` they change [while you type](line-commands.md#names-that-change-together).
- **Go to Symbol in Editor** lists the elements, with the selectors and functions inside of them.
- **Format Document** and **Format Selection** also format the styles and scripts of the page. Scripts follow the settings under `javascript.format`.

Styles in `<style>` and `style` have the same help as a CSS file. Scripts in `<script>` and in attributes such as `onclick` have suggestions, parameters, hovers and definitions of JavaScript. The names of jQuery are known.

| Setting | What it does |
| --- | --- |
| `html.autoClosingTags`, `html.autoCreateQuotes` | `false` adds no closing tag or no quotes |
| `html.completion.attributeDefaultValue` | Which quotes a completed attribute gets |
| `html.format.contentUnformatted` | Tags whose content stays as it is. `pre,code,textarea,style` leaves styles alone |
| `html.format.unformatted` | Tags that stay as they are. `wbr,script` leaves scripts alone |
| `html.validate.styles`, `html.validate.scripts` | `false` shows no problems of styles or scripts |
| `codeGPUI.html.enabled` | `false` turns off all of this. Open the folder again |

## CSS, SCSS and Less

Press Ctrl+Space in a rule for properties, and after the colon for values. Hovers explain a property. **Quick Fix** corrects a wrong name. Small boxes show [colors](colors.md).

**Go to Definition**, **Find All References** and **Rename Symbol** work for custom properties of CSS and variables of SCSS and Less, in the same file. The editor doesn't read the files that a stylesheet imports, so it doesn't know their names. The paths in `@import`, `@use`, `@forward` and `url()` are [links](links.md), and Ctrl+Space in a path offers files and folders.

| Setting | What it does |
| --- | --- |
| `css.lint.unknownProperties` and others under `css.lint`, `scss.lint`, `less.lint` | `error`, `warning` or `ignore` for each kind of mistake |
| `css.format.braceStyle`, `scss.format.braceStyle`, `less.format.braceStyle` | `expand` puts opening braces on their own lines |
| `codeGPUI.css.enabled` | `false` turns off the help for all three languages. Open the folder again |

## Emmet

An abbreviation becomes a whole piece of HTML or CSS. Type `ul>li.item$*2` in an HTML file, press Ctrl+Space and take the suggestion. In a CSS rule, `m10` becomes `margin: 10px;`. Tab goes through the fields.

**Show Emmet Commands** in the Command Palette lists more, such as **Wrap with Abbreviation**, **Remove Tag** and **Go to Matching Pair**.

| Setting | What it does |
| --- | --- |
| `emmet.triggerExpansionOnTab` | `true` expands an abbreviation with Tab. Suggestions and fields of a snippet go first |
| `emmet.includeLanguages` | Uses Emmet in more languages, for example `{ "vue-html": "html" }` |
| `emmet.excludeLanguages` | Languages without Emmet |
| `codeGPUI.emmet.enabled` | `false` turns it off. Open the folder again |
