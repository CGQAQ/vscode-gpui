// The names that TeX has for signs, in the groups that decide about the room
// around them.
const table = text => {
  const words = text.trim().split(/\s+/), found = new Map();
  for (let i = 0; i < words.length; i += 2) for (const name of words[i].split('/')) found.set(name, words[i + 1]);
  return found;
};

/** Letters that lean like a variable. */
const LETTERS = table(`
  alpha α beta β gamma γ delta δ epsilon ϵ varepsilon ε zeta ζ eta η theta θ vartheta ϑ iota ι kappa κ varkappa ϰ
  lambda λ mu μ nu ν xi ξ omicron ο pi π varpi ϖ rho ρ varrho ϱ sigma σ varsigma ς tau τ upsilon υ phi ϕ varphi φ
  chi χ psi ψ omega ω varGamma Γ varDelta Δ varTheta Θ varLambda Λ varXi Ξ varPi Π varSigma Σ varUpsilon Υ varPhi Φ
  varPsi Ψ varOmega Ω partial ∂ ell ℓ imath ı jmath ȷ hbar ℏ hslash ℏ`);

/** Signs without room around them. */
const SIGNS = table(`
  Gamma Γ Delta Δ Theta Θ Lambda Λ Xi Ξ Pi Π Sigma Σ Upsilon Υ Phi Φ Psi Ψ Omega Ω digamma ϝ
  infty/infin ∞ nabla ∇ forall ∀ exists/exist ∃ nexists ∄ emptyset/empty ∅ varnothing ∅ Re/real ℜ Im/image ℑ wp/weierp ℘
  aleph/alefsym/alef ℵ beth ℶ gimel ℷ daleth ℸ prime ′ backprime ‵ angle/ang ∠ measuredangle ∡ sphericalangle ∢ top ⊤ bot ⊥
  neg/lnot ¬ flat ♭ natural ♮ sharp ♯ clubsuit/clubs ♣ diamondsuit/diamonds ♢ heartsuit/hearts ♡ spadesuit/spades ♠
  triangle △ triangledown ▽ blacktriangle ▲ blacktriangledown ▼ square/Box □ blacksquare ■ lozenge ◊ blacklozenge ⧫
  Diamond ◊ bigstar ★ complement ∁ eth ð mho ℧ Finv Ⅎ Game ⅁ surd √ checkmark ✓ maltese ✠ circledR ® circledS Ⓢ yen ¥
  pounds/mathsterling £ dag † ddag ‡ S/sect § P ¶ copyright © degree ° diagup ╱ diagdown ╲ vdots ⋮ Bbbk 𝕜
  N/natnums ℕ R/reals/Reals ℝ Z ℤ cnums/Complex ℂ aa å AA Å ae æ AE Æ oe œ OE Œ o ø O Ø ss ß i ı j ȷ
  % % # # & & $ $ _ _ textquotesingle ' textasciitilde ~ textasciicircum ^ textbackslash \\ textunderscore _
  textdollar $ textless < textgreater > textbar | textbraceleft { textbraceright } textdegree ° textellipsis …
  textemdash — textendash – textquoteleft ‘ textquoteright ’ textquotedblleft “ textquotedblright ” textregistered ®
  textsterling £ minuso ⊖`);

/** Signs for things in a row, which have a little room on the right. */
const INNER = table('ldots/dots/dotsc/dotso/mathellipsis … cdots/dotsb/dotsm/dotsi ⋯ ddots ⋱');

const OPERATORS = table(`
  pm/plusmn ± mp ∓ times × div ÷ cdot/sdot/centerdot ⋅ cdotp · ast ∗ star ⋆ circ ∘ bullet/bull ∙ cap ∩ cup ∪ uplus ⊎
  sqcap ⊓ sqcup ⊔ vee/lor/or ∨ wedge/land/and ∧ setminus ∖ smallsetminus ∖ wr ≀ amalg ⨿ diamond ⋄ bigtriangleup △
  bigtriangledown ▽ triangleleft ◃ triangleright ▹ lhd ⊲ rhd ⊳ unlhd ⊴ unrhd ⊵ oplus ⊕ ominus ⊖ otimes ⊗ oslash ⊘ odot ⊙
  bigcirc ◯ dagger † ddagger/Dagger ‡ ltimes ⋉ rtimes ⋊ leftthreetimes ⋋ rightthreetimes ⋌ divideontimes ⋇ dotplus ∔
  Cap/doublecap ⋒ Cup/doublecup ⋓ barwedge ⊼ veebar ⊻ doublebarwedge ⩞ boxplus ⊞ boxminus ⊟ boxtimes ⊠ boxdot ⊡
  circledast ⊛ circledcirc ⊚ circleddash ⊝ intercal ⊺ curlyvee ⋎ curlywedge ⋏ And &`);

const RELATIONS = table(`
  leq/le ≤ geq/ge ≥ neq/ne ≠ equiv ≡ sim ∼ simeq ≃ approx ≈ approxeq ≊ thickapprox ≈ thicksim ∼ cong ≅ propto/varpropto ∝
  ll ≪ gg ≫ lll/llless ⋘ ggg/gggtr ⋙ prec ≺ succ ≻ preceq ⪯ succeq ⪰ preccurlyeq ≼ succcurlyeq ≽ precsim ≾ succsim ≿
  precapprox ⪷ succapprox ⪸ subset/sub ⊂ supset ⊃ subseteq/sube ⊆ supseteq/supe ⊇ subseteqq ⫅ supseteqq ⫆ subsetneq ⊊
  supsetneq ⊋ subsetneqq ⫋ supsetneqq ⫌ Subset ⋐ Supset ⋑ sqsubset ⊏ sqsupset ⊐ sqsubseteq ⊑ sqsupseteq ⊒ in/isin ∈
  ni/owns ∋ notin ∉ notni ∌ mid ∣ nmid ∤ shortmid ∣ parallel ∥ nparallel ∦ shortparallel ∥ perp ⟂ vdash ⊢ dashv ⊣
  vDash/models ⊨ Vdash ⊩ Vvdash ⊪ nvdash ⊬ nvDash ⊭ nVdash ⊮ nVDash ⊯ asymp ≍ doteq ≐ doteqdot/Doteq ≑ risingdotseq ≓
  fallingdotseq ≒ triangleq ≜ circeq ≗ eqcirc ≖ bumpeq ≏ Bumpeq ≎ backsim ∽ backsimeq ⋍ leqq ≦ geqq ≧ leqslant ⩽
  geqslant ⩾ eqslantless ⪕ eqslantgtr ⪖ lesssim ≲ gtrsim ≳ lessapprox ⪅ gtrapprox ⪆ lessgtr ≶ gtrless ≷ lesseqgtr ⋚
  gtreqless ⋛ lesseqqgtr ⪋ gtreqqless ⪌ lessdot ⋖ gtrdot ⋗ nless ≮ ngtr ≯ nleq ≰ ngeq ≱ lneq ⪇ gneq ⪈ lneqq ≨ gneqq ≩
  lnsim ⋦ gnsim ⋧ lnapprox ⪉ gnapprox ⪊ nsim ≁ ncong ≇ nprec ⊀ nsucc ⊁ npreceq ⋠ nsucceq ⋡ precneqq ⪵ succneqq ⪶
  precnsim ⋨ succnsim ⋩ curlyeqprec ⋞ curlyeqsucc ⋟ nsubseteq ⊈ nsupseteq ⊉ trianglelefteq ⊴ trianglerighteq ⊵
  ntriangleleft ⋪ ntriangleright ⋫ ntrianglelefteq ⋬ ntrianglerighteq ⋭ vartriangleleft ⊲ vartriangleright ⊳
  blacktriangleleft ◀ blacktriangleright ▶ between ≬ pitchfork ⋔ bowtie/Join ⋈ smile/smallsmile ⌣ frown/smallfrown ⌢
  therefore ∴ because ∵ vartriangle △ multimap ⊸ origof ⊶ imageof ⊷ varsubsetneq ⊊ varsupsetneq ⊋
  coloneqq/colonequals/coloneq ≔ eqqcolon/equalscolon ≕ Coloneqq ⩴ dblcolon ∷ ratio/vcentcolon ∶
  leftarrow/gets/larr ← rightarrow/to/rarr → leftrightarrow/lrarr/harr ↔ Leftarrow/lArr/Larr ⇐ Rightarrow/rArr/Rarr ⇒
  Leftrightarrow/Harr/hArr/Lrarr/lrArr ⇔ longleftarrow ⟵ longrightarrow ⟶ longleftrightarrow ⟷ Longleftarrow/impliedby ⟸
  Longrightarrow/implies ⟹ Longleftrightarrow/iff ⟺ mapsto ↦ longmapsto ⟼ hookleftarrow ↩ hookrightarrow ↪
  uparrow/uarr ↑ downarrow/darr ↓ updownarrow ↕ Uparrow/uArr/Uarr ⇑ Downarrow/dArr/Darr ⇓ Updownarrow ⇕ nearrow ↗ searrow ↘
  swarrow ↙ nwarrow ↖ leftharpoonup ↼ leftharpoondown ↽ rightharpoonup ⇀ rightharpoondown ⇁ rightleftharpoons ⇌
  leftrightharpoons ⇋ leadsto/rightsquigarrow ⇝ leftleftarrows ⇇ rightrightarrows ⇉ upuparrows ⇈ downdownarrows ⇊
  leftrightarrows ⇆ rightleftarrows ⇄ twoheadleftarrow ↞ twoheadrightarrow ↠ leftarrowtail ↢ rightarrowtail ↣
  looparrowleft ↫ looparrowright ↬ curvearrowleft ↶ curvearrowright ↷ circlearrowleft ↺ circlearrowright ↻ Lsh ↰ Rsh ↱
  nleftarrow ↚ nrightarrow ↛ nLeftarrow ⇍ nRightarrow ⇏ nleftrightarrow ↮ nLeftrightarrow ⇎ dashleftarrow ⇠
  dashrightarrow ⇢ upharpoonleft ↿ upharpoonright/restriction ↾ downharpoonleft ⇃ downharpoonright ⇂ Lleftarrow ⇚
  Rrightarrow ⇛ leftrightsquigarrow ↭`);

/** Large signs. In a line of their own they have their limits above and below. */
const LARGE = table(`
  sum ∑ prod ∏ coprod ∐ bigcap ⋂ bigcup ⋃ bigvee ⋁ bigwedge ⋀ bigoplus ⨁ bigotimes ⨂ bigodot ⨀ biguplus ⨄ bigsqcup ⨆`);
const INTEGRALS = table('int ∫ iint ∬ iiint ∭ oint ∮ oiint ∯ oiiint ∰ smallint ∫');

const NAMES = new Set('arccos arcsin arctan arg cos cosh cot coth csc deg dim exp hom ker lg ln log sec sin sinh tan tanh sh ch th tg ctg cotg cosec arctg arcctg cth'.split(' '));
const LIMITS = new Map([...'det gcd inf lim max min Pr sup'.split(' ').map(name => [name, name]),
  ['liminf', 'lim inf'], ['limsup', 'lim sup'], ['injlim', 'inj lim'], ['projlim', 'proj lim'], ['argmax', 'arg max'], ['argmin', 'arg min'], ['plim', 'plim']]);

const OPEN = table('{/lbrace { [/lbrack [ langle/lang ⟨ lfloor ⌊ lceil ⌈ lvert | lVert ‖ lgroup ⟮ lmoustache/lmoust ⎰ ulcorner ⌜ llcorner ⌞ llbracket ⟦ lBrace ⦃ lparen (');
const CLOSE = table('}/rbrace } ]/rbrack ] rangle/rang ⟩ rfloor ⌋ rceil ⌉ rvert | rVert ‖ rgroup ⟯ rmoustache/rmoust ⎱ urcorner ⌝ lrcorner ⌟ rrbracket ⟧ rBrace ⦄ rparen )');
/** Fences without a side. */
const BARS = table('vert | |/Vert ‖ backslash \\');

/** Every sign by its name: `[text, class]`. A letter has the class `var`. */
export const SYMBOLS = new Map();
const add = (names, kind) => { for (const [name, text] of names) SYMBOLS.set(name, [text, kind]); };
add(SIGNS, 'ord');
add(LETTERS, 'var');
add(INNER, 'inner');
add(OPERATORS, 'bin');
add(RELATIONS, 'rel');
add(LARGE, 'op');
add(INTEGRALS, 'int');
add(OPEN, 'open');
add(CLOSE, 'close');
add(BARS, 'ord');
SYMBOLS.set('colon', [':', 'punct']);
SYMBOLS.set('ldotp', ['.', 'punct']);

/** Functions that have a name instead of a sign. */
export const functionOf = name => NAMES.has(name) ? { text: name, limits: false } : LIMITS.has(name) ? { text: LIMITS.get(name), limits: true } : undefined;

/** Signs that the keyboard has. */
export const PLAIN = new Map([
  ...'+*'.split('').map((sign, i) => [sign, ['+∗'[i], 'bin']]), ['-', ['−', 'bin']],
  ...'=<>:'.split('').map(sign => [sign, [sign, 'rel']]), ...',;'.split('').map(sign => [sign, [sign, 'punct']]),
  ...'(['.split('').map(sign => [sign, [sign, 'open']]), ...')]!?'.split('').map(sign => [sign, [sign, sign === '!' || sign === '?' ? 'ord' : 'close']]),
  ['|', ['|', 'ord']], ['/', ['/', 'ord']], ['.', ['.', 'ord']], ['@', ['@', 'ord']], ['"', ['”', 'ord']], ['`', ['‘', 'ord']],
]);

/** What can stand behind \left, \right and \big. The dot is nothing. */
export function fence(token) {
  if (token === '.') return '';
  if (token === '<' || token === '>') return token === '<' ? '⟨' : '⟩';
  if (/^[()[\]|/]$/.test(token)) return token;
  const name = token.startsWith('\\') ? token.slice(1) : undefined;
  for (const names of [OPEN, CLOSE, BARS]) if (names.has(name)) return names.get(name);
  return /^(up|down|updown|Up|Down|Updown)arrow$/.test(name) ? RELATIONS.get(name) : undefined;
}

/** Marks above a letter, `[sign, whether it grows]`. */
export const ACCENTS = new Map(Object.entries({
  hat: ['^', false], widehat: ['^', true], check: ['ˇ', false], widecheck: ['ˇ', true], tilde: ['~', false], widetilde: ['~', true],
  bar: ['¯', false], breve: ['˘', false], acute: ['´', false], grave: ['`', false], dot: ['˙', false], ddot: ['¨', false],
  dddot: ['⃛', false], ddddot: ['⃜', false], vec: ['→', false], mathring: ['˚', false], overline: ['¯', true],
  overbrace: ['⏞', true], overbracket: ['⎴', true], overrightarrow: ['→', true], overleftarrow: ['←', true], overleftrightarrow: ['↔', true],
  Overrightarrow: ['⇒', true], overgroup: ['⏠', true], overleftharpoon: ['↼', true], overrightharpoon: ['⇀', true],
}));
export const BELOW = new Map(Object.entries({
  underline: ['_', true], underbrace: ['⏟', true], underbracket: ['⎵', true], underrightarrow: ['→', true], underleftarrow: ['←', true],
  underleftrightarrow: ['↔', true], undergroup: ['⏡', true], utilde: ['~', true],
}));

/** Arrows that are as long as what stands on them. */
export const ARROWS = new Map(Object.entries({
  xrightarrow: '→', xleftarrow: '←', xleftrightarrow: '↔', xRightarrow: '⇒', xLeftarrow: '⇐', xLeftrightarrow: '⇔', xmapsto: '↦',
  xhookrightarrow: '↪', xhookleftarrow: '↩', xlongequal: '=', xtwoheadrightarrow: '↠', xtwoheadleftarrow: '↞', xrightharpoonup: '⇀',
  xrightharpoondown: '⇁', xleftharpoonup: '↼', xleftharpoondown: '↽', xrightleftharpoons: '⇌', xleftrightharpoons: '⇋', xtofrom: '⇄',
}));

/** Room in ems. */
export const SPACES = new Map(Object.entries({
  ',': 3 / 18, thinspace: 3 / 18, ':': 4 / 18, '>': 4 / 18, medspace: 4 / 18, ';': 5 / 18, thickspace: 5 / 18, '!': -3 / 18,
  negthinspace: -3 / 18, negmedspace: -4 / 18, negthickspace: -5 / 18, ' ': 0.25, '\n': 0.25, space: 0.25, nobreakspace: 0.25,
  enspace: 0.5, enskip: 0.5, quad: 1, qquad: 2,
}));

// The letters of other alphabets. Some of them were there before the rest.
const HOLES = new Map(Object.entries({
  'it h': 'ℎ', 'cal B': 'ℬ', 'cal E': 'ℰ', 'cal F': 'ℱ', 'cal H': 'ℋ', 'cal I': 'ℐ', 'cal L': 'ℒ', 'cal M': 'ℳ', 'cal R': 'ℛ',
  'cal e': 'ℯ', 'cal g': 'ℊ', 'cal o': 'ℴ', 'frak C': 'ℭ', 'frak H': 'ℌ', 'frak I': 'ℑ', 'frak R': 'ℜ', 'frak Z': 'ℨ',
  'bb C': 'ℂ', 'bb H': 'ℍ', 'bb N': 'ℕ', 'bb P': 'ℙ', 'bb Q': 'ℚ', 'bb R': 'ℝ', 'bb Z': 'ℤ',
}));
const STARTS = {
  bf: [0x1D400, 0x1D7CE, 0x1D6A8], it: [0x1D434, 0, 0x1D6E2], bi: [0x1D468, 0x1D7CE, 0x1D71C], cal: [0x1D49C, 0, 0], frak: [0x1D504, 0, 0],
  bb: [0x1D538, 0x1D7D8, 0], sf: [0x1D5A0, 0x1D7E2, 0], tt: [0x1D670, 0x1D7F6, 0],
};
const GREEK = 'ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ∇αβγδεζηθικλμνξοπρςστυφχψω∂ϵϑϰϕϱϖ';

/** A letter or digit in another alphabet, as Unicode has them for formulas. */
export function letter(text, font) {
  const [capital, digit, greek] = STARTS[font] ?? [], hole = HOLES.get(`${font} ${text}`);
  if (hole) return hole;
  if (capital && /^[A-Z]$/.test(text)) return String.fromCodePoint(capital + text.charCodeAt() - 65);
  if (capital && /^[a-z]$/.test(text)) return String.fromCodePoint(capital + 26 + text.charCodeAt() - 97);
  if (digit && /^\d$/.test(text)) return String.fromCodePoint(digit + Number(text));
  if (font === 'it' && text === 'ı') return '𝚤';
  if (font === 'it' && text === 'ȷ') return '𝚥';
  const at = greek && text.length === 1 ? GREEK.indexOf(text) : -1;
  return at < 0 ? text : String.fromCodePoint(greek + at);
}
