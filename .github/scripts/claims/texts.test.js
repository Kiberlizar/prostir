'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { texts, reminderMarker, checkinMarker, readEstimate, estimateWords, PR_NOTE_MARKER } = require('./texts.js');

const samples = {
  taken: texts.taken('ann', 12),
  no_estimate: texts.no_estimate('ann', false),
  too_long: texts.too_long('ann'),
  checkin: texts.checkin('ann', 12, { days: 14, text: '2w' }),
  renewed: texts.renewed('ann', 12),
  closed: texts.closed('ann'),
  taken_by_other: texts.taken_by_other('ann', ['bob']),
  pr_open: texts.pr_open('ann', [30]),
  depends: texts.depends('ann', ['#2', '#3'], 0, ['#3']),
  pr_not_claimed: texts.pr_not_claimed('ann', [
    { number: 3, reason: 'limit' },
    { number: 4, reason: 'pr-open' },
  ]),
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

test('the reminder says a short comment is enough', () => {
  assert.match(samples.reminder, /a short comment here is enough/);
});

test('the pull request note carries its marker and a reason per issue', () => {
  assert.ok(samples.pr_not_claimed.startsWith(PR_NOTE_MARKER));
  assert.match(samples.pr_not_claimed, /^- #3: you already hold 2 open issues in this repository/m);
  assert.match(samples.pr_not_claimed, /^- #4: another pull request/m);
});

test('the reply about open dependencies', () => {
  assert.match(samples.depends, /waits for #2, #3 to be closed/);
  assert.match(samples.depends, /Once they are closed, comment \/take again/);
  assert.match(samples.depends, /#3 is free: you could take that one first/);
  assert.match(texts.depends('ann', ['#2'], 4, []), /#2 and 4 more to be closed/);
  assert.doesNotMatch(texts.depends('ann', ['#2'], 0, []), /free/);
  assert.match(texts.taken('max', 1, ['#2']), /still waits for #2 to be closed/);
  assert.doesNotMatch(samples.taken, /waits for/);
});

test('a claim with a plan keeps it in a marker the daily pass reads back', () => {
  const plan = { days: 14, text: '2w' };
  const reply = texts.taken('Ann', 12, [], plan, '2026-12-24');
  assert.match(reply, /planned for about 2 weeks \(until 2026-12-24\)/);
  assert.deepEqual(readEstimate(reply, 'ann'), plan);
  assert.equal(readEstimate(reply, 'bob'), null);
  assert.deepEqual(readEstimate(texts.renewed('ann', 12, { days: 3, text: '3d' }, '2026-12-13'), 'ann'), { days: 3, text: '3d' });
  assert.equal(readEstimate(texts.renewed('ann', 12), 'ann'), null);
  assert.equal(estimateWords('1w'), '1 week');
  assert.equal(estimateWords('10d'), '10 days');
});

test('the replies about the planned time', () => {
  assert.match(samples.no_estimate, /`\/take 3d`, `\/take 2w` or `\/take 10 days`/);
  assert.match(texts.no_estimate('ann', true), /could not be read/);
  assert.match(samples.too_long, /at most 6 weeks.*long claim/s);
  assert.ok(samples.checkin.startsWith(checkinMarker('ann')));
  assert.match(samples.checkin, /you planned about 2 weeks.*How is it going\?.*short comment.*draft pull request/s);
});

test('the wording of the merge comment', () => {
  assert.equal(samples.done_in, 'Done in #30.');
});

test('one or several holders', () => {
  // Named without "@", so a refused claim does not notify the holder.
  assert.match(samples.taken_by_other, /^@ann, bob is already/);
  assert.match(texts.taken_by_other('ann', ['bob', 'cid']), /bob, cid are already/);
  assert.doesNotMatch(texts.taken_by_other('ann', ['bob', 'cid']), /@bob|@cid/);
});

test('the sub-issue list', () => {
  assert.match(samples.parent, /^- #3$/m);
  assert.match(samples.parent, /2 more/);
  assert.doesNotMatch(texts.parent('ann', [3], 0), /more/);
});
