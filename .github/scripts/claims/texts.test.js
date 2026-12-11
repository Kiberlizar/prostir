'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { texts, reminderMarker, readEstimate, estimateWords, PR_NOTE_MARKER, PR_NO_ISSUE_MARKER } = require('./texts.js');

const samples = {
  taken: texts.taken('ann', 12, [], { days: 1, text: '1d' }, '2026-12-11', '2026-12-14'),
  no_estimate: texts.no_estimate('ann', false),
  too_long: texts.too_long('ann'),
  renewed: texts.renewed('ann', 12, { estimate: { days: 3, text: '3d' }, until: '2026-12-14', releaseOn: '2026-12-17' }),
  closed: texts.closed('ann'),
  taken_by_other: texts.taken_by_other('ann', ['bob']),
  pr_open: texts.pr_open('ann', [30]),
  depends: texts.depends('ann', ['#2', '#3'], 0, ['#3']),
  pr_not_claimed: texts.pr_not_claimed('ann', [
    { number: 3, reason: 'limit' },
    { number: 4, reason: 'pr-open' },
  ]),
  pr_no_issue: texts.pr_no_issue(),
  needs_decision: texts.needs_decision('ann'),
  parent: texts.parent('ann', [3, 4], 2),
  limit: texts.limit('ann', [4, 5]),
  assign_failed: texts.assign_failed('ann'),
  dropped_self: texts.dropped_self('ann'),
  dropped_by_maintainer: texts.dropped_by_maintainer('max', ['bob']),
  drop_failed: texts.drop_failed('ann'),
  drop_nobody: texts.drop_nobody('ann'),
  drop_not_yours: texts.drop_not_yours('ann'),
  reminder: texts.reminder('Ann', 12, { estimate: { days: 7, text: '1w' }, until: '2026-12-11', today: '2026-12-11', releaseOn: '2026-12-14' }),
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
  assert.equal(
    samples.taken,
    '<!-- prostir-claims: estimate for ann: 1 days, 1d -->\n' +
      '@ann, this issue is yours now, planned for about 1 day (until 2026-12-11). It becomes ' +
      'free on 2026-12-14; a comment here moves that to 3 days after the comment, and `/take` ' +
      'with a new time sets a new plan. An open pull request that says "Fixes #12", even a ' +
      'draft, keeps it while it is open. To give it back, comment /drop.',
  );
  assert.match(samples.renewed, /now planned for about 3 days \(until 2026-12-14\)\. It becomes free on 2026-12-17; a comment here moves that/);
  assert.match(samples.renewed, /"Fixes #12", even a draft, keeps it while it is open/);
  // A renewal without a new time names the plan that stays, or says there is none.
  const kept = texts.renewed('ann', 12, { current: { planned: true, until: '2026-12-11' } });
  assert.match(kept, /renewed\. The plan stays as it was, until 2026-12-11\. It becomes free 3 days after that date at the earliest; a comment here moves that/);
  const none = texts.renewed('ann', 12, { current: { planned: false, until: '' } });
  assert.match(none, /renewed\. It has no plan\. It becomes free 3 days after the bot's reminder at the earliest/);
  assert.match(none, /`\/take` with a new time, for example `\/take 3d`, sets a plan\./);
  assert.doesNotMatch(none, /plan stays/);
  assert.equal(texts.renewed('ann', 12), none);
});

test('claims of people with write access name no day', () => {
  assert.equal(texts.taken('max', 12), '@max, this issue is yours now. To give it back, comment /drop.');
  assert.equal(
    texts.taken('max', 12, [], { days: 70, text: '10w' }, '2027-02-18'),
    '<!-- prostir-claims: estimate for max: 70 days, 10w -->\n' +
      '@max, this issue is yours now, planned for about 10 weeks (until 2027-02-18). To give it back, comment /drop.',
  );
  assert.equal(texts.renewed('max', 12, { expires: false }), '@max, your claim is renewed.');
});

test('the reminder carries its marker, whatever the login case', () => {
  assert.ok(samples.reminder.startsWith(reminderMarker('ann')));
  // The reminders of the earlier rule carried another marker, which no longer counts.
  assert.ok(!'<!-- prostir-claims: reminder for ann -->'.includes(reminderMarker('ann')));
  assert.match(samples.reminder, /@Ann/);
});

test('the reminder names the plan, what keeps the issue and the day it becomes free', () => {
  assert.match(samples.reminder, /@Ann, today is the planned date for this issue \(about 1 week\)\. How is it going\?/);
  assert.match(
    samples.reminder,
    /It becomes free on 2026-12-14; a comment here moves that to 3 days after the comment, and `\/take` with a new time, for example `\/take 3d`, sets a new plan\./,
  );
  assert.match(samples.reminder, /"Fixes #12", even a draft, keeps it while it is open\. If you have stopped, comment \/drop\.$/);
  // Met after its date: a claim from before these rules, or a missed daily run.
  const late = texts.reminder('ann', 12, { estimate: { days: 7, text: '1w' }, until: '2026-11-01', today: '2026-12-11', releaseOn: '2026-12-14' });
  assert.match(late, /@ann, the planned date for this issue, 2026-11-01 \(about 1 week\), has passed\./);
  // Assigned by hand: two weeks from the assignment.
  const hand = texts.reminder('ann', 12, { until: '2026-12-11', today: '2026-12-11', releaseOn: '2026-12-14' });
  assert.match(hand, /today is the planned date for this issue \(2 weeks from the assignment\)/);
  // A claim without a plan: one by a pull request that was closed without a merge.
  const noPlan = texts.reminder('ann', 12, { today: '2026-12-11', releaseOn: '2026-12-14' });
  assert.match(noPlan, /@ann, this issue is assigned to you, and no open pull request says it fixes it now\. How is it going\?/);
  assert.match(noPlan, /sets a plan\./);
  assert.doesNotMatch(noPlan, /planned/);
  assert.match(samples.released, /its planned date has passed, and there has been no word from you here in the 3 days since the reminder or your last comment/);
  assert.match(texts.released('ann', false), /free again: no open pull request says it fixes it, and/);
  assert.doesNotMatch(texts.released('ann', false), /planned/);
});

test('the pull request note carries its marker and a reason per issue', () => {
  assert.ok(samples.pr_not_claimed.startsWith(PR_NOTE_MARKER));
  assert.match(samples.pr_not_claimed, /^- #3: you already hold 5 open issues in this repository/m);
  assert.match(samples.pr_not_claimed, /^- #4: another pull request/m);
});

test('the note on a big pull request without an issue carries its own marker and names no one', () => {
  assert.ok(samples.pr_no_issue.startsWith(`${PR_NO_ISSUE_MARKER}\n`));
  assert.notEqual(PR_NO_ISSUE_MARKER, PR_NOTE_MARKER);
  assert.match(samples.pr_no_issue, /link the issue it fixes with `Fixes #N` in the description, or open one first/);
  assert.match(samples.pr_no_issue, /See CONTRIBUTING\.md\.$/);
  assert.doesNotMatch(samples.pr_no_issue, /@/);
});

test('the reply about open dependencies', () => {
  assert.match(samples.depends, /waits for #2, #3 to be closed/);
  assert.match(samples.depends, /Once they are closed, comment \/take again/);
  assert.match(samples.depends, /#3 is free: you could take that one first/);
  assert.match(texts.depends('ann', ['#2'], 4, []), /#2 and 4 more to be closed/);
  assert.doesNotMatch(texts.depends('ann', ['#2'], 0, []), /free/);
  assert.match(texts.taken('max', 1, ['#2']), /still waits for #2 to be closed/);
  assert.doesNotMatch(samples.taken, /waits for/);
  assert.match(texts.taken('ann', 1, ['#2'], { days: 3, text: '3d' }, '2026-12-13', '2026-12-16'), /comment \/drop\. Note that it still waits for #2/);
});

test('a claim with a plan keeps it in a marker the daily pass reads back', () => {
  const plan = { days: 14, text: '2w' };
  const reply = texts.taken('Ann', 12, [], plan, '2026-12-24');
  assert.match(reply, /planned for about 2 weeks \(until 2026-12-24\)/);
  assert.deepEqual(readEstimate(reply, 'ann'), plan);
  assert.equal(readEstimate(reply, 'bob'), null);
  assert.deepEqual(readEstimate(texts.renewed('ann', 12, { estimate: { days: 3, text: '3d' }, until: '2026-12-13' }), 'ann'), { days: 3, text: '3d' });
  assert.equal(readEstimate(texts.renewed('ann', 12), 'ann'), null);
  assert.equal(estimateWords('1w'), '1 week');
  assert.equal(estimateWords('10d'), '10 days');
});

test('the replies about the planned time', () => {
  assert.match(samples.no_estimate, /`\/take 3d`, `\/take 2w` or `\/take 10 days`/);
  assert.match(texts.no_estimate('ann', true), /could not be read/);
  assert.match(samples.too_long, /at most 6 weeks.*long claim/s);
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
