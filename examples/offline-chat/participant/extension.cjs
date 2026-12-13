const v = require('vscode');

const id = 'code-gpui.text-chat.stats';
const previous = 'Use previous text';
const showCount = 'code-gpui.text-chat.showCount';
const words = new Intl.Segmenter('en', { granularity: 'word' });
const characters = new Intl.Segmenter('en', { granularity: 'grapheme' });
const plural = (n, unit) => n + ' ' + unit + (n === 1 ? '' : 's');

// A reference is an explicit attachment. Never parse file paths from prompts.
async function attachedText(references, token) {
  if (references.length > 16) throw new Error('Attach at most 16 files or selections.');
  const parts = [];
  let remaining = 65536 - (references.length - 1); // one newline between attachments
  for (const { value } of references) {
    if (token.isCancellationRequested) return;
    const selection = value instanceof v.Location;
    const uri = selection ? value.uri : value;
    if (!(uri instanceof v.Uri) || uri.scheme !== 'file' || uri.authority || uri.query || uri.fragment) {
      throw new Error('Attach a local text file or selection.');
    }
    if (!v.workspace.textDocuments.some(doc => doc.uri.toString() === uri.toString())) {
      const stat = await v.workspace.fs.stat(uri);
      if (!(stat.type & v.FileType.File)) throw new Error('Attach a regular text file.');
      if (stat.size > 256 * 1024) throw new Error('Open this large file and attach a smaller selection.');
    }
    if (token.isCancellationRequested) return;
    const doc = await v.workspace.openTextDocument(uri);
    const range = selection ? value.range : new v.Range(new v.Position(0, 0), doc.lineAt(doc.lineCount - 1).range.end);
    if (!doc.validateRange(range).isEqual(range) || (selection && range.isEmpty)) {
      throw new Error('The attached selection is empty or out of date. Select the text again.');
    }
    remaining -= doc.offsetAt(range.end) - doc.offsetAt(range.start);
    if (remaining < 0) throw new Error('Select less text. The combined limit is 65,536 UTF-16 code units.');
    const text = doc.getText(range);
    if (text.includes('\0') || !text.isWellFormed()) throw new Error('Attach text with complete characters.');
    parts.push(text);
  }
  return parts.join('\n');
}

function localCount(input) {
  let count = 0, length = 0;
  for (const part of words.segment(input)) if (part.isWordLike) count++;
  for (const _ of characters.segment(input)) length++;
  const lines = input ? input.split(/\r\n?|\n/).length : 0;
  return [plural(count, 'word'), ' · ' + plural(length, 'character') + ' · ' + plural(lines, 'line')];
}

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

async function scanMarkers(request, stream, token) {
  if (request.references.length) {
    return { errorDetails: { message: 'Remove file and selection attachments before scanning typed text.' } };
  }
  const tool = 'gpui_scan_markers';
  if (request.toolReferences.some(ref => ref.name !== tool)) {
    return { errorDetails: { message: 'Text Stats only supports the #markers tool.' } };
  }
  // Paperclip references have no range. For inline references, JS slice
  // and VS Code both use UTF-16 offsets. Preserve the original line numbers.
  let text = request.prompt;
  const ranges = request.toolReferences.flatMap(ref => ref.range ? [ref.range] : []);
  for (const [start, end] of ranges.sort((a, b) => b[0] - a[0])) {
    if (text.slice(start, end).toLowerCase() !== '#markers') {
      return { errorDetails: { message: 'Insert the #markers reference again.' } };
    }
    text = text.slice(0, start) + text.slice(end);
  }
  if (!text.trim() || text.length > 32768) {
    return { errorDetails: { message: 'Enter up to 32,768 UTF-16 code units of text to scan.' } };
  }
  stream.progress('Scanning task markers locally');
  const result = await v.lm.invokeTool(tool, {
    input: { text, firstLine: 1 }, toolInvocationToken: request.toolInvocationToken,
  }, token);
  if (token.isCancellationRequested) return;
  const { TODO, FIXME, first } = JSON.parse(result.content[0].value);
  stream.markdown(first
    ? plural(TODO, 'TODO') + ' and ' + plural(FIXME, 'FIXME') + '. First marker on line ' + first + '.'
    : 'No TODO or FIXME markers found.');
  return { metadata: { operation: 'markers' } };
}

async function handle(request, context, stream, token) {
  if (token.isCancellationRequested) return;
  if (request.toolReferences.length) return scanMarkers(request, stream, token);
  let input = request.prompt;
  const attached = request.references.length > 0;
  if (attached) {
    try { input = await attachedText(request.references, token); }
    catch (error) { return { errorDetails: { message: 'Cannot analyze attachments. ' + error.message } }; }
    if (token.isCancellationRequested) return;
  }
  if (request.command === 'top') {
    if (!attached && input === previous) {
      const last = context.history.findLast(turn => turn instanceof v.ChatRequestTurn && turn.participant === id);
      if (last?.references.length) return { errorDetails: { message: 'Attach the file or selection again.' } };
      input = last?.command === 'top' && last.prompt === previous ? undefined : last?.prompt;
    }
    if (!attached && !input) return { errorDetails: { message: 'Paste a passage after @stats /top.' } };
    stream.markdown(frequent(input));
    return { metadata: { operation: 'top' } };
  }

  if (!attached && !input) return { errorDetails: { message: 'Paste a passage after @stats /count.' } };
  if (!attached && (request.model.vendor !== 'gpui-text' || request.model.id !== 'counter')) {
    return { errorDetails: { message: 'Select Offline Text Counter to use @stats /count.' } };
  }
  stream.progress('Counting text locally');
  // File contents stay inside this participant, even if a remote model is selected.
  const reply = attached ? localCount(input)
    : (await request.model.sendRequest([v.LanguageModelChatMessage.User(input)], {}, token)).text;
  let summary = '';
  for await (const part of reply) {
    if (token.isCancellationRequested) return;
    summary += part;
    stream.markdown(part);
  }
  if (token.isCancellationRequested) return;
  stream.button({ command: showCount, title: 'Show count', arguments: [summary] });
  return { metadata: { operation: 'count', attached } };
}

exports.activate = context => {
  const participant = v.chat.createChatParticipant(id, handle);
  participant.followupProvider = {
    provideFollowups(result) {
      return result.metadata?.operation === 'count' && !result.metadata.attached
        ? [{ command: 'top', prompt: previous, label: 'Most frequent words' }] : [];
    },
  };
  context.subscriptions.push(participant,
    v.commands.registerCommand(showCount, summary => v.window.showInformationMessage(summary)),
    participant.onDidReceiveFeedback(({ result, kind }) => {
      const vote = kind === v.ChatResultFeedbackKind.Helpful ? 'helpful' : 'unhelpful';
      const operation = result.metadata?.operation === 'markers' ? '#markers' : '/' + (result.metadata?.operation ?? 'count');
      v.window.showInformationMessage('You marked ' + operation + ' ' + vote + '.');
    }));
};
