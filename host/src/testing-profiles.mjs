import { TestRunProfileBitset as Group } from 'vs/workbench/contrib/testing/common/testTypes.js';
import { say } from './words.mjs';

export const testingProfileCommands = [
  { id: 'testing.configureProfile', title: say('Test: Configure Test Profiles') },
  { id: 'testing.selectDefaultTestProfiles', title: say('Test: Select Default Profile') },
];

export const groupNames = new Map([[Group.Run, say('Run')], [Group.Debug, say('Debug')], [Group.Coverage, say('Coverage')]]);
const key = 'workbench/testingPreferredProfiles2';
const identity = profile => JSON.stringify([profile.controllerId, profile.profileId]);
export const byDefault = (a, b) => Number(b.isDefault) - Number(a.isDefault) || a.label.localeCompare(b.label);

export function testingProfiles({ api, controllers, storage, dispatch, request, changed, menus }) {
  // Like TestProfileService, store only overrides relative to the extension's
  // initial choices. IDs can collide across controllers.
  let preferences = new Map();
  try {
    const saved = JSON.parse(storage.$initializeExtensionStorage(false, key) ?? '[]');
    if (Array.isArray(saved)) preferences = new Map(saved.filter(pair =>
      Array.isArray(pair) && typeof pair[0] === 'string' && typeof pair[1] === 'boolean'));
  } catch { /* Ignore a damaged preference file until the next explicit selection. */ }

  let dirty = false;
  function invalidate() {
    dirty = true;
    changed();
  }

  function all() {
    return [...controllers.values()].flatMap(({ profiles }) => [...profiles.values()].sort(byDefault));
  }

  function defaults(list) {
    const selected = list.filter(p => p.isDefault);
    return selected.length ? selected : list.slice(0, 1);
  }

  function publish() {
    if (!dirty) return;
    dirty = false;
    const profiles = all();
    const active = Object.fromEntries([...controllers.keys()].map(id => [id, []]));
    const available = new Set();
    let hasNonDefaultProfile = false;
    for (const group of groupNames.keys()) {
      const choices = profiles.filter(p => p.group === group);
      if (choices.length) available.add(group);
      if (choices.length > 1) hasNonDefaultProfile = true;
      for (const p of defaults(choices)) active[p.controllerId].push(p.profileId);
    }
    menus.setTestProfileContexts({
      hasNonDefaultProfile, hasConfigurableProfile: profiles.some(p => p.hasConfigurationHandler),
      hasRunnableTests: available.has(Group.Run), hasDebuggableTests: available.has(Group.Debug),
      hasCoverableTests: available.has(Group.Coverage),
    });
    dispatch(api.$setDefaultRunProfiles(active));
  }

  function setDefaults(updates) {
    const next = new Map(preferences);
    for (const [profile, selected] of updates) {
      if (profile.initial === selected) next.delete(identity(profile));
      else next.set(identity(profile), selected);
    }
    storage.$setValue(false, key, [...next]);
    preferences = next;
    for (const [profile, selected] of updates) profile.isDefault = selected;
    invalidate();
  }

  async function pick(configure, group) {
    const title = configure ? say('Configure Test Profiles') : say('Select Default Profile');
    if (!configure && group === undefined) {
      const items = [...groupNames].filter(([g]) => all().some(p => p.group === g))
        .map(([handle, label]) => ({ handle, label }));
      if (!items.length) return;
      if (items.length === 1) group = items[0].handle;
      else {
        const result = await request({ type: 'pick', title, placeholder: 'Select a profile group', items });
        if (!result.ok || !items.some(item => item.handle === result.value)) return;
        group = result.value;
      }
    }
    const choices = () => all().filter(p => (group === undefined || p.group === group) &&
      (!configure || p.hasConfigurationHandler));
    const profiles = choices();
    if (!profiles.length) return;
    const selected = new Set(defaults(profiles));
    const items = profiles.map((p, handle) => ({
      handle, label: p.label, description: controllers.get(p.controllerId).label + ' · ' + groupNames.get(p.group),
      picked: configure ? undefined : selected.has(p),
    }));
    const { ok, value } = await request({ type: 'pick', title, items, canPickMany: !configure });
    if (!ok) return;
    // A provider can be disposed and a new one registered with the same ID
    // while the picker is open. Never apply old handles to the new object.
    const current = choices();
    if (current.length !== profiles.length || current.some((p, i) => profiles[i] !== p)) return;
    if (configure) {
      const p = Number.isInteger(value) && profiles[value];
      if (p) await api.$configureRunProfile(p.controllerId, p.profileId);
      return;
    }
    if (!Array.isArray(value) || !value.some(i => Number.isInteger(i) && profiles[i])) return;
    const updates = new Map(profiles.map((p, i) => [p, value.includes(i)]));
    // Match same-named Run, Debug and Coverage profiles within a controller.
    for (const p of all()) {
      if (p.group === group) continue;
      const peer = profiles.find(q => p.controllerId === q.controllerId && p.label === q.label);
      if (peer) updates.set(p, updates.get(peer));
    }
    setDefaults(updates);
  }

  return {
    invalidate, publish, pick,
    /** The profiles that a run of this kind uses, unless a test needs another one. */
    selected: group => defaults(all().filter(profile => profile.group === group)),
    service: {
      $publishTestRunProfile(profile) {
        profile.initial = profile.isDefault;
        profile.isDefault = preferences.get(identity(profile)) ?? profile.isDefault;
        controllers.get(profile.controllerId)?.profiles.set(profile.profileId, profile);
        invalidate();
      },
      $updateTestRunConfig(id, profile, patch) {
        const found = controllers.get(id)?.profiles.get(profile);
        if (!found) return;
        if (typeof patch.isDefault === 'boolean') setDefaults([[found, patch.isDefault]]);
        Object.assign(found, patch);
        invalidate();
      },
      $removeTestProfile(id, profile) {
        controllers.get(id)?.profiles.delete(profile);
        invalidate();
      },
    },
  };
}
