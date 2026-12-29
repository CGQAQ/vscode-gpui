// Commands that extensions run to find, show and run tests, and to ask for a
// profile. Tests go by the IDs of the editor: `TestId` joins the ID of the
// controller with those of the groups and the test.
import { stat } from 'node:fs/promises';
import { extUriBiasedIgnorePathCase as extUri } from 'vs/base/common/resources.js';
import { URI } from 'vs/base/common/uri.js';
import { TestId } from 'vs/workbench/contrib/testing/common/testId.js';
import { ExtTestRunProfileKind as Kind, TestItemExpandState as Expand, TestRunProfileBitset as Group } from 'vs/workbench/contrib/testing/common/testTypes.js';
import { groupNames } from './testing-profiles.mjs';
import { fileKey, resourceOf } from './texts.mjs';
import { say } from './words.mjs';

const fits = (profile, { extId, tags }) =>
  !profile.tag || TestId.isRoot(extId) || !!tags?.includes(profile.tag);

/** One profile for each test. Tests share it where they can. */
export function targetsOf(tests, group, profilesOf) {
  const targets = [];
  for (const test of tests) {
    const controllerId = TestId.root(test.extId);
    let target = targets.find(({ profile }) => profile.controllerId === controllerId && fits(profile, test));
    if (!target) {
      const profile = profilesOf(controllerId).find(profile => (profile.group & group) !== 0 && fits(profile, test));
      if (!profile) continue;
      targets.push(target = { profile, testIds: [] });
    }
    target.testIds.push(test.extId);
  }
  return targets.map(({ profile, testIds }) => ({ controllerId: profile.controllerId, profileId: profile.profileId, testIds }));
}

/** Some extensions answer at once and look for tests while the group is busy. */
async function settled(id, nodes) {
  while (nodes.get(id)?.item.busy) await new Promise(done => setTimeout(done, 50));
}

/**
 * The tests of a file, or with `under` the topmost ones of a file or a folder.
 * Opens the groups that can have some.
 */
export async function testsIn(uri, api, nodes, under = false) {
  const found = [];
  const children = parent => [...nodes.keys()].filter(id => TestId.parentId(id) === parent);
  const queue = children(undefined);
  while (queue.length) {
    const id = queue.shift(), node = nodes.get(id);
    if (!node) continue;
    const place = node.item.uri && URI.revive(node.item.uri);
    if (place) {
      if (under && extUri.isEqualOrParent(place, uri)) {
        found.push(node.item);
        continue;
      }
      if (extUri.isEqual(uri, place)) found.push(node.item);
      if (!extUri.isEqualOrParent(uri, place)) continue;
    }
    if ((place || under) && node.expand === Expand.Expandable) {
      await api.$expandTest(id, 0);
      await api.$syncTests();
    }
    await settled(id, nodes);
    queue.push(...children(id));
  }
  return found;
}

/** The rows of a list of profiles, below the name of their group. */
export function profileRows(controllers, { onlyGroup, showConfigureButtons = true, onlyForTest, onlyConfigurable, selected } = {}) {
  const rows = [];
  for (const { controllerId, label, profiles } of controllers) {
    if (onlyForTest && onlyForTest.controllerId !== controllerId) continue;
    const usable = profiles.filter(profile => !onlyForTest || fits(profile, onlyForTest.item));
    for (const [group, name] of groupNames) {
      if (onlyGroup && onlyGroup !== group) continue;
      const own = usable.filter(profile => profile.group === group && (!onlyConfigurable || profile.hasConfigurationHandler));
      // The name of the only group would say nothing.
      if (own.length && !onlyGroup) rows.push({ separator: true, label: name });
      for (const profile of own) {
        rows.push({
          profile, label: profile.label, description: onlyForTest ? undefined : label, alwaysShow: true,
          picked: selected?.some(other => other.controllerId === controllerId && other.profileId === profile.profileId),
          buttons: profile.hasConfigurationHandler && showConfigureButtons
            ? [{ icon: 'gear', tooltip: say('Update Test Configuration') }] : undefined,
        });
      }
    }
  }
  return rows;
}

const answered = ({ initial, ...profile }) => ({ ...profile, wasInitiallyDefault: initial });

// Tests that an extension just made wait a moment for others. `$syncTests`
// brings them, so that every command knows all of them.
export function testCommands({ api, files, nodes, profiles, execute, request, send, choose, profilesOf, selected, hides, runTargets, unfold, discover, publish, report }) {
  /** Open groups until the test is there. */
  async function find(id) {
    const path = [...TestId.fromString(id).idsFromRoot()].map(String);
    let level = 0;
    for (let i = path.length - 1; i >= level;) {
      if (!nodes.has(path[i])) {
        i--;
        continue;
      }
      if (i === path.length - 1) return nodes.get(id);
      if (!nodes.has(path[i + 1])) await api.$expandTest(path[i], 0);
      level = i + 1;
      i = path.length - 1;
    }
  }

  async function show(id, options) {
    const path = [...TestId.fromString(id).idsFromRoot()].map(String);
    for (const parent of path.slice(0, -1)) await unfold(parent);
    publish();
    send({ type: 'revealTest', id, ...options, hidden: path.some(hides) || undefined });
  }

  async function reveal(id, options) {
    await api.$syncTests();
    const { uri: place, range } = nodes.get(id)?.item ?? {};
    if (!place) return;
    const uri = URI.revive(place);
    await show(id, { open: false, focus: false });
    await execute('editor.closeTestPeek');
    const folder = uri.scheme === 'file' ? (await stat(uri.fsPath).catch(() => undefined))?.isDirectory()
      : fileKey(uri) && (await files().stat(uri).catch(() => undefined))?.isDirectory;
    if (folder) return void await execute('revealInExplorer', [uri]);
    const selection = range && { startLineNumber: range.startLineNumber, startColumn: range.startColumn,
      endLineNumber: range.startLineNumber, endColumn: range.startColumn };
    await execute('vscode.open', [uri, [options?.openToSide ? -2 : undefined, { selection, preserveFocus: options?.preserveFocus }]]);
  }

  async function pick(options, many) {
    const answer = await choose({
      items: profileRows(profiles(), many ? options : { ...options, selected: undefined }), many,
      placeholder: options?.placeholder ?? say('Pick a test profile to use'),
    });
    const configured = answer?.item?.profile;
    if (configured) return void await api.$configureRunProfile(configured.controllerId, configured.profileId);
    return answer?.chosen?.map(({ profile }) => answered(profile));
  }

  const runTests = (tests, group) => runTargets(targetsOf(tests, group, profilesOf), group);

  /** Asks for a profile, and runs a test with it. */
  async function runUsing(id) {
    const item = nodes.get(id)?.item, controllerId = TestId.root(id);
    if (!item) return;
    const [profile] = await pick({ onlyForTest: { controllerId, item } }, false) ?? [];
    if (profile) await runTargets([{ controllerId, profileId: profile.profileId, testIds: [id] }], profile.group);
  }

  const runBelow = group => async place => {
    if (!place) return;
    await discover();
    await api.$syncTests();
    const tests = await testsIn(typeof place === 'string' ? resourceOf(place) : URI.revive(place), api, nodes, true);
    if (!tests.length) return report(say('No tests found in the selected file or folder'));
    await runTests(tests, group);
  };

  const commands = new Map([
    ['testing.run.uri', runBelow(Group.Run)],
    ['testing.debug.uri', runBelow(Group.Debug)],
    ['testing.coverage.uri', runBelow(Group.Coverage)],
    ['testing.getSelectedProfiles', () => [[Group.Run, Kind.Run], [Group.Debug, Kind.Debug], [Group.Coverage, Kind.Coverage]]
      .flatMap(([group, kind]) => selected(group).map(({ controllerId, label }) => ({ controllerId, label, kind })))],
    ['vscode.runTestsById', async (group, ...ids) => {
      await api.$syncTests();
      const found = await Promise.all(ids.map(find));
      const tests = found.filter(Boolean).map(({ item }) => item);
      if (tests.length) await runTests(tests, group);
    }],
    ['vscode.peekTestError', async test => {
      // What the last run said may still wait to be sent.
      publish();
      return (await request({ type: 'peekTestError', test })).value === true;
    }],
    ['vscode.revealTest', reveal],
    ['_revealTestInExplorer', async (test, focus) => {
      const id = typeof test === 'string' ? test : test?.extId;
      if (typeof id !== 'string') return;
      await discover();
      await api.$syncTests();
      await find(id);
      await show(id, { open: true, focus: focus === true });
    }],
    ['vscode.testing.getControllersWithTests', async () => {
      await api.$syncTests();
      const full = new Set([...nodes.keys()].filter(id => !TestId.isRoot(id)).map(TestId.root));
      return [...nodes.keys()].filter(id => full.has(id));
    }],
    ['vscode.testing.getTestsInFile', async uri => {
      await api.$syncTests();
      return [...nodes.values()].filter(({ item }) => item.uri && extUri.isEqual(URI.revive(item.uri), URI.revive(uri)))
        .map(({ item }) => TestId.split(item.extId));
    }],
    // The button of a frame in the results of tests.
    ['callStackWidget.goToFile', async ({ uri, range }) =>
      void await execute('vscode.open', [URI.revive(uri), [undefined, { selection: range }]])],
    ['vscode.pickMultipleTestProfiles', options => pick(options, true)],
    ['vscode.pickTestProfile', async options => (await pick(options, false))?.[0]],
  ]);
  return { commands, runTests, runUsing };
}
