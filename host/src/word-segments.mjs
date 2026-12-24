// The words of lines in languages that write without spaces, as VS Code finds them.
export function createWordSegments() {
  let known;
  function segmenter(locales) {
    const key = JSON.stringify(locales);
    if (known?.key === key) return known.segmenter;
    const valid = locales.filter(locale => {
      try { return Intl.Segmenter.supportedLocalesOf(locale).length > 0; } catch { return false; }
    });
    known = { key, segmenter: valid.length ? new Intl.Segmenter(valid, { granularity: 'word' }) : undefined };
    return known.segmenter;
  }
  /** Where words start and end, in bytes of UTF-8. */
  return function words(locales, lines) {
    const found = segmenter(locales);
    return lines.map(line => {
      const words = [];
      let at = 0;
      for (const { segment, isWordLike } of found?.segment(line) ?? []) {
        const end = at + Buffer.byteLength(segment);
        if (isWordLike) words.push(at, end);
        at = end;
      }
      return words;
    });
  };
}
