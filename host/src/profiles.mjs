import { raceCancellation } from 'vs/base/common/async.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { profilePlan } from './profile-data.mjs';
import { commitProfileFiles, IncompleteRollback, profileFile } from './profile-files.mjs';
import { localProgressId } from './ui-native.mjs';

const importProfile = 'workbench.profiles.actions.importProfile';
const exportProfile = 'workbench.profiles.actions.exportProfile';
const filters = { Profile: ['code-profile'] };
const plain = value => typeof value === 'string' && value && value.length <= 256 &&
  value.isWellFormed() && !/[\p{C}\p{Zl}\p{Zp}]/u.test(value);
const identifier = value => plain(value) && /^[\w.-]+$/.test(value);

function reference(input, handler) {
  if (identifier(input)) return input;
  if (!plain(input)) return;
  try {
    let uri = URI.parse(input, true);
    if (uri.query || uri.fragment || uri.authority.includes('@')) return;
    if (uri.authority === 'profile') {
      const [root, name, id, more] = uri.path.split('/');
      if (!root && name === handler && identifier(id) && more === undefined) return id;
      return;
    }
    if (uri.authority.startsWith('profile-')) {
      if (uri.authority !== 'profile-' + handler) return;
      uri = URI.parse(uri.path.slice(1), true);
    }
    if (!uri.query && !uri.fragment && !uri.authority.includes('@') &&
        plain(uri.toString(true)) && !['command', 'javascript', 'data'].includes(uri.scheme)) return uri;
  } catch { /* Invalid input never reaches an extension. */ }
}

// Both native and extension-initiated commands go through the same prompts.
// No command arguments can select a destination, a source or a value.
export function createProfiles({ ext, activate, extensions, ui, request, send, settings, profileStorage }) {
  const handlers = new Map();
  const events = new Set(['onProfile']);
  for (const extension of extensions) {
    if (!extension.enabledApiProposals?.includes('profileContentHandlers')) continue;
    for (const event of extension.activationEvents ?? []) {
      if (typeof event === 'string' && event.startsWith('onProfile:') && identifier(event.slice(10))) events.add(event);
    }
  }
  const notify = (text, level = 'info') => send({ type: 'message', level, text });
  let current;

  async function call(job, title, invoke) {
    const token = job.source.token;
    if (token.isCancellationRequested) return;
    const id = job.progress = localProgressId();
    const progress = { type: 'progress', id, title, message: job.handler.extensionId };
    send({ ...progress, done: false, cancellable: true });
    try {
      return await raceCancellation(invoke(), token);
    } finally {
      job.progress = undefined;
      send({ ...progress, done: true, cancellable: false });
    }
  }

  async function approve(token, title, detail, action) {
    const answer = await ui.modalMessage('warn', title, detail, [{ title: action, handle: 1 }], token);
    return !token.isCancellationRequested && answer === 1;
  }

  async function review(token, rows, destination, importing, file) {
    const pages = [''];
    for (const { label, description } of rows) {
      const line = label + ' = ' + description + '\n';
      if (pages.at(-1).length + line.length > 600) pages.push('');
      pages[pages.length - 1] += line;
    }
    const verb = importing ? 'Import' : 'Export';
    const title = importing ? 'Apply these preferences from ' + destination + '?' : file
      ? (file.text === undefined ? 'Export to ' : 'Replace ') + destination + '?'
      : 'Send these preferences to ' + destination + '? The extension may upload them.';
    for (const [index, page] of pages.entries()) {
      const count = pages.length > 1 ? 'Page ' + (index + 1) + ' of ' + pages.length + '\n' : '';
      if (!await approve(token, title, count + page, index + 1 === pages.length ? verb : 'Continue')) return false;
    }
    return true;
  }

  async function run(importing) {
    current?.source.cancel();
    const job = current = { source: new CancellationTokenSource() };
    const token = job.source.token;
    const verb = importing ? 'Import' : 'Export';
    const title = verb + ' Profile';
    const dialogs = ui.services.MainThreadDialogs;
    const pick = options => request({ type: 'pick', title, ...options }, token);
    try {
      await raceCancellation(Promise.all([...events].map(activate)), token);
      if (token.isCancellationRequested) return;
      const available = [...handlers.values()];
      job.choosing = true;
      const method = await pick({
        placeholder: importing ? 'Choose a profile source' : 'Choose a profile destination',
        items: [{ handle: 0, label: 'Local File', description: '.code-profile' },
          ...available.map(({ name, description, extensionId, id }, i) =>
            ({ handle: i + 1, label: name, description: extensionId + ' / ' + id, detail: description }))],
      });
      job.choosing = false;
      if (!method.ok || token.isCancellationRequested || !Number.isInteger(method.value)) return;
      let file, content, destination;
      const handler = job.handler = available[method.value - 1];
      if (method.value === 0) {
        const uri = importing
          ? (await dialogs.$showOpenDialog({ title, filters, canSelectFiles: true }))?.[0]
          : await dialogs.$showSaveDialog({ title, filters });
        if (!uri || token.isCancellationRequested) return;
        if (!uri.fsPath.toLowerCase().endsWith('.code-profile')) return notify('Select a .code-profile file.', 'warn');
        file = profileFile(uri.fsPath);
        destination = JSON.stringify(file.path);
        if (importing) {
          if (file.text === undefined) throw new Error('Missing profile');
          content = file.text;
        }
      } else {
        if (!handler || handlers.get(handler.id) !== handler) return;
        destination = handler.extensionId + ' (' + handler.id + ')';
        if (importing) {
          const input = await pick({ placeholder: 'Profile ID or URI for ' + destination });
          if (!input.ok || token.isCancellationRequested) return;
          const ref = reference(input.value, handler.id);
          if (!ref) return notify('Enter a profile ID or URI without credentials, query or fragment.', 'warn');
          if (!await approve(token, 'Allow ' + destination + ' to read this profile?',
            'The extension will receive this reference and may contact its provider.\n' + ref.toString(), 'Read Profile')) return;
          content = await call(job, 'Reading Profile', () =>
            ext.ExtHostProfileContentHandlers.$readProfile(handler.id, ref, token));
          if (content == null || token.isCancellationRequested) return;
        }
      }
      const plan = profilePlan({ settings, profileStorage }, content);
      if (plan.extensions) {
        const reply = await request({ type: 'profileExtensions' }, token);
        if (token.isCancellationRequested) return;
        plan.addExtensions(reply.ok ? reply.value : undefined);
      }
      if (plan.shortcuts.length) {
        const reply = await request({ type: 'reviewShortcuts', rules: plan.shortcuts }, token);
        if (token.isCancellationRequested) return;
        plan.addShortcuts(reply.ok ? reply.value : undefined);
      }
      const note = plan.note && ' ' + plan.note;
      if (!plan.choices.length) return notify('No eligible profile preferences to ' + verb.toLowerCase() + '.' + note);
      const selection = await pick({
        placeholder: 'Select individual preferences to ' + verb.toLowerCase() + (note && '.' + note),
        canPickMany: true, options: { matchDescription: true },
        items: plan.choices.map(({ label, description }, handle) => ({ handle, label, description })),
      });
      if (!selection.ok || token.isCancellationRequested || !Array.isArray(selection.value)) return;
      const checked = new Set(selection.value);
      const rows = plan.choices.filter((_, handle) => checked.has(handle));
      if (!rows.length) return;
      if (!await review(token, rows, destination, importing, file) || token.isCancellationRequested) return;

      if (importing) {
        const updates = plan.import(rows);
        const missing = rows.flatMap(row => row.extension ?? []);
        // This only asks the user about them.
        if (missing.length) send({ type: 'installExtensions', ids: missing });
        if (!updates.length) return;
        // No extension observes a partially committed import.
        const notices = await Promise.allSettled(updates.map(async ({ id, shortcut, text }) => {
          if (shortcut) return; // The workbench watches keybindings.json.
          if (!id) return settings.refreshUser();
          if (profileStorage.watched.has(id)) return ext.ExtHostStorage.$acceptValue(true, id, text);
        }));
        if (notices.some(r => r.status === 'rejected')) return notify('Profile imported. Reload to refresh extensions.', 'warn');
        notify('Profile preferences imported.');
      } else {
        const data = plan.export(rows);
        if (file) {
          commitProfileFiles([{ file, text: data }]);
          notify('Profile exported.');
        } else {
          const result = await call(job, 'Exporting Profile', () =>
            ext.ExtHostProfileContentHandlers.$saveProfile(handler.id, 'Default', data, token));
          if (result == null || token.isCancellationRequested) return;
          // Results are inert. Never open, log or copy a provider URI.
          if (!identifier(result.id) || !URI.revive(result.link)?.scheme) throw new Error('Invalid profile result');
          notify('Profile exported. ID ' + result.id);
        }
      }
    } catch (error) {
      // JSON errors and provider failures can quote confidential input.
      if (error instanceof IncompleteRollback) {
        return notify('Profile import stopped. Some files could not be restored. Check settings, shortcuts and extension data before retrying.', 'error');
      }
      if (!token.isCancellationRequested) notify('Could not ' + verb.toLowerCase() +
        ' profile. Check the source, destination and current preferences before retrying.', 'error');
    } finally {
      if (current === job) current = undefined;
      job.source.dispose();
    }
  }

  return {
    contributions: [
      { id: exportProfile, title: 'Profiles: Export Profile...' },
      { id: importProfile, title: 'Profiles: Import Profile...' },
    ],
    commands: new Map([[exportProfile, () => run(false)], [importProfile, () => run(true)]]),
    service: {
      $registerProfileContentHandler(id, name, description, extensionId) {
        if (!identifier(id) || !identifier(extensionId) || !plain(name) || !extensions.some(e => e.identifier.value === extensionId &&
          e.enabledApiProposals?.includes('profileContentHandlers'))) return;
        handlers.set(id, { id, extensionId, name, description: plain(description) ? description : undefined });
      },
      $unregisterProfileContentHandler(id) {
        if (!handlers.delete(id)) return;
        if (current?.choosing || current?.handler?.id === id) current.source.cancel();
      },
    },
    cancelProgress(id) {
      if (!current || !Number.isSafeInteger(id) || current.progress !== id) return false;
      current.source.cancel();
      return true;
    },
    shutdown() { current?.source.cancel(); },
  };
}
