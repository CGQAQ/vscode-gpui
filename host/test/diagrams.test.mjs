import assert from 'node:assert/strict';
import test from 'node:test';
import { draw, kindOf, Mistake } from '../src/diagrams/index.mjs';
import { drawDiagrams } from '../src/diagrams/notebook.mjs';
import { spread } from '../src/diagrams/spread.mjs';

/** One of each kind, and words that have to be in the drawing. */
const EXAMPLES = {
  flowchart: [`flowchart LR
  a[Write] -->|a text| b{Good?} & c((Round))
  b -- "yes & no" --> d[(Keep)]
  subgraph later [Some time]
    d -.-> e([End])
  end
  c ==> later
  classDef warm fill:#f96,color:#000
  class e warm`, 'Write', 'a text', 'Good?', 'Round', 'yes & no', 'Keep', 'Some time', 'End'],
  sequence: [`sequenceDiagram
  autonumber
  participant B as Baker
  actor G as Guest
  G->>+B: Bread?
  alt there is some
    B-->>-G: Here
  else sold out
    B-xG: No
  end
  Note over B,G: Both`, 'Baker', 'Guest', 'Bread?', 'Here', 'there is some', 'sold out', 'No', 'Both', '1', '2', '3'],
  class: [`classDiagram
  class Plant~T~ {
    +int height
    +grow(int days) bool
  }
  Plant "1" <|-- "many" Tree : is
  <<interface>> Plant
  note for Tree "tall"`, 'Plant<T>', '+int height', 'Tree', '1', 'many', 'is', 'tall', '«interface»'],
  state: [`stateDiagram-v2
  [*] --> Idle
  Idle --> Work : start
  state Work {
    One --> Two
  }
  state x <<choice>>
  Work --> x
  x --> [*]`, 'Idle', 'start', 'Work', 'One', 'Two'],
  er: [`erDiagram
  BOOK ||--o{ PAGE : has
  BOOK {
    string title PK "The name"
  }`, 'BOOK', 'PAGE', 'has', 'string', 'title', 'PK', 'The name'],
  requirement: [`requirementDiagram
  requirement fast {
    id: 7
    text: starts at once
    risk: low
  }
  element app {
    type: program
  }
  app - satisfies -> fast`, 'fast', 'app', '«satisfies»'],
  pie: ['pie showData title Fruit\n  "Pears" : 30\n  "Plums" : 10', 'Fruit', '75%', '25%'],
  gantt: [`gantt
  title Build
  dateFormat YYYY-MM-DD
  section House
  Walls :w, 2026-03-02, 4d
  Roof :crit, after w, 3d
  Party :milestone, 2026-03-12, 0d`, 'Build', 'House', 'Walls', 'Roof', 'Party'],
  journey: ['journey\n  title Day\n  section Morning\n    Tea: 5: Me, Cat\n    Bus: 1: Me', 'Day', 'Morning', 'Tea', 'Bus', 'Me', 'Cat'],
  timeline: ['timeline\n  title Years\n  section Old\n    1990 : One : Two\n    1995 : Three', 'Years', 'Old', '1990', 'One', 'Two', '1995', 'Three'],
  gitGraph: ['gitGraph\n  commit id: "first"\n  branch next\n  commit tag: "v1"\n  checkout main\n  merge next', 'first', 'next', 'main', 'v1'],
  mindmap: ['mindmap\n  root((Garden))\n    Trees\n      Pear\n    [Flowers]', 'Garden', 'Trees', 'Pear', 'Flowers'],
  quadrantChart: ['quadrantChart\n  x-axis Cheap --> Dear\n  y-axis Bad --> Good\n  quadrant-1 Think\n  Chair: [0.2, 0.8]', 'Cheap', 'Dear', 'Bad', 'Good', 'Think', 'Chair'],
  xychart: ['xychart-beta\n  title "Rain"\n  x-axis [May, June]\n  y-axis "mm" 0 --> 50\n  bar [10, 40]\n  line [20, 30]', 'Rain', 'May', 'June', 'mm', '50'],
  radar: ['radar-beta\n  axis a["Speed"], b["Weight"], c["Price"]\n  curve x["Car"]{1, 2, 3}\n  max 5', 'Speed', 'Weight', 'Price', 'Car'],
  sankey: ['sankey-beta\nCoal,Heat,10\n"Wood, dry",Heat,5\nHeat,House,15', 'Coal', 'Wood, dry', 'Heat', 'House'],
  treemap: ['treemap-beta\n"Disk"\n  "Films": 80\n  "Texts": 20', 'Disk', 'Films', 'Texts'],
  packet: ['packet-beta\n0-15: "From"\n16-31: "To"\n32-63: "Data"', 'From', 'To', 'Data', '0', '15', '63'],
  kanban: ['kanban\n  todo[To do]\n    a[Paint the door]@{ assigned: "Kim", ticket: 12, priority: "High" }\n  Done', 'To do', 'Paint the door', 'Kim', '12', 'Done'],
  block: ['block-beta\n  columns 2\n  a["First"] b["Second"]\n  c["Wide"]:2\n  a -- "to" --> b', 'First', 'Second', 'Wide', 'to'],
  c4: ['C4Context\n  title Bank\n  Person(kim, "Customer", "Has money")\n  System_Boundary(b, "Inside") {\n    System(web, "Web Bank")\n  }\n  Rel(kim, web, "Uses", "HTTPS")', 'Bank', 'Customer', 'Has money', 'Inside', 'Web Bank', 'Uses', '[HTTPS]'],
  architecture: ['architecture-beta\n  group api(cloud)[Cloud]\n  service db(database)[Store] in api\n  service web(server)[Server] in api\n  web:R --> L:db', 'Cloud', 'Store', 'Server'],
};

const plain = text => text.replace(/&(lt|gt|quot|amp);/g, (_, name) => ({ lt: '<', gt: '>', quot: '"', amp: '&' })[name]);
/** The texts of a drawing. Lines of one text are joined. */
const texts = svg => [...svg.matchAll(/<text[^>]*>(.*?)<\/text>/gs)].map(([, inside]) =>
  plain([...inside.matchAll(/<tspan([^>]*)>([^<]*)/g)].map(([, look, part], ix) => (ix && /\by="/.test(look) ? ' ' : '') + part).join('')).trim());
const attributes = tag => Object.fromEntries([...tag.matchAll(/([\w-]+)="([^"]*)"/g)].map(([, name, value]) => [name, value]));
/** All shapes and texts with their places in the whole picture. */
const pieces = svg => {
  const places = [[0, 0]], found = [];
  for (const [tag, text, end, name, rest, single] of svg.matchAll(/(<text[^>]*>.*?<\/text>)|<(\/?)([\w-]+)([^>]*?)(\/?)>/gs)) {
    const [x, y] = places.at(-1);
    if (text) {
      const own = attributes(/<tspan[^>]*>/.exec(text)[0]);
      found.push({ text: texts(text)[0], x: x + Number(own.x), y: y + Number(own.y) });
    } else if (end) places.pop();
    else {
      const own = attributes(rest), [, dx = 0, dy = 0] = /translate\(([^,]*),([^)]*)\)/.exec(own.transform) ?? [];
      if (!single) places.push([x + Number(dx), y + Number(dy)]);
      if (own.d?.endsWith('Z') || name === 'rect') {
        const [left, top, right, bottom] = name === 'rect' ? [own.x, own.y, Number(own.x) + Number(own.width), Number(own.y) + Number(own.height)] : /^M(\S+),(\S+)H(\S+)V([^H]+)H/.exec(own.d)?.slice(1) ?? [];
        if (bottom !== undefined) found.push({ left: x + Number(left), top: y + Number(top), right: x + Number(right), bottom: y + Number(bottom) });
      }
    }
    assert.ok(places.length, tag);
  }
  assert.equal(places.length, 1);
  return found;
};
const place = (svg, words) => {
  const found = pieces(svg).find(({ text }) => text === words);
  assert.ok(found, `${words} is not there: ${texts(svg)}`);
  return found;
};
const wrong = text => {
  try {
    draw(text);
  } catch (error) {
    assert.ok(error instanceof Mistake, error.stack);
    return error.message;
  }
  assert.fail(text + ' can be drawn');
};

for (const [kind, [text, ...words]] of Object.entries(EXAMPLES)) {
  test(`${kind} is drawn with all of its words`, () => {
    assert.equal(kindOf(text), kind);
    const { svg, width, height, name } = draw(text), shown = texts(svg);
    for (const word of words) assert.ok(shown.some(text => text === word || text.includes(word)), `${word}: ${JSON.stringify(shown)}`);
    assert.ok(width > 40 && height > 40 && name, `${width} × ${height}`);
    assert.doesNotMatch(svg, /NaN|undefined|Infinity|\[object/);
  });
}

test('a flowchart goes in its direction, and groups are around their nodes', () => {
  const at = (direction, words) => place(draw(`flowchart ${direction}\nA[One] --> B[Two]`).svg, words);
  assert.ok(at('LR', 'One').x < at('LR', 'Two').x && at('RL', 'One').x > at('RL', 'Two').x);
  assert.ok(at('TD', 'One').y < at('TD', 'Two').y && at('BT', 'One').y > at('BT', 'Two').y);
  const { svg } = draw('flowchart TD\nx --> A\nsubgraph g [Group]\nA --> B\nend\nB --> y');
  const size = ({ left, top, right, bottom }) => (right - left) * (bottom - top);
  const [group] = pieces(svg).filter(({ left }) => left !== undefined).sort((a, b) => size(b) - size(a));
  const inside = words => { const { x, y } = place(svg, words); return x > group.left && x < group.right && y > group.top && y < group.bottom; };
  assert.deepEqual(['x', 'A', 'B', 'y', 'Group'].map(inside), [false, true, true, false, true]);
});

test('nodes never cover each other', () => {
  let seed = 11;
  const random = most => (seed = seed * 48271 % 2147483647) % most;
  for (let round = 0; round < 40; round++) {
    const count = 3 + random(14);
    const lines = Array.from({ length: count + random(12) }, () => `n${random(count)} --> n${random(count)}`);
    const { svg } = draw(`flowchart ${['LR', 'TD'][round % 2]}\n${lines.join('\n')}`);
    const boxes = pieces(svg).filter(({ left }) => left !== undefined);
    assert.equal(boxes.length, new Set(lines.join(' ').match(/n\d+/g)).size);
    boxes.forEach((box, ix) => boxes.slice(ix + 1).forEach(other => {
      const apart = box.right <= other.left || other.right <= box.left || box.bottom <= other.top || other.bottom <= box.top;
      assert.ok(apart, lines.join('\n'));
    }));
  }
});

test('a mistake names its line', () => {
  assert.equal(wrong(''), 'The diagram is empty.');
  assert.equal(wrong('zenuml\nA->B'), 'Line 1: "zenuml" is no kind of diagram that can be drawn here.');
  assert.equal(wrong('flowchart LR\n  A -->\n'), 'Line 2: A node is missing at the end.');
  assert.match(wrong('---\ntitle: T\n---\n%% note\nsequenceDiagram\n  A->>B: x\n  what is this'), /^Line 7: /);
  assert.match(wrong('flowchart LR\n A[one'), /^Line 2: The bracket of /);
  assert.match(wrong('radar-beta\n axis a, b, c\n curve x{1, 2, q}'), /^Line 3: All values have to be numbers\.$/);
  const links = count => 'flowchart LR\n' + Array.from({ length: count }, (_, ix) => `a${ix % 9} --> b${ix % 7}`).join('\n');
  assert.ok(draw(links(500)));
  assert.match(wrong(links(501)), /^Line 502: A flowchart can have 500 links/);
  assert.match(wrong('flowchart LR\n' + Array.from({ length: 9000 }, (_, ix) => `subgraph g${ix}\n`).join('') + 'b\n' + 'end\n'.repeat(9000)), /too large|too deeply/);
});

test('titles, comments and themes are read, and colors of the page count otherwise', () => {
  const body = 'flowchart LR\n  A --> B %% no comment here\n';
  const titled = draw(`---\ntitle: The "title"\nconfig:\n  theme: forest\n---\n%% a comment\n${body.replace(' %% no comment here', '')}`);
  assert.equal(titled.name, 'The "title"');
  assert.ok(texts(titled.svg).includes('The "title"') && !titled.svg.includes('a comment'));
  const colors = { theme: 'base', themeVariables: { primaryColor: '#123456', background: '#000000', darkMode: true } };
  const fill = /fill="#123456"/;
  assert.match(draw('flowchart LR\nA', colors).svg, fill);
  assert.doesNotMatch(draw('---\nconfig:\n  theme: forest\n---\nflowchart LR\nA', colors).svg, fill);
  assert.match(draw('%%{init: {"themeVariables": {"primaryColor": "#654321"}}}%%\nflowchart LR\nA', colors).svg, /fill="#654321"/);
});

test('nothing in a text gets into the picture as markup', () => {
  const evil = '<img src=x onerror=alert(1)></text><script>alert(1)</script>"\' onload="x';
  const allowed = new Set(['svg', 'title', 'g', 'path', 'rect', 'circle', 'ellipse', 'polygon', 'line', 'text', 'tspan', 'defs', 'marker', 'pattern', 'clipPath', 'linearGradient', 'stop']);
  const check = svg => {
    for (const [tag, name] of svg.matchAll(/<\/?([\w:-]+)[^>]*>/g)) {
      assert.ok(allowed.has(name), tag);
      for (const attribute of Object.keys(attributes(tag))) assert.doesNotMatch(attribute, /^on|href|^src$|^style$/, tag);
    }
    // Every quote and bracket of the text is written as a name.
    assert.doesNotMatch(svg.replace(/<[^<>]*>/g, ''), /[<>]/);
  };
  let drawn = 0;
  for (const [text, ...words] of Object.values(EXAMPLES)) {
    check(draw(text).svg);
    for (const word of words) {
      for (const part of [evil, evil.replaceAll('"', ''), '" onload=x a="', '<b>x</b><i onclick=1>']) {
        try {
          check(draw(text.replace(word, () => part)).svg);
          drawn++;
        } catch (error) {
          assert.ok(error instanceof Mistake, error.stack);
        }
      }
    }
  }
  assert.ok(drawn > 200, `${drawn}`);
  check(draw(`flowchart LR\nA:::x\nclassDef x fill:url(javascript:1),stroke:"><script>,color:red;onload=1\nstyle A fill:"onload="1`).svg);
  check(draw(`%%{init: {"themeVariables": {"primaryColor": "\\"><script>", "fontSize": "\\"><script>"}, "fontFamily": "\\"><script>"}}%%\nflowchart LR\nA`, { family: '"><script>', id: '"><script>' }).svg);
});

test('damaged texts are mistakes or other drawings', () => {
  let seed = 5;
  const random = most => (seed = seed * 48271 % 2147483647) % most;
  const signs = '[](){}<>-:;,|"\'%&#=.~*/\\ \n0a';
  const check = text => {
    try {
      assert.doesNotMatch(draw(text).svg, /NaN|undefined|Infinity|\[object/, text);
    } catch (error) {
      assert.ok(error instanceof Mistake, `${error.stack}\n${text}`);
    }
  };
  for (const [text] of Object.values(EXAMPLES)) {
    for (let at = 1; at < text.length; at++) check(text.slice(0, at));
    for (let round = 0; round < 120; round++) {
      const at = random(text.length);
      check(text.slice(0, at) + signs[random(signs.length)] + text.slice(at + random(3)));
    }
  }
});

test('things move as little as possible to be apart', () => {
  assert.deepEqual(spread([0, 0], [1, 1], [{ before: 0, after: 1, gap: 10 }]), [-5, 5]);
  assert.deepEqual(spread([0, 0], [3, 1], [{ before: 0, after: 1, gap: 8 }]), [-2, 6]);
  assert.deepEqual(spread([0, 20], [1, 1], [{ before: 0, after: 1, gap: 10 }]), [0, 20]);
  let seed = 7;
  const random = () => (seed = seed * 16807 % 2147483647) / 2147483647;
  for (let round = 0; round < 60; round++) {
    const count = 2 + Math.floor(random() * 10);
    const wishes = Array.from({ length: count }, () => random() * 100), weights = wishes.map(() => 0.5 + random() * 3);
    const pairs = Array.from({ length: count * 2 }, () => [Math.floor(random() * count), Math.floor(random() * count), random() * 30]);
    const rules = pairs.filter(([before, after]) => before < after).map(([before, after, gap]) => ({ before, after, gap }));
    const found = spread(wishes, weights, rules);
    for (const { before, after, gap } of rules) assert.ok(found[after] - found[before] - gap > -1e-4);
    // Hildreth's method is slow, but simple enough to be right.
    const forces = rules.map(() => 0), slow = [...wishes];
    for (let step = 0; step < 4000; step++) {
      rules.forEach(({ before, after, gap }, ix) => {
        const move = Math.max(-forces[ix], (gap - slow[after] + slow[before]) / (1 / weights[before] + 1 / weights[after]));
        forces[ix] += move;
        slow[after] += move / weights[after];
        slow[before] -= move / weights[before];
      });
    }
    const cost = places => places.reduce((sum, place, ix) => sum + weights[ix] * (place - wishes[ix]) ** 2, 0);
    assert.ok(Math.abs(cost(found) - cost(slow)) < 1e-2, `${cost(found)} ${cost(slow)}`);
  }
});

test('the window gets pictures in its colors, or the reasons why there are none', () => {
  const look = {
    colors: { 'editor.background': '#101010', 'editorWidget.background': '#202122', 'editor.foreground': '#eeeeee' }, dark: true, size: 14, family: '.SystemUIFont', settings: {},
  };
  const [good, bad] = drawDiagrams(['flowchart LR\nA --> B', 'nothing'], look);
  assert.match(good.svg, /fill="#202122"/);
  assert.doesNotMatch(good.svg, /SystemUIFont/);
  assert.equal(good.name, 'flowchart');
  assert.deepEqual([good.width, good.height], ['width', 'height'].map(name => Number(attributes(good.svg)[name])).map((value, ix) => Math.abs(value - [good.width, good.height][ix]) < 0.01 ? [good.width, good.height][ix] : value));
  assert.deepEqual(bad, { problem: 'Line 1: "nothing" is no kind of diagram that can be drawn here.' });
  const set = settings => drawDiagrams(['flowchart LR\nA --> B'], { ...look, settings })[0];
  assert.doesNotMatch(set({ 'markdown-mermaid.darkModeTheme': 'forest' }).svg, /#202122/);
  assert.match(set({ 'markdown-mermaid.lightModeTheme': 'forest' }).svg, /#202122/);
  assert.match(set({ 'markdown-mermaid.maxTextSize': 5 }).problem, /longer than 5 characters/);
});
