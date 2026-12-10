'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { texts, reminderMarker } = require('./texts.js');

const samples = {
  taken: texts.taken('ann', 12),
  renewed: texts.renewed('ann', 12),
  closed: texts.closed('ann'),
  taken_by_other: texts.taken_by_other('ann', ['bob']),
  needs_decision: texts.needs_decision('ann'),
  parent: texts.parent('ann', [3, 4], 2),
  limit: texts.limit('ann', [4, 5]),
  assign_failed: texts.assign_failed('ann'),
  dropped_self: texts.dropped_self('ann'),
  dropped_by_maintainer: texts.dropped_by_maintainer('max', ['bob']),
  drop_failed: texts.drop_failed('ann'),
  drop_nobody: texts.drop_nobody('ann'),
  drop_not_yours: texts.drop_not_yours('ann'),
  reminder: texts.reminder('Ann', 12),
  released: texts.released('ann'),
  done_in: texts.done_in(30),
};

test('every text is covered here', () => {
  assert.deepEqual(Object.keys(samples).sort(), Object.keys(texts).sort());
});

test('no long dashes and no emoji', () => {
  for (const [name, text] of Object.entries(samples)) {
    assert.doesNotMatch(text, /[\u2013\u2014]/, name);
    assert.doesNotMatch(text, /\p{Extended_Pictographic}/u, name);
  }
});

test('a claim says how long it lasts and what keeps it', () => {
  for (const text of [samples.taken, samples.renewed]) {
    assert.match(text, /14 days/);
    assert.match(text, /even a draft/);
    assert.match(text, /Fixes #12/);
  }
  assert.match(samples.taken, /\/drop/);
});

test('the reminder carries its marker, whatever the login case', () => {
  assert.ok(samples.reminder.startsWith(reminderMarker('ann')));
  assert.match(samples.reminder, /@Ann/);
});

test('the wording of the merge comment', () => {
  assert.equal(samples.done_in, 'Done in #30.');
});

test('one or several holders', () => {
  assert.match(samples.taken_by_other, /@bob is already/);
  assert.match(texts.taken_by_other('ann', ['bob', 'cid']), /@bob, @cid are already/);
});

test('the sub-issue list', () => {
  assert.match(samples.parent, /^- #3$/m);
  assert.match(samples.parent, /2 more/);
  assert.doesNotMatch(texts.parent('ann', [3], 0), /more/);
});
