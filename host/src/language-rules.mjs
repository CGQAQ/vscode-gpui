// Editing rules from a language-configuration.json file or from an
// extension's languages.setLanguageConfiguration call, in one compact shape:
//   pairs     [open, close, 'string comment']  closed automatically
//   before    characters that allow closing a pair in front of them
//   surround  [open, close]  put around a selection
//   colored   [open, close]  brackets that have a color for their depth
//   indent    patterns for the lines around a new line
//   enter     patterns around the caret with the action Enter takes
//   word      a pattern for one word
//   region    a pattern for the first line of a part that can fold
//   regionEnd a pattern for its last line
//   offSide   true if indentation alone says where a block ends
// Native matches the patterns itself so that Enter never waits for the host.
const actions = ['none', 'indent', 'indentOutdent', 'outdent'];
const short = (value, limit = 128) => typeof value === 'string' && value.isWellFormed() && value.length <= limit;
const list = (value, limit = 256) => Array.isArray(value) && value.length <= limit ? value : undefined;

export function pattern(value) {
  const source = typeof value === 'string' ? value : value?.pattern;
  const flags = typeof value === 'object' ? value?.flags ?? '' : '';
  if (!short(source, 8192) || !short(flags, 8)) return;
  try { new RegExp(source, flags); } catch { return; }
  const kept = flags.replace(/[^imsuv]/g, '');
  return kept ? [source, kept] : source;
}

const pair = value => {
  const [open, close] = Array.isArray(value) ? value : [value?.open, value?.close];
  return short(open) && short(close) && open && close ? [open, close] : undefined;
};

function closing(value) {
  const item = pair(value);
  // A pair that depends on earlier text is left out rather than closed always.
  if (!item || value.beforeText) return;
  const contexts = (list(value.notIn, 8) ?? []).filter(name => ['string', 'comment'].includes(name));
  return contexts.length ? [...item, contexts.join(' ')] : item;
}

function indentation(value) {
  const increase = pattern(value?.increaseIndentPattern), decrease = pattern(value?.decreaseIndentPattern);
  if (!increase || !decrease) return;
  const next = pattern(value.indentNextLinePattern), ignore = pattern(value.unIndentedLinePattern);
  return { increase, decrease, ...next && { next }, ...ignore && { ignore } };
}

function onEnter(rule) {
  const before = pattern(rule?.beforeText), { indent, indentAction, appendText, removeText } = rule?.action ?? {};
  const action = actions.includes(indent) ? indent : actions[indentAction];
  if (!before || !action) return;
  const after = rule.afterText && pattern(rule.afterText), previous = rule.previousLineText && pattern(rule.previousLineText);
  return {
    before, ...after && { after }, ...previous && { previous }, action,
    ...appendText && short(appendText, 1024) && { append: appendText },
    ...Number.isInteger(removeText) && removeText > 0 && { remove: Math.min(removeText, 1024) },
  };
}

// A pattern that matches nothing would find a word everywhere.
function wordPattern(value) {
  const word = pattern(value);
  return word && !new RegExp(...[word].flat()).test('') ? word : undefined;
}

/** The rules a configuration sets, or undefined when it sets none. */
export function languageRules(data) {
  const result = {};
  const support = data?.__characterPairSupport;
  const set = (key, value) => { if (value) result[key] = value; };
  set('pairs', list(data?.autoClosingPairs ?? support?.autoClosingPairs)?.map(closing).filter(Boolean));
  set('surround', list(data?.surroundingPairs)?.map(pair).filter(Boolean));
  set('colored', list(data?.colorizedBracketPairs, 64)?.map(pair).filter(Boolean));
  if (short(data?.autoCloseBefore)) result.before = data.autoCloseBefore;
  set('indent', indentation(data?.indentationRules));
  set('enter', list(data?.onEnterRules)?.map(onEnter).filter(Boolean));
  set('word', wordPattern(data?.wordPattern));
  set('region', pattern(data?.folding?.markers?.start));
  set('regionEnd', pattern(data?.folding?.markers?.end));
  set('offSide', data?.folding?.offSide === true);
  if (Object.keys(result).length) return result;
}
