'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const rules = require('./rules.js');

const { STATUS, DAY_MS } = rules;
const REPO = 'prostir-app/prostir';

// The command's name, for the tests that are about where a command may stand.
const commandOf = (body) => {
  const parsed = rules.parseCommand(body);
  return parsed ? parsed.command : null;
};

test('a command is a line of its own', () => {
  assert.equal(commandOf('/take'), 'take');
  assert.equal(commandOf('I would like this.\n\n  /take 2w  \n'), 'take');
  assert.equal(commandOf('/DROP'), 'drop');
  assert.equal(commandOf('/take\r\n'), 'take');
  assert.equal(commandOf('Can I /take this?'), null);
  assert.equal(commandOf('/taken'), null);
  assert.equal(commandOf('/drop it'), null);
  assert.equal(commandOf(''), null);
  assert.equal(commandOf(null), null);
});

test('quoted, fenced and commented-out commands do nothing', () => {
  assert.equal(commandOf('> /take\n\nThat was someone else.'), null);
  assert.equal(commandOf('```\n/take\n```'), null);
  assert.equal(commandOf('~~~~\n/drop\n~~~~'), null);
  assert.equal(commandOf('<!--\n/take\n-->'), null);
  assert.equal(commandOf('```\n/take\n```\n/drop'), 'drop');
});

test('the first command wins', () => {
  assert.equal(commandOf('/drop\n/take'), 'drop');
});

test('the planned time after /take', () => {
  const estimate = (line) => rules.parseCommand(line).estimate;
  assert.equal(estimate('/take'), null);
  assert.deepEqual(estimate('/take 3d'), { days: 3, text: '3d' });
  assert.deepEqual(estimate('/take 2w'), { days: 14, text: '2w' });
  assert.deepEqual(estimate('/take 10 days'), { days: 10, text: '10d' });
  assert.deepEqual(estimate('/take 1 week'), { days: 7, text: '1w' });
  assert.deepEqual(estimate('/take 2 Weeks.'), { days: 14, text: '2w' });
  assert.deepEqual(estimate('/take 1 day'), { days: 1, text: '1d' });
  // A number alone is days.
  assert.deepEqual(estimate('/take 5'), { days: 5, text: '5d' });
  for (const bad of ['/take it', '/take 0', '/take 2 months', '/take 1.5w', '/take soon', '/take -3d']) {
    assert.deepEqual(estimate(bad), { error: true }, bad);
  }
});

test('the board shows the plan with its date', () => {
  const now = Date.parse('2026-12-10T06:00:00Z');
  assert.equal(rules.estimateLabel({ days: 14, text: '2w' }, now), '2w (until 2026-12-24)');
  assert.equal(rules.estimateUntil({ days: 3, text: '3d' }, now), '2026-12-13');
});

test('closing references in a pull request body', () => {
  assert.deepEqual(rules.parseRefs('Fixes #12', REPO), [12]);
  assert.deepEqual(rules.parseRefs('fixes #3\nCLOSES #1\nresolves #2', REPO), [3, 1, 2]);
  assert.deepEqual(rules.parseRefs('Fixed: #7, closed #8, resolved #9', REPO), [7, 8, 9]);
  assert.deepEqual(rules.parseRefs('Fixes prostir-app/prostir#40', REPO), [40]);
  assert.deepEqual(rules.parseRefs('Fixes Prostir-App/Prostir#40', REPO), [40]);
  assert.deepEqual(rules.parseRefs('Fixes other/repo#40', REPO), []);
  assert.deepEqual(rules.parseRefs('Fixes #5 and fixes #5', REPO), [5]);
  // In another repository of the organisation, its own name counts and prostir's does not.
  assert.deepEqual(rules.parseRefs('Fixes prostir-app/site#40', 'prostir-app/site'), [40]);
  assert.deepEqual(rules.parseRefs('Fixes prostir-app/prostir#40', 'prostir-app/site'), []);
});

test('a pull request counts for its first five references only', () => {
  const body = [9, 3, 7, 1, 5, 2, 8].map((n) => `Fixes #${n}`).join('\n');
  assert.deepEqual(rules.prRefs(body, REPO), [9, 3, 7, 1, 5]);
  // A maintainer's pull request counts for all of them.
  assert.deepEqual(rules.prRefs(body, REPO, true), [9, 3, 7, 1, 5, 2, 8]);
  assert.equal(rules.MAX_REFS_PER_PR, 5);
});

test('a pull request reviews an issue only when its author holds the issue', () => {
  const prs = [
    { number: 30, author: 'Ann' },
    { number: 31, author: 'bob' },
  ];
  assert.deepEqual(
    rules.reviewingPrs(prs, ['ann']).map((p) => p.number),
    [30],
  );
  assert.deepEqual(rules.reviewingPrs(prs, []), []);
});

test('text that is not a closing reference', () => {
  assert.deepEqual(rules.parseRefs('Fixes #', REPO), []);
  assert.deepEqual(rules.parseRefs('See #12', REPO), []);
  assert.deepEqual(rules.parseRefs('prefixes #12', REPO), []);
  assert.deepEqual(rules.parseRefs('Fixes #12abc', REPO), []);
  assert.deepEqual(rules.parseRefs('Fixes #0', REPO), []);
  assert.deepEqual(rules.parseRefs('> Fixes #4', REPO), []);
  assert.deepEqual(rules.parseRefs('`Fixes #4`', REPO), []);
  assert.deepEqual(rules.parseRefs('```\nFixes #4\n```', REPO), []);
  // The pull request template's own hints are HTML comments.
  assert.deepEqual(rules.parseRefs('Fixes #21\n\n<!-- Fixes #99 -->', REPO), [21]);
  assert.deepEqual(rules.parseRefs(null, REPO), []);
});

function status(overrides) {
  return rules.computeStatus({
    closed: false,
    hasOpenPr: false,
    assignees: [],
    labels: [],
    openSubIssueCount: 0,
    ...overrides,
  });
}

test('the status rule, in its order', () => {
  assert.equal(status({ closed: true, hasOpenPr: true, assignees: ['a'] }), STATUS.DONE);
  assert.equal(status({ hasOpenPr: true, assignees: ['a'] }), STATUS.IN_REVIEW);
  assert.equal(status({ hasOpenPr: true }), STATUS.IN_REVIEW);
  assert.equal(status({ assignees: ['a'], labels: ['priority: high'] }), STATUS.IN_PROGRESS);
  assert.equal(status({ labels: ['priority: high'] }), STATUS.NEXT);
  assert.equal(status({ labels: ['priority: urgent'] }), STATUS.NEXT);
  assert.equal(status({ labels: ['Priority: High'] }), STATUS.NEXT);
  assert.equal(status({}), STATUS.BACKLOG);
  assert.equal(status({ labels: ['priority: low'] }), STATUS.BACKLOG);
  assert.equal(status({ labels: ['good first issue', 'help wanted'] }), STATUS.BACKLOG);
});

test('a prioritized issue that is not ready stays in Backlog', () => {
  assert.equal(status({ labels: ['priority: high', 'needs decision'] }), STATUS.BACKLOG);
  assert.equal(status({ labels: ['priority: urgent'], openSubIssueCount: 2 }), STATUS.BACKLOG);
  assert.equal(status({ labels: ['priority: high'], openDependencyCount: 1 }), STATUS.BACKLOG);
  // An assigned issue is In progress whatever it waits for.
  assert.equal(status({ assignees: ['a'], openDependencyCount: 1 }), STATUS.IN_PROGRESS);
});

test('dependencies from the body', () => {
  const deps = (body) => rules.parseDependencies(body, REPO);
  assert.deepEqual(deps('## Dependencies\n\nPart of #54.\n\nDepends on: #421.\n'), [421]);
  assert.deepEqual(deps('## Dependencies\n\nDepends on: #14, #369.\nAfter #633.'), [14, 369, 633]);
  assert.deepEqual(deps('## Dependencies\n\nNone.'), []);
  // Only before a parenthesis: the rest is an explanation.
  assert.deepEqual(deps('## Dependencies\n\nAfter #12 (the reader thread, in #13).'), [12]);
  assert.deepEqual(deps('## Dependencies\n\nDepends on: #1, #2 (for the Void page only).'), [1, 2]);
  // Only in that section, only this repository, never quoted or fenced.
  assert.deepEqual(deps('Depends on: #5.\n\n## Dependencies\n\nNone.\n\n## Where\n\nAfter #6.'), []);
  assert.deepEqual(deps('## Dependencies\n\n- Depends on prostir-app/prostir#7 and other/repo#8'), [7]);
  assert.deepEqual(deps('## Dependencies\n\n> Depends on: #9\n```\nAfter #10\n```'), []);
  assert.deepEqual(deps('### dependencies\nafter #11'), [11]);
  assert.deepEqual(deps(null), []);
});

function take(overrides) {
  return rules.decideTake({
    login: 'ann',
    closed: false,
    assignees: [],
    labels: [],
    openSubIssues: [],
    isMaintainer: false,
    openAssigned: [],
    estimate: TWO_WEEKS,
    ...overrides,
  });
}

const TWO_WEEKS = { days: 14, text: '2w' };

test('/take on a free issue assigns', () => {
  assert.deepEqual(take({}), { action: 'assign', estimate: TWO_WEEKS, waitsFor: [] });
  assert.equal(take({ openAssigned: [4] }).action, 'assign');
});

test('/take by the assignee renews, whatever else holds', () => {
  assert.deepEqual(take({ assignees: ['Ann'] }), { action: 'renew', estimate: TWO_WEEKS });
  assert.equal(take({ assignees: ['ann'], labels: ['needs decision'], openAssigned: [1, 2] }).action, 'renew');
  // A renewal without a plan keeps the old one.
  assert.deepEqual(take({ assignees: ['ann'], estimate: null }), { action: 'renew', estimate: null });
});

test('a planned time is needed, and at most six weeks, for people without write access', () => {
  assert.deepEqual(take({ estimate: null }), { action: 'refuse', reason: 'no-estimate' });
  assert.deepEqual(take({ estimate: { error: true } }), { action: 'refuse', reason: 'bad-estimate' });
  assert.equal(take({ estimate: { days: 42, text: '6w' } }).action, 'assign');
  assert.deepEqual(take({ estimate: { days: 43, text: '43d' } }), { action: 'refuse', reason: 'too-long' });
  assert.deepEqual(take({ assignees: ['ann'], estimate: { days: 49, text: '7w' } }), { action: 'refuse', reason: 'too-long' });
  // Other reasons are given first.
  assert.equal(take({ estimate: null, assignees: ['bob'] }).reason, 'taken');
});

test('a maintainer may leave out the planned time, and plan longer', () => {
  assert.deepEqual(take({ isMaintainer: true, estimate: null }), { action: 'assign', estimate: null, waitsFor: [] });
  assert.equal(take({ isMaintainer: true, estimate: { days: 70, text: '10w' } }).action, 'assign');
  assert.equal(take({ isMaintainer: true, estimate: { error: true } }).reason, 'bad-estimate');
});

test('a pull request claims without a planned time', () => {
  assert.equal(take({ estimate: null, needsEstimate: false }).action, 'assign');
});

test('/take refusals and their reasons', () => {
  assert.deepEqual(take({ closed: true }), { action: 'refuse', reason: 'closed' });
  assert.deepEqual(take({ assignees: ['bob'] }), { action: 'refuse', reason: 'taken', holders: ['bob'] });
  assert.deepEqual(take({ otherPrs: [30] }), { action: 'refuse', reason: 'pr-open', prs: [30] });
  assert.deepEqual(take({ labels: ['needs decision'] }), { action: 'refuse', reason: 'needs-decision' });
  assert.deepEqual(take({ openSubIssues: [{ number: 3, assignees: [] }] }), { action: 'refuse', reason: 'parent' });
  assert.deepEqual(take({ openAssigned: [4, 5] }), { action: 'refuse', reason: 'limit', others: [4, 5] });
});

test('an issue that waits for open ones: refused, but a maintainer may take it', () => {
  assert.deepEqual(take({ openDependencies: ['#2'] }), { action: 'refuse', reason: 'depends', dependencies: ['#2'] });
  assert.deepEqual(take({ openDependencies: ['#2'], isMaintainer: true }), {
    action: 'assign',
    estimate: TWO_WEEKS,
    waitsFor: ['#2'],
  });
});

test('a maintainer has no limit', () => {
  assert.equal(take({ isMaintainer: true, openAssigned: [1, 2, 3] }).action, 'assign');
  // ...but the other refusals hold for maintainers too.
  assert.equal(take({ isMaintainer: true, assignees: ['bob'] }).reason, 'taken');
});

function drop(overrides) {
  return rules.decideDrop({ login: 'ann', closed: false, assignees: [], isMaintainer: false, ...overrides });
}

test('/drop', () => {
  assert.deepEqual(drop({ assignees: ['ANN', 'bob'] }), { action: 'drop', logins: ['ANN'], self: true });
  assert.deepEqual(drop({ assignees: ['bob'], isMaintainer: true }), { action: 'drop', logins: ['bob'], self: false });
  assert.deepEqual(drop({ assignees: ['bob'] }), { action: 'refuse', reason: 'not-yours' });
  assert.deepEqual(drop({}), { action: 'refuse', reason: 'nobody' });
  assert.deepEqual(drop({ closed: true, assignees: ['ann'] }), { action: 'refuse', reason: 'closed' });
});

const NOW = Date.parse('2026-12-10T06:00:00Z');
const daysAgo = (d) => NOW - d * DAY_MS;

function expiry(overrides) {
  return rules.decideExpiry({ now: NOW, claimedAt: null, commentTimes: [], hasOpenPr: false, lastReminderAt: null, ...overrides })
    .action;
}

test('a fresh claim is kept', () => {
  assert.equal(expiry({ claimedAt: daysAgo(1) }), 'keep');
  assert.equal(expiry({ claimedAt: daysAgo(9.9) }), 'keep');
});

test('a reminder at 10 days, once', () => {
  assert.equal(expiry({ claimedAt: daysAgo(10) }), 'remind');
  assert.equal(expiry({ claimedAt: daysAgo(11), lastReminderAt: daysAgo(1) }), 'keep');
});

test('a release at 14 days, after the reminder', () => {
  assert.equal(expiry({ claimedAt: daysAgo(14), lastReminderAt: daysAgo(4) }), 'release');
  // The daily run can come a few minutes early.
  assert.equal(expiry({ claimedAt: daysAgo(14), lastReminderAt: daysAgo(3.99) }), 'release');
});

test('no release without a recent enough reminder', () => {
  // The bot meets a claim idle for 30 days: a reminder first, then a few days of notice.
  assert.equal(expiry({ claimedAt: daysAgo(30) }), 'remind');
  assert.equal(expiry({ claimedAt: daysAgo(31), lastReminderAt: daysAgo(1) }), 'keep');
  assert.equal(expiry({ claimedAt: daysAgo(33), lastReminderAt: daysAgo(3) }), 'release');
});

test('activity after a reminder starts the count again', () => {
  assert.equal(expiry({ claimedAt: daysAgo(20), commentTimes: [daysAgo(5)], lastReminderAt: daysAgo(8) }), 'keep');
  // A reminder from before the last activity does not count.
  assert.equal(expiry({ claimedAt: daysAgo(30), commentTimes: [daysAgo(15)], lastReminderAt: daysAgo(18) }), 'remind');
});

test('the latest comment is the activity', () => {
  assert.equal(expiry({ claimedAt: daysAgo(40), commentTimes: [daysAgo(30), daysAgo(2)] }), 'keep');
  assert.equal(expiry({ claimedAt: daysAgo(40), commentTimes: [new Date(daysAgo(2)).toISOString()] }), 'keep');
});

test('an open pull request keeps the claim, however old', () => {
  assert.equal(expiry({ claimedAt: daysAgo(100), hasOpenPr: true, lastReminderAt: daysAgo(50) }), 'keep');
});

test('the label long claim keeps the claim', () => {
  assert.equal(expiry({ claimedAt: daysAgo(100), lastReminderAt: daysAgo(50), labels: ['long claim'] }), 'keep');
  assert.equal(expiry({ claimedAt: daysAgo(100), labels: ['Long Claim'] }), 'keep');
  assert.equal(expiry({ claimedAt: daysAgo(100), labels: ['priority: high'] }), 'remind');
});

test('a friendly check-in a few days after the planned time, once, and never a release on it alone', () => {
  const plan = { claimedAt: daysAgo(9), commentTimes: [daysAgo(1)] };
  assert.equal(expiry({ ...plan, estimateUntil: daysAgo(2) }), 'keep');
  assert.equal(expiry({ ...plan, estimateUntil: daysAgo(3) }), 'checkin');
  assert.equal(expiry({ ...plan, estimateUntil: daysAgo(30), lastCheckinAt: daysAgo(1) }), 'keep');
  // A check-in before a newer plan's date does not count for it.
  assert.equal(expiry({ ...plan, estimateUntil: daysAgo(4), lastCheckinAt: daysAgo(20) }), 'checkin');
  // An open pull request or the label keeps it quiet.
  assert.equal(expiry({ ...plan, estimateUntil: daysAgo(10), hasOpenPr: true }), 'keep');
  assert.equal(expiry({ ...plan, estimateUntil: daysAgo(10), labels: ['long claim'] }), 'keep');
  // The activity reminder comes first when both are due.
  assert.equal(expiry({ claimedAt: daysAgo(12), estimateUntil: daysAgo(5) }), 'remind');
});

test('at most twenty dependencies are read from one issue', () => {
  const body = `## Dependencies\n\nDepends on: ${Array.from({ length: 30 }, (_, i) => `#${i + 1}`).join(', ')}.`;
  assert.deepEqual(rules.parseDependencies(body, REPO), Array.from({ length: 20 }, (_, i) => i + 1));
});

test('a claim with no known time is kept', () => {
  assert.equal(expiry({}), 'keep');
});
