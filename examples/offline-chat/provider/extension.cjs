const v = require('vscode');

const words = new Intl.Segmenter('en', { granularity: 'word' });
const characters = new Intl.Segmenter('en', { granularity: 'grapheme' });
const maxInputTokens = 65536;

function text(message) {
  return message.content.filter(part => part instanceof v.LanguageModelTextPart).map(part => part.value).join('');
}

function wordCount(input) {
  let count = 0;
  for (const part of words.segment(input)) if (part.isWordLike) count++;
  return count;
}

const plural = (n, unit) => n + ' ' + unit + (n === 1 ? '' : 's');

const provider = {
  provideLanguageModelChatInformation() {
    return [{
      id: 'counter', name: 'Offline Text Counter', family: 'text', version: '1',
      tooltip: 'Count words, characters and lines and compare with your previous message.',
      maxInputTokens, maxOutputTokens: 128, capabilities: {},
    }];
  },

  async provideTokenCount(_, value) {
    // Input budget uses UTF-16 code units. The displayed count uses graphemes.
    return typeof value === 'string' ? value.length : text(value).length;
  },

  async provideLanguageModelChatResponse(_, messages, options, progress, token) {
    const prompts = messages.filter(m => m.role === v.LanguageModelChatMessageRole.User).slice(-2).map(text);
    const input = prompts.at(-1) ?? '';
    if (token.isCancellationRequested) return;
    if (input.length > maxInputTokens) throw new Error('Select a shorter passage of up to 65,536 UTF-16 code units.');
    const emit = value => progress.report(new v.LanguageModelTextPart(value));
    const count = wordCount(input);
    emit(plural(count, 'word'));

    let length = 0;
    for (const _ of characters.segment(input)) length++;
    const lines = input ? input.split(/\r\n?|\n/).length : 0;
    emit(' · ' + plural(length, 'character') + ' · ' + plural(lines, 'line'));

    if (prompts.length < 2 || token.isCancellationRequested) return;
    const delta = count - wordCount(prompts[0]);
    const change = delta === 0 ? 'Same word count as before.'
      : plural(Math.abs(delta), delta > 0 ? 'more word' : 'fewer word') + ' than before.';
    emit('\n\n' + change);
  },
};

exports.activate = context => {
  context.subscriptions.push(v.lm.registerLanguageModelChatProvider('gpui-text', provider));
};
