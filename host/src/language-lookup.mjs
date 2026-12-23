// Words and pairs of each language. Code OSS's own languages come with the
// app, and extensions replace their rules one by one.
import { DEFAULT_WORD_REGEXP, getWordAtText } from 'vs/editor/common/core/wordHelper.js';
import builtin from './language-rules.json' with { type: 'json' };

export function createLanguageLookup(syntax, features) {
  const ready = new Map();
  const rule = (languageId, key) => syntax.rules(languageId)?.[key] ?? builtin[languageId]?.[key];
  function pattern(languageId) {
    const word = rule(languageId, 'word'), key = JSON.stringify(word);
    if (!word) return DEFAULT_WORD_REGEXP;
    if (ready.get(languageId)?.key !== key) {
      const [text, flags = ''] = [word].flat();
      ready.set(languageId, { key, pattern: new RegExp(text, flags + 'g') });
    }
    return ready.get(languageId).pattern;
  }
  const publish = languages => features.$setWordDefinitions(languages.map(languageId => {
    const { source, flags } = pattern(languageId);
    return { languageId, regexSource: source, regexFlags: flags };
  }));
  return {
    pattern,
    pairs: languageId => rule(languageId, 'pairs') ?? rule(languageId, 'brackets') ?? [],
    /** The word that a column touches. Both count from one. */
    word: (languageId, line, column) => getWordAtText(column, pattern(languageId), line, 0),
    // Extensions look words up by themselves, so they need the patterns too.
    publish: () => publish([...new Set([...Object.keys(builtin), ...syntax.languages()])].filter(id => rule(id, 'word'))),
    changed: languageId => publish([languageId]),
  };
}
