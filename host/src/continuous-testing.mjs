// A continuous request is a long-lived subscription, not a running test.
// The extension observes changes and starts separate test runs as needed.
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { TestRunProfileBitset as Group } from 'vs/workbench/contrib/testing/common/testTypes.js';

const under = (root, id) => root === id || TestId.isChild(root, id);

export function continuousTesting({ api, controllers, nodes, request, changed, tell, dispatch, hidden }) {
  const subscriptions = new Set();
  const pending = new Set();
  const activeRuns = new Map();

  function matches(profile, id) {
    return profile?.supportsContinuousRun && nodes.has(id) && profile.controllerId === TestId.root(id)
      && (!profile.tag || TestId.isRoot(id) || nodes.get(id).item.tags?.includes(profile.tag));
  }

  function profiles(id) {
    const choices = [];
    for (const key of id ? [TestId.root(id)] : controllers.keys()) {
      for (const profile of controllers.get(key)?.profiles.values() ?? []) {
        if (matches(profile, id ?? key)) choices.push(profile);
      }
    }
    return choices;
  }

  function state(id) {
    for (const sub of subscriptions) if (sub.id === id) return 'active';
    for (const sub of subscriptions) if (under(sub.id, id)) return 'inherited';
    if (profiles(id).length) return 'available';
  }

  function cancel(sub) {
    if (!subscriptions.delete(sub)) return;
    sub.source.cancel();
    // A run created by an extension has its own cancellation token.
    for (const [runId, req] of activeRuns) {
      if (req.controllerId === sub.profile.controllerId && req.profile?.id === sub.profile.profileId
        && req.include.some(item => under(sub.id, item))) {
        dispatch(api.$cancelExtensionTestRun(runId, undefined));
      }
    }
    changed();
  }

  function stop(id) {
    for (const pick of pending) if (!id || (pick.id && under(id, pick.id))) pick.source.cancel();
    for (const sub of subscriptions) if (!id || under(id, sub.id)) cancel(sub);
  }

  function reconcile() {
    for (const sub of subscriptions) {
      const { profile, id } = sub;
      if (!matches(profile, id) || controllers.get(profile.controllerId)?.profiles.get(profile.profileId) !== profile) {
        cancel(sub);
      }
    }
  }

  function start(profile, id) {
    if (!matches(profile, id) || controllers.get(profile.controllerId)?.profiles.get(profile.profileId) !== profile) return;
    for (const sub of subscriptions) {
      if (sub.profile !== profile) continue;
      if (under(sub.id, id)) return;
      if (under(id, sub.id)) cancel(sub);
    }
    const source = new CancellationTokenSource();
    const sub = { id, profile, source };
    subscriptions.add(sub);
    changed();
    // Intentionally omit runId. Code - OSS then lets the extension create
    // successive detached runs and keeps this token alive until we cancel.
    const target = { controllerId: profile.controllerId, profileId: profile.profileId,
      testIds: [id], excludeExtIds: [...hidden()].filter(test => test !== id && TestId.root(test) === profile.controllerId) };
    dispatch(api.$startContinuousRun([target], source.token).then(([reply]) => {
      if (reply?.error && !source.token.isCancellationRequested) tell(profile.label + ': ' + reply.error);
    }).finally(() => {
      subscriptions.delete(sub);
      source.dispose();
      changed();
    }));
  }

  // Extension API calls can originate inside activation. Don't wait for
  // discovery from there, which could await that same activation.
  function fromExtension(op, args) {
    const [ref, tests] = args;
    if (op === 'apiStart') {
      const profile = controllers.get(ref?.controllerId)?.profiles.get(ref?.profileId);
      for (const test of tests ?? []) if (test?.extId) start(profile, test.extId);
    } else {
      for (const test of ref ?? []) if (test?.extId) stop(test.extId);
    }
  }

  async function choose(id, discovery, explicit) {
    const source = new CancellationTokenSource();
    const pick = { id, source };
    pending.add(pick);
    try {
      await discovery;
      if (source.token.isCancellationRequested || (id && !nodes.has(id))) return;
      const choices = profiles(id);
      if (!choices.length) return tell('No continuous test profiles available.');
      if (id && !explicit) {
        const runs = choices.filter(p => p.group === Group.Run);
        const preferred = runs.filter(p => p.isDefault);
        if (preferred.length) {
          for (const p of preferred) start(p, id);
          return;
        }
      }
      let selected = choices;
      if (choices.length > 1) {
        const items = choices.map((p, handle) => ({
          handle, label: p.label, picked: p.isDefault,
          description: nodes.get(p.controllerId)?.item.label ?? p.controllerId,
        }));
        const result = await request({ type: 'pick', title: 'Select Continuous Test Profiles',
          items, canPickMany: true }, source.token);
        if (!result.ok || !Array.isArray(result.value) || source.token.isCancellationRequested) return;
        selected = choices.filter((_, i) => result.value.includes(i));
      }
      for (const profile of selected) start(profile, id ?? profile.controllerId);
    } finally {
      pending.delete(pick);
      source.dispose();
    }
  }

  return {
    state, stop, reconcile, choose, fromExtension,
    get available() { return profiles().length > 0; },
    get active() { return subscriptions.size > 0; },
    started(req) { if (req.continuous) activeRuns.set(req.id, req); },
    finished(id) { activeRuns.delete(id); },
  };
}
