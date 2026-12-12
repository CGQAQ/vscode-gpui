const words = new Intl.Segmenter(undefined, { granularity: 'word' });
self.onmessage = ({ data }) => {
  let count = 0;
  for (const part of words.segment(data)) if (part.isWordLike) count++;
  self.postMessage(count);
};
