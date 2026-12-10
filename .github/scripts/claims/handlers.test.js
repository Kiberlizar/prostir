'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const handlers = require('./handlers.js');
const { reminderMarker } = require('./texts.js');
const { DAY_MS } = require('./rules.js');

const NOW = Date.parse('2026-12-10T06:00:00Z');
const iso = (daysAgo) => new Date(NOW - daysAgo * DAY_MS).toISOString();

// An in-memory repository with the same methods as api.js, recording every write.
function fakeRepo({ issues = [], pulls = [], maintainers = [], assignable = null, claims = {} } = {}) {
  const byNumber = new Map(
    issues.map((i) => [
      i.number,
      { state: 'open', labels: [], assignees: [], subIssues: [], comments: [], node_id: `I_${i.number}`, ...i },
    ]),
  );
  const writes = [];
  const toRest = (i) => ({
    number: i.number,
    node_id: i.node_id,
    state: i.state,
    labels: i.labels.map((name) => ({ name })),
    assignees: i.assignees.map((login) => ({ login })),
    comments: i.comments.length,
    sub_issues_summary: { total: i.subIssues.length, completed: 0 },
  });
  const api = {
    repoFullName: 'prostir-app/prostir',
    async getIssue(n) {
      const i = byNumber.get(n);
      return i ? toRest(i) : null;
    },
    async listOpenIssues() {
      return [...byNumber.values()].filter((i) => i.state === 'open').map(toRest);
    },
    async listOpenPulls() {
      return pulls;
    },
    async openSubIssues(issue) {
      return byNumber
        .get(issue.number)
        .subIssues.map((n) => byNumber.get(n))
        .filter((s) => s.state === 'open')
        .map((s) => ({ number: s.number, assignees: [...s.assignees] }));
    },
    async isMaintainer(login) {
      return maintainers.includes(login);
    },
    async openAssignedIssues(login) {
      return [...byNumber.values()].filter((i) => i.state === 'open' && i.assignees.includes(login)).map((i) => i.number);
    },
    async addAssignee(n, login) {
      writes.push(['assign', n, login]);
      if (assignable && !assignable.includes(login)) return false;
      byNumber.get(n).assignees.push(login);
      return true;
    },
    async removeAssignees(n, logins) {
      writes.push(['unassign', n, ...logins]);
      const i = byNumber.get(n);
      i.assignees = i.assignees.filter((a) => !logins.includes(a));
      return true;
    },
    async comment(n, body) {
      writes.push(['comment', n, body]);
    },
    async closeIssue(n) {
      writes.push(['close', n]);
      byNumber.get(n).state = 'closed';
    },
    async listComments(n) {
      return byNumber.get(n).comments;
    },
    async assignedAt(n, login) {
      const at = claims[`${n}:${login}`];
      return at === undefined ? null : Date.parse(at);
    },
  };
  const board = {
    enabled: true,
    writes: [],
    async setStatus(issue, status) {
      this.writes.push([issue.number, status]);
    },
    async reconcile(wanted) {
      for (const { issue, status } of wanted) this.writes.push([issue.number, status]);
    },
  };
  const log = { info() {}, notice() {}, warning() {} };
  return { ctx: { api, board, log }, writes, board, issue: (n) => byNumber.get(n) };
}

function commentEvent(number, login, body, type = 'User') {
  return { issue: { number }, comment: { body, user: { login, type } } };
}

const comments = (writes) => writes.filter((w) => w[0] === 'comment').map((w) => w[2]);

test('/take on a free issue assigns, replies and moves it to In progress', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, labels: ['priority: high'] }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take'));
  assert.deepEqual(repo.issue(1).assignees, ['ann']);
  assert.match(comments(repo.writes)[0], /yours now/);
  assert.deepEqual(repo.board.writes, [[1, 'In progress']]);
});

test('/take on a held issue is refused and changes nothing', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['bob'] }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take'));
  assert.deepEqual(repo.issue(1).assignees, ['bob']);
  assert.match(comments(repo.writes)[0], /@bob is already working/);
});

test('/take by a newcomer with two open issues is refused; a maintainer is not', async () => {
  const issues = [{ number: 1 }, { number: 2, assignees: ['ann', 'max'] }, { number: 3, assignees: ['ann', 'max'] }];
  const repo = fakeRepo({ issues, maintainers: ['max'] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take'));
  assert.match(comments(repo.writes)[0], /#2, #3/);
  assert.deepEqual(repo.issue(1).assignees, []);
  await handlers.onComment(repo.ctx, commentEvent(1, 'max', '/take'));
  assert.deepEqual(repo.issue(1).assignees, ['max']);
});

test('/take on a parent lists its free open sub-issues first', async () => {
  const issues = [
    { number: 1, subIssues: [2, 3, 4] },
    { number: 2, assignees: ['bob'] },
    { number: 3, state: 'closed' },
    { number: 4 },
  ];
  const repo = fakeRepo({ issues });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take'));
  assert.match(comments(repo.writes)[0], /- #4\n- #2$/);
  assert.deepEqual(repo.issue(1).assignees, []);
});

test('/take that GitHub does not accept says so', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }], assignable: [] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take'));
  assert.match(comments(repo.writes)[0], /did not accept/);
  assert.deepEqual(repo.board.writes, [[1, 'Backlog']]);
});

test('a repeated /take renews', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['ann'] }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take'));
  assert.match(comments(repo.writes)[0], /renewed/);
  assert.equal(repo.writes.filter((w) => w[0] === 'assign').length, 0);
});

test('/drop frees the issue and the column follows the rule', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['ann'], labels: ['priority: urgent'] }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/drop'));
  assert.deepEqual(repo.issue(1).assignees, []);
  assert.deepEqual(repo.board.writes, [[1, 'Next']]);
});

test('/drop by someone else is refused unless they maintain', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['bob'] }], maintainers: ['max'] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/drop'));
  assert.deepEqual(repo.issue(1).assignees, ['bob']);
  await handlers.onComment(repo.ctx, commentEvent(1, 'max', '/drop'));
  assert.deepEqual(repo.issue(1).assignees, []);
  assert.match(comments(repo.writes)[1], /@max removed @bob/);
});

test('comments without a command, from bots, or on pull requests do nothing', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', 'I could /take this'));
  await handlers.onComment(repo.ctx, commentEvent(1, 'bot', '/take', 'Bot'));
  await handlers.onComment(repo.ctx, { ...commentEvent(1, 'ann', '/take'), issue: { number: 1, pull_request: {} } });
  assert.deepEqual(repo.writes, []);
  assert.deepEqual(repo.board.writes, []);
});

test('a command on a closed issue gets a reply and nothing else', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, state: 'closed' }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take'));
  assert.equal(repo.writes.length, 1);
  assert.match(comments(repo.writes)[0], /closed/);
});

function prEvent(action, { number = 30, body = 'Fixes #1', author = 'ann', state = 'open', merged = false, from } = {}) {
  const payload = { action, pull_request: { number, body, state, merged, user: { login: author, type: 'User' } } };
  if (from !== undefined) payload.changes = { body: { from } };
  return payload;
}

test('an opened pull request claims a free issue and moves it to In review', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }, { number: 2, assignees: ['bob'] }] });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'Fixes #1\nCloses #2\nFixes #99' }));
  assert.deepEqual(repo.issue(1).assignees, ['ann']);
  assert.deepEqual(repo.issue(2).assignees, ['bob']);
  assert.deepEqual(repo.board.writes, [
    [1, 'In review'],
    [2, 'In review'],
  ]);
  assert.deepEqual(comments(repo.writes), []);
});

test('an edit that removes a reference moves that issue back', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['ann'] }, { number: 2 }] });
  await handlers.onPullRequest(repo.ctx, prEvent('edited', { body: 'Fixes #2', from: 'Fixes #1' }));
  assert.deepEqual(repo.board.writes, [
    [2, 'In review'],
    [1, 'In progress'],
  ]);
});

test('a merged pull request closes its issues with a comment', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['ann'] }, { number: 2, state: 'closed' }] });
  await handlers.onPullRequest(repo.ctx, prEvent('closed', { body: 'Fixes #1, fixes #2', state: 'closed', merged: true }));
  assert.deepEqual(
    repo.writes.filter((w) => w[0] !== 'assign'),
    [
      ['comment', 1, 'Done in #30.'],
      ['close', 1],
    ],
  );
  assert.deepEqual(repo.board.writes, [
    [1, 'Done'],
    [2, 'Done'],
  ]);
});

test('a pull request closed without merging gives the issue back its column', async () => {
  // The list of open pull requests may still show it for a moment; the event wins.
  const pulls = [{ number: 30, body: 'Fixes #1', author: 'ann', updatedAt: iso(0) }];
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['ann'] }], pulls });
  await handlers.onPullRequest(repo.ctx, prEvent('closed', { state: 'closed' }));
  assert.deepEqual(repo.writes, []);
  assert.deepEqual(repo.board.writes, [[1, 'In progress']]);
});

function bot(body, daysAgo) {
  return { author: 'github-actions[bot]', isBot: true, body, createdAt: iso(daysAgo), at: iso(daysAgo) };
}

function person(author, daysAgo) {
  return { author, isBot: false, body: 'Working on it.', createdAt: iso(daysAgo), at: iso(daysAgo) };
}

test('the daily pass reminds, releases and keeps', async () => {
  const issues = [
    { number: 1, assignees: ['ann'] }, // claimed 10 days ago: reminder
    { number: 2, assignees: ['bob'], comments: [bot(reminderMarker('bob'), 4)] }, // released
    { number: 3, assignees: ['cid'] }, // idle for long, but an open pull request: kept
    { number: 4, assignees: ['max'] }, // maintainer: never expires
    { number: 5, assignees: ['dan'], comments: [bot(reminderMarker('dan'), 8), person('dan', 2)] }, // active again
    { number: 6, labels: ['priority: high'] },
  ];
  const claims = { '1:ann': iso(10), '2:bob': iso(14), '3:cid': iso(60), '5:dan': iso(20) };
  const pulls = [{ number: 30, body: 'Fixes #3', author: 'cid', updatedAt: iso(50) }];
  const repo = fakeRepo({ issues, claims, pulls, maintainers: ['max'] });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(
    repo.writes.map((w) => (w[0] === 'comment' ? [w[0], w[1], w[2].includes('no activity from you') ? 'reminder' : 'released'] : w)),
    [
      ['comment', 1, 'reminder'],
      ['unassign', 2, 'bob'],
      ['comment', 2, 'released'],
    ],
  );
  assert.ok(comments(repo.writes)[0].startsWith(reminderMarker('ann')));
  assert.deepEqual(repo.board.writes, [
    [1, 'In progress'],
    [2, 'Backlog'],
    [3, 'In review'],
    [4, 'In progress'],
    [5, 'In progress'],
    [6, 'Next'],
  ]);
});

test('a reminder is not repeated, and a forged marker does not count', async () => {
  const forged = { ...bot(reminderMarker('ann'), 5), author: 'eve', isBot: false };
  const issues = [
    { number: 1, assignees: ['ann'], comments: [bot(reminderMarker('ann'), 1)] },
    { number: 2, assignees: ['ann'], comments: [forged] },
  ];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(11), '2:ann': iso(15) } });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(
    repo.writes.map((w) => w.slice(0, 2)),
    [['comment', 2]],
  );
});

test('without the board, the daily pass still handles claims', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['ann'] }], claims: { '1:ann': iso(12) } });
  repo.ctx.board.enabled = false;
  await handlers.daily(repo.ctx, NOW);
  assert.equal(comments(repo.writes).length, 1);
});
