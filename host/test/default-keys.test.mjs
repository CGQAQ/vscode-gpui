import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fact, places } from '../protocol/places.mjs';
import { holds, reaches } from '../protocol/when.mjs';

test('conditions of VS Code hold, fail or stay open', () => {
  const names = { listFocus: true, inputFocus: false, focusedView: 'outline', count: 2 };
  const say = when => holds(when, name => names[name]);
  assert.equal(say(undefined), true);
  assert.equal(say('listFocus && !inputFocus'), true);
  assert.equal(say("listFocus && focusedView == 'workbench.scm'"), false);
  assert.equal(say('listFocus && treeFindOpen'), undefined);
  assert.equal(say('inputFocus && treeFindOpen'), false);
  assert.equal(say('listFocus || treeFindOpen'), true);
  assert.equal(say("(inputFocus || count > 1) && focusedView =~ /^out/"), true);
  assert.equal(say("focusedView != 'outline' || !(listFocus && count >= 3)"), true);
});

test('places of GPUI reach the element with the keyboard', () => {
  const text = ['Workbench', 'CodeTextEditor', 'Input'];
  assert.equal(reaches(undefined, []), true);
  assert.equal(reaches('CodeTextEditor > Input', text), true);
  assert.equal(reaches('CodeTextEditor > Input', ['CodeTextEditor']), false);
  assert.equal(reaches('!Terminal', text), true);
  assert.equal(reaches('!(CodeTextEditor > Input) && !Comparison', text), false);
  assert.equal(reaches('Outline || Explorer', ['Workbench', 'Explorer']), true);
});

test('a place knows its own names and those of the others', () => {
  const place = places.find(({ name }) => name === 'the problems');
  assert.equal(fact(place, 'problemFocus', 'Mac'), true);
  assert.equal(fact(place, 'filesExplorerFocus', 'Mac'), false);
  assert.equal(fact(place, 'focusedView', 'Mac'), 'workbench.panel.markers.view');
  assert.equal(fact(place, 'findWidgetVisible', 'Mac'), undefined);
  assert.equal(fact(place, 'editorReadonly', 'Mac'), undefined);
  assert.deepEqual(['Mac', 'Linux'].map(system => fact(place, 'isMac', system)), [true, false]);
});
