import assert from 'node:assert/strict';
import test from 'node:test';
import MarkdownIt from 'markdown-it';
import { asMarkdown, readFormulas } from '../src/formulas/formulas.mjs';
import { formulas } from '../src/formulas/markdown.mjs';
import { render } from '../src/formulas/mathml.mjs';
import { read, TexError } from '../src/formulas/tex.mjs';

const parse = (text, options = {}) => read(text, options);
const wrong = (text, options) => {
  try {
    read(text, options ?? {});
  } catch (error) {
    assert.ok(error instanceof TexError, error.stack);
    return error.message;
  }
  assert.fail(text + ' can be read');
};
/** The markup without what is only for its look. */
const bare = (text, options) => render(text, options).replace(/^<span class="tex[^>]*><math[^>]*><semantics><mrow>|<\/mrow><annotation[^]*$/g, '')
  .replace(/ (?!mathvariant)[\w-]+="[^"]*"/g, '').replace(/<mspace><\/mspace>/g, '');
/** The letters of a tree, in their order. */
const letters = node => !node || typeof node !== 'object' ? '' : Array.isArray(node) ? node.map(letters).join('')
  : (typeof node.text === 'string' ? node.text : '') + Object.entries(node).filter(([key]) => key !== 'text').map(([, value]) => letters(value)).join('');

test('fractions, roots and scripts have the parts that MathML wants', () => {
  assert.equal(bare('\\frac{a}{2}'), '<mfrac><mi>a</mi><mn>2</mn></mfrac>');
  assert.equal(bare('\\frac12'), '<mfrac><mn>1</mn><mn>2</mn></mfrac>');
  assert.equal(bare('x^2'), '<msup><mi>x</mi><mn>2</mn></msup>');
  assert.equal(bare('x_i^2'), bare('x^2_i'));
  assert.equal(bare('x_i^2'), '<msubsup><mi>x</mi><mi>i</mi><mn>2</mn></msubsup>');
  assert.equal(bare('\\sqrt[3]{x}'), '<mroot><mi>x</mi><mn>3</mn></mroot>');
  assert.match(bare("f'"), /<msup><mi>f<\/mi><mpadded><mo>′<\/mo><\/mpadded><\/msup>/);
  assert.match(bare('{a \\over b+1}'), /<mfrac><mi>a<\/mi><mrow><mi>b<\/mi><mo>\+<\/mo><mn>1<\/mn><\/mrow><\/mfrac>/);
  // The limits of a sum are above and below it only in a line of its own.
  assert.match(bare('\\sum_a^b', { display: true }), /<munderover>/);
  assert.match(bare('\\sum_a^b'), /<msubsup>/);
  assert.match(bare('\\int_a^b', { display: true }), /<msubsup>/);
  assert.match(bare('\\int\\limits_a^b'), /<munderover>/);
});

test('the source is always there as text', () => {
  const page = render('a < b & "c"'.replace('&', '\\&'));
  assert.match(page, /<annotation encoding="application\/x-tex">a &lt; b \\&amp; &quot;c&quot;<\/annotation>/);
  assert.equal(page.includes('<b'), false);
  assert.equal(render('\\text{<script>}').includes('<script'), false);
  assert.equal(render('\\color{red;x}y').includes('red;x"'), false);
});

test('the room between signs depends on what they are', () => {
  const gaps = text => parse(text).items.map(item => Math.round((item.gap ?? 0) * 18));
  assert.deepEqual(gaps('a+b=c'), [0, 4, 4, 5, 5]);
  assert.deepEqual(gaps('-a'), [0, 0]);
  assert.deepEqual(gaps('a=-b'), [0, 5, 5, 0]);
  assert.deepEqual(gaps('f(a,b)'), [0, 0, 0, 0, 3, 0]);
  assert.deepEqual(gaps('2\\sin x'), [0, 3, 3]);
  // Small text has less of it.
  assert.deepEqual(parse('x^{a+b}').sup.items.map(item => item.gap ?? 0), [0, 0, 0]);
});

test('own names have parameters, stay in their group, and can be there for the next formulas', () => {
  assert.equal(letters(parse('\\newcommand{\\pair}[2]{#2,#1} \\pair{a}{b}')), 'b,a');
  assert.equal(letters(parse('\\newcommand{\\x}[2][q]{#1#2} \\x{a} \\x[r]{a}')), 'qara');
  assert.equal(letters(parse('\\def\\a#1{#1#1} \\a{b}')), 'bb');
  assert.match(wrong('{\\newcommand{\\a}{b}} \\a'), /Undefined control sequence: \\a/);
  const globals = new Map();
  parse('\\newcommand{\\R}{\\mathbb{R}}', { globals });
  assert.equal(letters(parse('\\R', { globals })), 'ℝ');
  assert.equal(letters(parse('\\half + \\two{c}', { macros: { '\\half': '\\frac{1}{2}', '\\two': '#1#1' } })), '12+cc');
  assert.match(wrong('\\newcommand{\\a}{\\a\\a} \\a'), /Too many expansions/);
  // Another run of a cell defines its names again.
  assert.equal(letters(parse('\\newcommand{\\a}{b} \\newcommand{\\a}{c} \\a')), 'c');
});

test('mistakes say what is wrong', () => {
  assert.match(wrong('\\nothing'), /Undefined control sequence: \\nothing/);
  assert.match(wrong('x^2^3'), /Double superscript/);
  assert.match(wrong('x_2_3'), /Double subscript/);
  assert.match(wrong('\\frac{1}'), /Expected group/);
  assert.match(wrong('{a'), /expected '}'/i);
  assert.match(wrong('a}'), /'}'/);
  assert.match(wrong('\\left( a'), /\\right/);
  assert.match(wrong('\\begin{matrix} a'), /\\end/);
  assert.match(wrong('\\begin{matrix} a \\end{pmatrix}'), /Mismatch/);
  assert.match(wrong('\\begin{nothing} a \\end{nothing}'), /No such environment/);
  assert.equal(render('\\frac{1}').startsWith('<span class="tex-error" title="ParseError: '), true);
  // What is nested too deeply is a mistake as well.
  assert.ok(wrong('{'.repeat(20_000) + 'a' + '}'.repeat(20_000)));
  assert.ok(render('\\sqrt{'.repeat(5000) + 'a' + '}'.repeat(5000)).includes('tex-error'));
});

test('tables have columns, lines and numbers', () => {
  let last = 0;
  const number = () => ++last;
  const table = parse('\\begin{array}{|c|cr|} \\hline 1 & 2 & 3 \\\\[1em] \\hdashline 4 & 5 & 6 \\end{array}');
  assert.deepEqual([table.align, table.bars, table.lines], ['ccr', [{ at: 0 }, { at: 1 }, { at: 3 }], [{ at: 0 }, { at: 1, dashed: true }]]);
  assert.deepEqual(table.rows.map(row => [row.cells.length, row.gap]), [[3, 1], [3, undefined]]);
  const align = parse('\\begin{align} a &= b \\\\ c &= d \\notag \\\\ e &= f \\tag{x} \\\\ g &= h \\end{align}', { display: true, number });
  assert.deepEqual(align.rows.map(row => letters(row.tag)), ['(1)', '', '(x)', '(2)']);
  // The sign of a column has room before it.
  assert.ok(align.rows[0].cells[1].items[1].gap > 0);
  assert.equal(parse('\\begin{align*} a &= b \\end{align*}', { display: true, number }).rows[0].tag, undefined);
  const cases = parse('\\begin{cases} a \\\\ b \\end{cases}');
  assert.deepEqual([cases.k, cases.left, cases.right], ['fence', '{', '']);
});

const markdown = (text, options) => {
  const page = formulas(new MarkdownIt(), options).render(text);
  // A formula stands as its source.
  return page.replace(/<span class="(tex|tex-display)">[^]*?<annotation[^>]*>([^]*?)<\/annotation>.*?<\/math>(<span class="tex-tag">.*?<\/span>)?<\/span>/g,
    (_, kind, source) => (kind === 'tex' ? '{' : '{{') + source + (kind === 'tex' ? '}' : '}}')).trim();
};

test('dollars stand around formulas as in VS Code', () => {
  assert.equal(markdown('Area $a^2$, and $$b$$ here.'), '<p>Area {a^2}, and {{b}} here.</p>');
  assert.equal(markdown('It costs $5 and $10.'), '<p>It costs $5 and $10.</p>');
  assert.equal(markdown('$20,000 and USD$30,000, but $x$'), '<p>$20,000 and USD$30,000, but {x}</p>');
  assert.equal(markdown('a \\$b$ c $`d_1`$ e$f$g `$h$`'), '<p>a $b$ c {d_1} e$f$g <code>$h$</code></p>');
  assert.equal(markdown('$$\na\n+ b\n$$'), '<p>{{a\n+ b}}</p>');
  assert.equal(markdown('$$ a\n$$\ntext'), '<p>{{a}}</p>\n<p>text</p>');
  assert.equal(markdown('```math\nx\n```\n\n```\n$x$\n```'), '<p>{{x}}</p>\n<pre><code>$x$\n</code></pre>');
  assert.equal(markdown('- one\n\n  $$c$$\n\n> $$\n> d\n> $$').match(/\{\{\w\}\}/g).join(), '{{c}},{{d}}');
  assert.equal(markdown('$$\n\n$$'), '<p>{{}}</p>');
});

test('all formulas of a document share their names and count on', () => {
  const page = formulas(new MarkdownIt(), { macros: () => ({ '\\two': '2' }) })
    .render('$\\newcommand{\\R}{x}$ $\\R\\two$\n\n$$\\begin{equation} a \\end{equation}$$\n\n$$\\begin{equation} b \\end{equation}$$');
  assert.ok(!page.includes('tex-error'), page);
  assert.deepEqual(page.match(/\(\d\)/g), ['(1)', '(2)']);
});

test('the window gets trees with only what it draws', () => {
  const globals = new Map();
  const [[first], [second], [none, problem]] = readFormulas([['\\newcommand{\\a}{b} x = 1', false], ['\\a', true], ['\\b\\c', true]], { globals });
  assert.deepEqual(JSON.parse(first), { k: 'row', items: [{ k: 'sign', text: '𝑥' }, { k: 'space', width: 5 / 18 }, { k: 'sign', text: '=' }, { k: 'space', width: 5 / 18 }, { k: 'sign', text: '1' }] });
  assert.equal(letters(JSON.parse(second)), '𝑏');
  assert.deepEqual([none, problem], [null, 'ParseError: Undefined control sequence: \\b']);
});

test('LaTeX of an output is Markdown, and one pair of large brackets is a formula', () => {
  for (const same of ['$x$', 'text $x$', '\\left( a \\right) and \\left( b \\right)', '\\left( $a$ \\right)', '\\leftarrow', 'x', '\\left( \\nothing \\right)', '\\left( a']) {
    assert.equal(asMarkdown(same), same);
  }
  assert.equal(asMarkdown(' \\left[ 1, \\ \\left( 2 \\right)\\right]\n'), '$\\left[ 1, \\ \\left( 2 \\right)\\right]$');
});
