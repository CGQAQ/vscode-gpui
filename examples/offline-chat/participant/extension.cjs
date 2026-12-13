const v = require('vscode');

const id = 'code-gpui.text-chat.stats';
const previous = 'Use previous text';
const showCount = 'code-gpui.text-chat.showCount';
const words = new Intl.Segmenter('en', { granularity: 'word' });

function frequent(input) {
  const counts = new Map();
  for (const part of words.segment(input.normalize('NFC').toLowerCase())) {
    if (part.isWordLike) counts.set(part.segment, (counts.get(part.segment) ?? 0) + 1);
  }
  const output = new v.MarkdownString();
  for (const [word, n] of [...counts].sort((a, b) => b[1] - a[1]).slice(0, 5)) {
    if (output.value) output.appendMarkdown(' · ');
    output.appendText(word).appendMarkdown(' × ' + n);
  }
  return output.value ? output : 'No words found.';
}

async function handle(request, context, stream, token) {
  if (token.isCancellationRequested) return;
  if (request.command === 'top') {
    // Only followups use history. A pasted passage needs no model request.
    let input = request.prompt;
    if (input === previous) {
      const last = context.history.findLast(turn => turn instanceof v.ChatRequestTurn && turn.participant === id);
      input = last?.command === 'top' && last.prompt === previous ? undefined : last?.prompt;
    }
    if (!input) return { errorDetails: { message: 'Paste a passage after @stats /top.' } };
    stream.markdown(frequent(input));
    return { metadata: { operation: 'top' } };
  }

  if (!request.prompt) return { errorDetails: { message: 'Paste a passage after @stats /count.' } };
  if (request.model.vendor !== 'gpui-text' || request.model.id !== 'counter') {
    return { errorDetails: { message: 'Select Offline Text Counter to use @stats /count.' } };
  }
  stream.progress('Counting text locally');
  const response = await request.model.sendRequest([v.LanguageModelChatMessage.User(request.prompt)], {}, token);
  let summary = '';
  for await (const part of response.text) {
    if (token.isCancellationRequested) return;
    summary += part;
    stream.markdown(part);
  }
  if (token.isCancellationRequested) return;
  stream.button({ command: showCount, title: 'Show count', arguments: [summary] });
  return { metadata: { operation: 'count' } };
}

exports.activate = context => {
  const participant = v.chat.createChatParticipant(id, handle);
  participant.followupProvider = {
    provideFollowups(result) {
      return result.metadata?.operation === 'count'
        ? [{ command: 'top', prompt: previous, label: 'Most frequent words' }] : [];
    },
  };
  context.subscriptions.push(participant,
    v.commands.registerCommand(showCount, summary => v.window.showInformationMessage(summary)),
    participant.onDidReceiveFeedback(({ result, kind }) => {
      const vote = kind === v.ChatResultFeedbackKind.Helpful ? 'helpful' : 'unhelpful';
      const operation = result.metadata?.operation ?? 'count';
      v.window.showInformationMessage('You marked /' + operation + ' ' + vote + '.');
    }));
};
