// Speech providers own audio capture/playback. The native workbench owns
// explicit requests, one-use consent and the lifetime of each session.
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { raceCancellationError } from 'vs/base/common/async.js';
import { isCancellationError } from 'vs/base/common/errors.js';
import {
  KeywordRecognitionStatus, SpeechToTextStatus, TextToSpeechStatus,
  speechLanguageConfigToLanguage, SPEECH_LANGUAGE_CONFIG,
} from 'vs/workbench/contrib/speech/common/speechService.js';
import { localProgressId } from './ui-native.mjs';
import { say } from './words.mjs';

const prefix = 'workbench.action.speech.';
const actions = {
  readSelection: 'Read Selection Aloud',
  startDictation: 'Dictate into Editor',
  recognizeKeyword: 'Listen for a Keyword Once',
  checkVoiceLive: 'Check Live Voice Availability',
  finishDictation: 'Finish and Review Dictation',
  cancel: 'Cancel Speech Session',
};
const conditions = { finishDictation: 'speechToTextInProgress', cancel: 'speechSessionInProgress' };
const cancelButton = { handle: 0, title: say('Cancel'), isCloseAffordance: true };
const allowButton = { handle: 1, title: say('Allow Once') };
const voice = 'accessibility.voice.';
/** Leaves out the code between lines of ```, as VS Code does. */
function withoutCode(text) {
  let inside = false;
  return text.split('\n').filter(line => {
    if (!line.trimStart().startsWith('```')) return !inside;
    inside = !inside;
    return false;
  }).join('\n');
}
const validText = (value, limit) => typeof value === 'string' && value.length <= limit && value.isWellFormed()
  && !/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\p{Bidi_Control}]/u.test(value);

export function createSpeech({ ext, extensions, activate, docs, configuration, language, setContext, request, send, ui }) {
  const api = ext.ExtHostSpeech;
  const progress = ui.services.MainThreadProgress;
  const owners = new Set(extensions.filter(e => !e.isBuiltin && e.enabledApiProposals?.includes('speech'))
    .map(e => e.identifier.value).filter(id => /^[\w.-]+$/.test(id)));
  const commands = owners.size ? Object.entries(actions).map(([key, label]) => ({
    id: prefix + key, title: 'Speech: ' + label, enablement: conditions[key],
  })) : [];
  const providers = new Map();
  let nextSession = 0, pending;

  function register(handle, identifier, metadata, live = false) {
    const owner = metadata?.extension?.value;
    if (!owners.has(owner) || !validText(identifier, 128) || !identifier.trim() || /[\r\n\t]/.test(identifier)) return;
    if ([...providers.values()].some(p => p.live === live && p.identifier === identifier)) return;
    providers.set(handle, { handle, owner, identifier, live });
    if (!live) setContext('hasSpeechProvider', true);
  }
  function unregister(handle) {
    const provider = providers.get(handle);
    if (!provider) return;
    if (pending?.provider === provider) cancel();
    providers.delete(handle);
    if (!provider.live && ![...providers.values()].some(p => !p.live)) setContext('hasSpeechProvider', false);
  }
  function cancel() { pending?.source.cancel(); }
  function notify(text, level = 'warn') { send({ type: 'message', level, text }); }
  const setting = key => [configuration.workspace, configuration.userLocal, configuration.defaults]
    .map(layer => layer?.getValue(key)).find(value => value !== undefined);

  function active(session, mode) {
    const job = pending;
    if (job && Number.isSafeInteger(session) && job.session === session && job.mode === mode &&
        !job.complete && !job.source.token.isCancellationRequested) return job;
  }
  function complete(job, result) {
    if (!job || job.complete) return;
    job.complete = true;
    job.done.resolve(result);
  }
  function dictation(session, event) {
    const job = active(session, 'startDictation');
    if (!job) return;
    switch (event?.status) {
      case SpeechToTextStatus.Started: return;
      case SpeechToTextStatus.Recognizing:
        // Interim text is speculative. Keep it out of both the editor and notifications.
        if (event.text) clearTimeout(job.silence);
        return;
      case SpeechToTextStatus.Recognized: {
        if (event.text == null || event.text === '') return;
        if (!validText(event.text, 4096)) return complete(job, 'error');
        const chunk = event.text.replace(/\r\n?/g, '\n');
        const space = job.transcript && /[\p{L}\p{N}]$/u.test(job.transcript) && /^[\p{L}\p{N}]/u.test(chunk);
        job.transcript += (space ? ' ' : '') + chunk;
        if (job.transcript.length > 4096) return complete(job, 'error');
        progress.$progressReport(job.progress, { message: job.transcript.length + ' characters recognized' });
        clearTimeout(job.silence);
        if (job.patience) job.silence = setTimeout(() => complete(job, 'review'), job.patience);
        return;
      }
      case SpeechToTextStatus.Stopped: return complete(job, 'review');
      default: return complete(job, 'error');
    }
  }
  function synthesis(session, event) {
    const job = active(session, 'readSelection');
    if (!job || event?.status === TextToSpeechStatus.Started) return;
    complete(job, event?.status === TextToSpeechStatus.Stopped ? 'read' : 'error');
  }
  function keyword(session, event) {
    const job = active(session, 'recognizeKeyword');
    if (!job) return;
    if (event?.status === KeywordRecognitionStatus.Recognized) {
      job.word = validText(event.text, 256) ? event.text.trim() : '';
      return complete(job, 'keyword');
    }
    complete(job, event?.status === KeywordRecognitionStatus.Stopped ? 'stopped' : 'error');
  }

  async function session(job, locale) {
    const { mode, provider: { handle, owner }, source: { token } } = job;
    const id = job.session = ++nextSession;
    job.done = Promise.withResolvers();
    job.transcript = '';
    job.progress = localProgressId();
    progress.$startProgress(job.progress, { title: actions[mode] + ' · ' + owner, cancellable: true });
    const context = mode === 'startDictation' ? 'speechToTextInProgress'
      : mode === 'readSelection' ? 'textToSpeechInProgress' : undefined;
    setContext('speechSessionInProgress', true);
    if (context) setContext(context, true);
    const timer = setTimeout(() => {
      notify('The speech session timed out.');
      job.source.cancel();
    }, mode === 'readSelection' ? 300000 : mode === 'checkVoiceLive' ? 30000 : 120000);
    // Finish Dictation can arrive while a provider is still creating the
    // session. A provider may also signal Stopped before synthesis settles.
    const wait = promise => raceCancellationError(Promise.race([promise, job.done.promise]), token);
    let release;
    try {
      if (mode === 'checkVoiceLive') {
        // Undefined offer is the independent availability contract. Do not
        // negotiate audio, accept SDP, or retain any returned session data.
        const reply = await wait(api.$createVoiceLiveSession(handle, undefined, token));
        if (typeof reply?.available !== 'boolean') return 'error';
        return reply.available ? 'available' : 'unavailable';
      }
      if (mode === 'startDictation') {
        release = () => api.$cancelSpeechToTextSession(id);
        await wait(api.$createSpeechToTextSession(handle, id, locale));
      } else if (mode === 'recognizeKeyword') {
        release = () => api.$cancelKeywordRecognitionSession(id);
        await wait(api.$createKeywordRecognitionSession(handle, id));
      } else {
        release = () => api.$cancelTextToSpeechSession(id);
        await wait(api.$createTextToSpeechSession(handle, id, locale));
        if (!token.isCancellationRequested && !job.complete && job.target.current()) {
          await wait(api.$synthesizeSpeech(id, job.text));
        }
      }
      return await raceCancellationError(job.done.promise, token);
    } finally {
      clearTimeout(timer);
      clearTimeout(job.silence);
      job.session = undefined;
      // Return capture to the provider before asking the user to review
      // anything. A cancelled creation also owns an upstream token.
      release?.().catch(() => {});
      progress.$progressEnd(job.progress);
      job.progress = undefined;
      if (context) setContext(context, false);
      setContext('speechSessionInProgress', false);
    }
  }

  async function run(id) {
    const mode = id.slice(prefix.length);
    if (mode === 'cancel') return cancel();
    if (mode === 'finishDictation') {
      if (pending?.mode === 'startDictation' && pending.session !== undefined) complete(pending, 'review');
      return;
    }
    cancel();
    const job = pending = { mode, source: new CancellationTokenSource() };
    const { token } = job.source;
    const current = () => pending === job && !token.isCancellationRequested;
    const ask = (level, title, detail, buttons) =>
      raceCancellationError(ui.modalMessage(level, title, detail, buttons, token), token);
    try {
      if (mode === 'readSelection' || mode === 'startDictation') {
        job.target = docs.speechTarget();
        if (!job.target) return notify('Focus one selection or caret in a local text editor.');
        if (mode === 'readSelection') {
          const { selected } = job.target;
          if (!validText(selected, 16384) || !selected.trim()) return notify('Select up to 16,384 characters of readable text first.');
          job.text = setting(voice + 'ignoreCodeBlocks') === true ? withoutCode(selected) : selected;
          if (!job.text.trim()) return notify('There is only code in the selection, and a setting leaves code out: ' + voice + 'ignoreCodeBlocks');
        }
        const patience = setting(voice + 'speechTimeout');
        job.patience = Number.isFinite(patience) && patience > 0 ? patience : 0;
      }
      const timer = setTimeout(() => {
        notify('Speech provider activation timed out.');
        job.source.cancel();
      }, 30000);
      try { await raceCancellationError(activate('onSpeech'), token); }
      finally { clearTimeout(timer); }
      const choices = [...providers.values()].filter(p => p.live === (mode === 'checkVoiceLive'));
      if (!choices.length) return notify('No extension provides this speech service.');
      let provider = choices[0];
      if (choices.length > 1) {
        const reply = await request({ type: 'pick', title: actions[mode], placeholder: 'Choose one extension provider',
          items: choices.map(({ identifier, owner }, handle) => ({ handle, label: identifier, description: owner })),
          options: { matchDescription: true },
        }, token);
        provider = reply.ok && Number.isSafeInteger(reply.value) && choices[reply.value];
      }
      if (!provider || !current() || providers.get(provider.handle) !== provider) return;
      job.provider = provider;
      const { owner, identifier } = provider;
      const locale = speechLanguageConfigToLanguage(setting(SPEECH_LANGUAGE_CONFIG), language);
      const label = owner + ' (' + identifier + ')';
      const detail = ['Provider ' + label];
      if (mode === 'checkVoiceLive') {
        detail.push('This extension may contact a service to check availability. No audio or connection offer will be supplied.');
      } else if (mode === 'readSelection') {
        detail.push('Read the selected ' + job.text.length + ' characters in ' + locale + '.',
          'The provider may send the selected text to an external service.');
      } else {
        detail.push(mode === 'startDictation' ? 'Dictate in ' + locale + '. ' + (job.patience
          ? 'It ends ' + job.patience / 1000 + ' seconds after you stop speaking, or when you run Finish and Review Dictation.'
          : 'Run Finish and Review Dictation when done.')
          : 'Listen for one keyword. Recognition never runs a command.',
          'The provider may capture microphone audio and send it to an external service.',
          'Cancel from progress or the Command Palette. Listening stops after two minutes.');
      }
      const permission = await ask('warn', actions[mode] + ' with ' + owner + '?', detail.join('\n'), [cancelButton, allowButton]);
      if (permission !== 1 || !current() || providers.get(provider.handle) !== provider) return;
      if ((mode === 'startDictation' || mode === 'recognizeKeyword') && !ui.windowFocused()) {
        return notify('Focus this window before starting microphone capture.');
      }
      if (job.target && !job.target.current()) return;
      const result = await session(job, locale);
      if (!current()) return;
      if (result === 'error') throw new Error();
      if (result === 'review') {
        if (!job.transcript.trim()) return notify('No speech was recognized.', 'info');
        const action = job.target.selected ? 'Replace Selection' : say('Insert');
        const answer = await ask('info', 'Insert dictated text?', job.transcript,
          [cancelButton, { handle: 1, title: action }]);
        if (answer === 1 && current() && job.target.current()) {
          const target = job.target;
          job.target = undefined;
          if (!await target.insert(job.transcript) && current()) notify('The editor could not accept the dictation.');
        }
      } else if (result === 'keyword') {
        await ask('info', 'Keyword recognized', job.word, [{ handle: 0, title: say('Close'), isCloseAffordance: true }]);
      } else if (result === 'stopped') notify('No keyword was recognized.', 'info');
      else if (result === 'available' || result === 'unavailable') notify('Live voice is ' + result + ' from ' + label + '.', 'info');
    } catch (error) {
      if (current() && !isCancellationError(error)) notify('The speech provider could not complete this request.');
    } finally {
      if (pending === job) pending = undefined;
      job.source.dispose();
    }
  }

  return {
    commands, handles: id => commands.some(command => command.id === id),
    service: {
      $registerProvider: register,
      $registerVoiceLiveSessionProvider: (handle, id, metadata) => register(handle, id, metadata, true),
      $unregisterProvider: unregister,
      $emitSpeechToTextEvent: dictation, $emitTextToSpeechEvent: synthesis, $emitKeywordRecognitionEvent: keyword,
    },
    run, cancel,
    cancelProgress(id) {
      if (!Number.isSafeInteger(id) || pending?.progress !== id) return false;
      cancel();
      return true;
    },
    observe() {
      if (pending?.target && !pending.target.current()) cancel();
      if (pending?.progress !== undefined && !ui.windowFocused() &&
          (pending.mode === 'startDictation' || pending.mode === 'recognizeKeyword')) cancel();
    },
  };
}
