'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const handlers = require('./handlers.js');
const { texts, reminderMarker, PR_NOTE_MARKER, PR_NO_ISSUE_MARKER } = require('./texts.js');
const { DAY_MS, BIG_PR_LINES } = require('./rules.js');

const NOW = Date.parse('2026-12-10T06:00:00Z');
const iso = (daysAgo) => new Date(NOW - daysAgo * DAY_MS).toISOString();

// An in-memory repository with the same methods as api.js, recording every write.
// `concurrent` simulates a claim by someone else in the same moment: { [number]: { login, at } }
// is assigned too when the bot assigns that issue. `merged` lists merged pull requests
// ({ number, body, mergedAt }) and `reopened` the time each issue was last reopened.
// `byHand` lists the claims ("1:ann") that a maintainer assigned by hand.
function fakeRepo({
  issues = [],
  pulls = [],
  maintainers = [],
  assignable = null,
  claims = {},
  concurrent = {},
  merged = [],
  reopened = {},
  byHand = [],
} = {}) {
  pulls = pulls.map((p) => ({ isBot: false, ...p }));
  const prComments = new Map();
  const byNumber = new Map(
    issues.map((i) => [
      i.number,
      {
        state: 'open',
        body: '',
        labels: [],
        assignees: [],
        subIssues: [],
        comments: [],
        // GitHub's own dependencies, by number in this repository.
        blockedBy: [],
        node_id: `I_${i.number}`,
        ...i,
      },
    ]),
  );
  const writes = [];
  const toRest = (i) => ({
    number: i.number,
    node_id: i.node_id,
    state: i.state,
    body: i.body,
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
    async searchOpenMentioning(number) {
      return [...byNumber.values()].filter((i) => i.state === 'open' && i.body.includes(`#${number}`)).map(toRest);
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
    async openBlockers(issue) {
      return byNumber
        .get(issue.number)
        .blockedBy.filter((n) => byNumber.get(n).state === 'open')
        .map((n) => `prostir-app/prostir#${n}`);
    },
    async blocking(number) {
      return [...byNumber.values()].filter((i) => i.blockedBy.includes(number)).map((i) => i.number);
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
      const issue = byNumber.get(n);
      if (concurrent[n]) {
        issue.assignees.push(concurrent[n].login);
        claims[`${n}:${concurrent[n].login}`] = concurrent[n].at;
      }
      issue.assignees.push(login);
      claims[`${n}:${login}`] = new Date(NOW).toISOString();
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
      if (!byNumber.has(n)) {
        // A comment on a pull request, kept so that a later run can see it.
        if (!prComments.has(n)) prComments.set(n, []);
        prComments.get(n).push({ author: 'github-actions[bot]', isBot: true, body, createdAt: iso(0), at: iso(0) });
      }
    },
    async closeIssue(n) {
      writes.push(['close', n]);
      byNumber.get(n).state = 'closed';
    },
    async listComments(n) {
      return byNumber.has(n) ? byNumber.get(n).comments : prComments.get(n) || [];
    },
    async listMergedPullsSince(since) {
      return merged.filter((pr) => pr.mergedAt >= since);
    },
    async reopenedAt(n) {
      return reopened[n] === undefined ? null : Date.parse(reopened[n]);
    },
    async assignedAt(n, login) {
      const at = claims[`${n}:${login}`];
      return at === undefined ? null : Date.parse(at);
    },
    async lastAssignment(n, login) {
      const at = claims[`${n}:${login}`];
      return at === undefined ? null : { at: Date.parse(at), byHand: byHand.includes(`${n}:${login}`) };
    },
  };
  const board = {
    enabled: true,
    writes: [],
    estimates: [],
    async setStatus(issue, status, estimate) {
      this.writes.push([issue.number, status]);
      if (estimate !== undefined) this.estimates.push([issue.number, estimate]);
    },
    async reconcile(wanted, repoFullName) {
      assert.equal(repoFullName, 'prostir-app/prostir');
      for (const { issue, status, estimate } of wanted) {
        this.writes.push([issue.number, status]);
        if (estimate !== undefined) this.estimates.push([issue.number, estimate]);
      }
    },
  };
  // How often each lookup that costs a call was made.
  const calls = {};
  for (const name of ['getIssue', 'listOpenIssues', 'openSubIssues', 'openAssignedIssues', 'searchOpenMentioning']) {
    const real = api[name];
    api[name] = (...args) => {
      calls[name] = (calls[name] || 0) + 1;
      return real(...args);
    };
  }
  const log = { info() {}, notice() {}, warning() {} };
  return { ctx: { api, board, log }, writes, board, calls, issue: (n) => byNumber.get(n) };
}

function commentEvent(number, login, body, type = 'User') {
  return { issue: { number }, comment: { body, user: { login, type } } };
}

const comments = (writes) => writes.filter((w) => w[0] === 'comment').map((w) => w[2]);

test('/take on a free issue assigns, replies and moves it to In progress', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, labels: ['priority: high'] }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.deepEqual(repo.issue(1).assignees, ['ann']);
  assert.match(comments(repo.writes)[0], /yours now/);
  assert.deepEqual(repo.board.writes, [[1, 'In progress']]);
});

test('/take on a held issue is refused and changes nothing', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['bob'] }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.deepEqual(repo.issue(1).assignees, ['bob']);
  assert.match(comments(repo.writes)[0], /, bob is already working/);
});

test('/take by a newcomer with five open issues is refused; a maintainer is not', async () => {
  const held = [2, 3, 4, 5, 6].map((number) => ({ number, assignees: ['ann', 'max'] }));
  const issues = [{ number: 1 }, ...held];
  const repo = fakeRepo({ issues, maintainers: ['max'] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.match(comments(repo.writes)[0], /#2, #3, #4, #5, #6/);
  assert.deepEqual(repo.issue(1).assignees, []);
  await handlers.onComment(repo.ctx, commentEvent(1, 'max', '/take 2w'));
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
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.match(comments(repo.writes)[0], /- #4\n- #2$/);
  assert.deepEqual(repo.issue(1).assignees, []);
});

test('/take that GitHub does not accept says so', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }], assignable: [] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.match(comments(repo.writes)[0], /did not accept/);
  assert.deepEqual(repo.board.writes, [[1, 'Backlog']]);
});

test('a repeated /take renews', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['ann'] }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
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
  await handlers.onComment(repo.ctx, { ...commentEvent(1, 'ann', '/take 2w'), issue: { number: 1, pull_request: {} } });
  assert.deepEqual(repo.writes, []);
  assert.deepEqual(repo.board.writes, []);
});

test('a command on a closed issue gets a reply and nothing else', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, state: 'closed' }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.equal(repo.writes.length, 1);
  assert.match(comments(repo.writes)[0], /closed/);
});

function prEvent(
  action,
  { number = 30, body = 'Fixes #1', author = 'ann', type = 'User', state = 'open', merged = false, from, additions, deletions, draft = false } = {},
) {
  const payload = { action, pull_request: { number, body, state, merged, draft, user: { login: author, type } } };
  if (additions !== undefined) payload.pull_request.additions = additions;
  if (deletions !== undefined) payload.pull_request.deletions = deletions;
  if (from !== undefined) payload.changes = { body: { from } };
  return payload;
}

test('an opened pull request claims a free issue and moves it to In review', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }] });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'Fixes #1\nFixes #99' }));
  assert.deepEqual(repo.issue(1).assignees, ['ann']);
  assert.deepEqual(repo.board.writes, [[1, 'In review']]);
  assert.deepEqual(comments(repo.writes), []);
});

test('a pull request does not claim or review an issue someone else holds, and says so once', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }, { number: 2, assignees: ['bob'] }] });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'Fixes #1\nCloses #2' }));
  assert.deepEqual(repo.issue(2).assignees, ['bob']);
  assert.deepEqual(repo.board.writes, [
    [1, 'In review'],
    [2, 'In progress'],
  ]);
  const notes = repo.writes.filter((w) => w[0] === 'comment');
  assert.equal(notes.length, 1);
  assert.equal(notes[0][1], 30);
  assert.ok(notes[0][2].startsWith(PR_NOTE_MARKER));
  assert.match(notes[0][2], /- #2: someone else/);
  // An edit that changes the set again does not repeat the note.
  await handlers.onPullRequest(repo.ctx, prEvent('edited', { body: 'Closes #2', from: 'Fixes #1\nCloses #2' }));
  assert.equal(repo.writes.filter((w) => w[0] === 'comment').length, 1);
});

test('a pull request claim keeps the limit of new contributors', async () => {
  const held = [4, 5, 6, 7].map((number) => ({ number, assignees: ['ann'] }));
  const issues = [{ number: 1 }, { number: 2 }, { number: 3 }, ...held];
  const repo = fakeRepo({ issues });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'Fixes #1\nFixes #2\nFixes #3' }));
  assert.deepEqual(repo.issue(1).assignees, ['ann']);
  assert.deepEqual(repo.issue(2).assignees, []);
  assert.deepEqual(repo.issue(3).assignees, []);
  assert.deepEqual(repo.board.writes, [
    [1, 'In review'],
    [2, 'Backlog'],
    [3, 'Backlog'],
  ]);
  const note = comments(repo.writes)[0];
  assert.match(note, /- #2: you already hold 5/);
  assert.match(note, /- #3: you already hold 5/);
});

test('a maintainer has no limit for pull request claims', async () => {
  const issues = [{ number: 1 }, { number: 2 }, { number: 3 }];
  const repo = fakeRepo({ issues, maintainers: ['ann'] });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'Fixes #1, fixes #2, fixes #3' }));
  assert.deepEqual([1, 2, 3].map((n) => repo.issue(n).assignees), [['ann'], ['ann'], ['ann']]);
});

test('a pull request does not claim an issue that needs a decision or has open parts', async () => {
  const issues = [{ number: 1, labels: ['needs decision'] }, { number: 2, subIssues: [3] }, { number: 3 }];
  const repo = fakeRepo({ issues });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'Fixes #1\nFixes #2' }));
  assert.deepEqual(repo.writes.filter((w) => w[0] === 'assign'), []);
  assert.match(comments(repo.writes)[0], /- #1: it still needs a decision/);
  assert.match(comments(repo.writes)[0], /- #2: it is split/);
});

test('a pull request by someone without write access counts for its first five issues', async () => {
  const issues = [1, 2, 3, 4, 5, 6].map((number) => ({ number }));
  const repo = fakeRepo({ issues });
  // What matters is what is looked at and moved: #1, the sixth, is left alone.
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: [6, 5, 4, 3, 2, 1].map((n) => `Fixes #${n}`).join('\n') }));
  assert.deepEqual(
    repo.board.writes.map((w) => w[0]),
    [6, 5, 4, 3, 2],
  );
  assert.deepEqual(repo.issue(1).assignees, []);
  assert.ok(!comments(repo.writes).some((c) => /#1:/.test(c)));
});

test('a maintainer\'s pull request counts for every issue it names', async () => {
  const issues = [1, 2, 3, 4, 5, 6].map((number) => ({ number }));
  const repo = fakeRepo({ issues, maintainers: ['ann'] });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: [6, 5, 4, 3, 2, 1].map((n) => `Fixes #${n}`).join('\n') }));
  assert.deepEqual(repo.issue(1).assignees, ['ann']);
  assert.equal(repo.writes.filter((w) => w[0] === 'assign').length, 6);
  assert.deepEqual(
    repo.board.writes.map((w) => w[1]),
    Array(6).fill('In review'),
  );
});

test('the daily pass counts every issue of a maintainer\'s open pull request', async () => {
  const body = [1, 2, 3, 4, 5, 6].map((n) => `Fixes #${n}`).join('\n');
  const issues = [1, 2, 3, 4, 5, 6].map((number) => ({ number, assignees: ['max'] }));
  const repo = fakeRepo({ issues, maintainers: ['max'], pulls: [{ number: 33, body, author: 'max', updatedAt: iso(0) }] });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(
    repo.board.writes.map((w) => w[1]),
    Array(6).fill('In review'),
  );
});

test('an edit that does not change the issues does nothing', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }] });
  await handlers.onPullRequest(repo.ctx, prEvent('edited', { body: 'Fixes #1 for real', from: 'Fixes #1' }));
  await handlers.onPullRequest(repo.ctx, prEvent('edited', {}));
  assert.deepEqual(repo.writes, []);
  assert.deepEqual(repo.board.writes, []);
});

test('an edit that removes a reference moves that issue back', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['ann'] }, { number: 2 }] });
  await handlers.onPullRequest(repo.ctx, prEvent('edited', { body: 'Fixes #2', from: 'Fixes #1' }));
  assert.deepEqual(repo.board.writes, [
    [2, 'In review'],
    [1, 'In progress'],
  ]);
});

// A pull request of exactly the threshold: additions plus deletions are what counts.
const BIG = { additions: BIG_PR_LINES - 100, deletions: 100 };
const reminders = (writes) => comments(writes).filter((c) => c.includes(PR_NO_ISSUE_MARKER));

test('a big pull request that links no issue gets one friendly comment, and changes nothing else', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }] });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'A large refactor.', ...BIG }));
  assert.deepEqual(repo.writes, [['comment', 30, texts.pr_no_issue()]]);
  assert.deepEqual(repo.board.writes, []);
  assert.deepEqual(repo.issue(1).assignees, []);
  assert.match(repo.writes[0][2], /^<!-- prostir-claims: no issue linked -->\nThanks for this pull request! For a change of this size, please link the issue it fixes with `Fixes #N`/);
  assert.match(repo.writes[0][2], /See CONTRIBUTING\.md\.$/);
});

test('a draft pull request gets the comment too', async () => {
  const repo = fakeRepo();
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: '', draft: true, ...BIG }));
  assert.equal(reminders(repo.writes).length, 1);
});

test('a small pull request that links no issue gets no comment', async () => {
  const repo = fakeRepo();
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'A typo.', additions: BIG_PR_LINES - 1, deletions: 0 }));
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { number: 31, body: 'Tidy.', additions: 150, deletions: 149 }));
  // An event without the sizes is not guessed at.
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { number: 32, body: 'Unknown size.' }));
  assert.deepEqual(repo.writes, []);
});

test('a big pull request that says Fixes #N gets no comment, and claims as before', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }] });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'Fixes #1', additions: 4000, deletions: 900 }));
  assert.deepEqual(comments(repo.writes), []);
  assert.deepEqual(repo.issue(1).assignees, ['ann']);
  assert.deepEqual(repo.board.writes, [[1, 'In review']]);
});

test('only a reference to an issue of this repository counts as linking one', async () => {
  const repo = fakeRepo();
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'Fixes other-org/site#4', ...BIG }));
  assert.equal(reminders(repo.writes).length, 1);
});

test('a maintainer, or a bot, gets no comment on a big pull request', async () => {
  const repo = fakeRepo({ maintainers: ['max'] });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: '', author: 'max', ...BIG }));
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { number: 31, body: '', author: 'dependabot[bot]', type: 'Bot', ...BIG }));
  assert.deepEqual(repo.writes, []);
});

test('an edit or a push adds no second comment, and a later Fixes #N is left to the claim logic', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }] });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'Big.', ...BIG }));
  assert.equal(reminders(repo.writes).length, 1);
  // Still no issue linked after the edit.
  await handlers.onPullRequest(repo.ctx, prEvent('edited', { body: 'Big, with more words.', from: 'Big.', ...BIG }));
  await handlers.onPullRequest(repo.ctx, prEvent('synchronize', { body: 'Big, with more words.', additions: 900, deletions: 400 }));
  await handlers.onPullRequest(repo.ctx, prEvent('reopened', { body: 'Big, with more words.', ...BIG }));
  assert.equal(reminders(repo.writes).length, 1);
  // The author links the issue: the claim logic takes it, with no further comment.
  await handlers.onPullRequest(repo.ctx, prEvent('edited', { body: 'Fixes #1', from: 'Big, with more words.', ...BIG }));
  assert.equal(comments(repo.writes).length, 1);
  assert.deepEqual(repo.issue(1).assignees, ['ann']);
  assert.deepEqual(repo.board.writes, [[1, 'In review']]);
});

test('an opened event that arrives twice still gets one comment', async () => {
  const repo = fakeRepo();
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: '', ...BIG }));
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: '', ...BIG }));
  assert.equal(comments(repo.writes).length, 1);
});

test('/take is refused when someone else has an open pull request for the issue', async () => {
  const pulls = [{ number: 30, body: 'Fixes #1', author: 'bob', updatedAt: iso(0) }];
  const repo = fakeRepo({ issues: [{ number: 1 }], pulls });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.deepEqual(repo.issue(1).assignees, []);
  assert.match(comments(repo.writes)[0], /pull request #30 already says it fixes this issue/);
  // The author of that pull request may still take it.
  await handlers.onComment(repo.ctx, commentEvent(1, 'bob', '/take 2w'));
  assert.deepEqual(repo.issue(1).assignees, ['bob']);
});

test('two claims in the same moment: the later one steps back', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }], concurrent: { 1: { login: 'bob', at: iso(0.001) } } });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.deepEqual(repo.issue(1).assignees, ['bob']);
  assert.match(comments(repo.writes)[0], /bob is already working/);
});

test('an issue that waits for an open one stays in Backlog, by body or by GitHub', async () => {
  const issues = [
    { number: 1, labels: ['priority: high'], body: '## Dependencies\n\nPart of #9.\n\nDepends on: #2, #3.\n' },
    { number: 2, state: 'closed' },
    { number: 3 },
    { number: 4, labels: ['priority: urgent'], blockedBy: [3] },
    { number: 5, labels: ['priority: high'], body: '## Dependencies\n\nAfter #2.\n' },
    { number: 9 },
  ];
  const repo = fakeRepo({ issues });
  for (const number of [1, 4, 5]) await handlers.onIssue(repo.ctx, { action: 'labeled', issue: { number } });
  assert.deepEqual(repo.board.writes, [
    [1, 'Backlog'],
    [4, 'Backlog'],
    [5, 'Next'],
  ]);
});

test('closing a dependency moves its dependents at once', async () => {
  const issues = [
    { number: 1, labels: ['priority: high'], body: '## Dependencies\n\nDepends on: #3.\n' },
    { number: 2, labels: ['priority: high'], blockedBy: [3] },
    { number: 3, state: 'closed' },
    { number: 4, labels: ['priority: high'] },
  ];
  const repo = fakeRepo({ issues });
  await handlers.onIssue(repo.ctx, { action: 'closed', issue: { number: 3 } });
  assert.deepEqual(repo.board.writes.sort(), [
    [1, 'Next'],
    [2, 'Next'],
    [3, 'Done'],
  ]);
});

test('the daily pass keeps an issue with open dependencies out of Next', async () => {
  const issues = [
    { number: 421, labels: ['priority: high'] },
    { number: 422, labels: ['priority: high'], body: '## Dependencies\n\nPart of #54.\n\nDepends on: #421.\n' },
  ];
  const repo = fakeRepo({ issues });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(repo.board.writes, [
    [421, 'Next'],
    [422, 'Backlog'],
  ]);
});

test('/take on an issue that waits for open ones is refused, with the free ones to take first', async () => {
  const issues = [
    { number: 1, body: '## Dependencies\n\nDepends on: #2, #3.\n' },
    { number: 2, assignees: ['bob'] },
    { number: 3 },
  ];
  const repo = fakeRepo({ issues });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.deepEqual(repo.issue(1).assignees, []);
  const reply = comments(repo.writes)[0];
  assert.match(reply, /waits for #2, #3 to be closed/);
  assert.match(reply, /#3 is free/);
});

test('a maintainer may take an issue that waits, and is told what it waits for', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, blockedBy: [2] }, { number: 2 }], maintainers: ['max'] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'max', '/take 2w'));
  assert.deepEqual(repo.issue(1).assignees, ['max']);
  assert.match(comments(repo.writes)[0], /yours now.*still waits for #2 to be closed/s);
});

test('a pull request does not claim an issue that waits for open ones', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, body: '## Dependencies\n\nAfter #2.' }, { number: 2 }] });
  await handlers.onPullRequest(repo.ctx, prEvent('opened', { body: 'Fixes #1' }));
  assert.deepEqual(repo.issue(1).assignees, []);
  assert.match(comments(repo.writes)[0], /- #1: it waits for issues that are still open/);
  assert.deepEqual(repo.board.writes, [[1, 'Backlog']]);
});

test('a cheap refusal makes no further lookups', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['bob'], subIssues: [2], body: '## Dependencies\n\nDepends on: #2.' }, { number: 2 }] });
  repo.ctx.board.enabled = false;
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.match(comments(repo.writes)[0], /bob is already working/);
  assert.equal(repo.calls.openSubIssues, undefined);
  assert.equal(repo.calls.listOpenIssues, undefined);
  assert.equal(repo.calls.openAssignedIssues, undefined);
});

test('dependencies are checked with one listing, not a call each', async () => {
  const deps = Array.from({ length: 30 }, (_, i) => i + 2);
  const issues = [{ number: 1, body: `## Dependencies\n\nDepends on: ${deps.map((n) => `#${n}`).join(', ')}.` }, ...deps.map((number) => ({ number }))];
  const repo = fakeRepo({ issues });
  repo.ctx.board.enabled = false;
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'));
  assert.equal(repo.calls.listOpenIssues, 1);
  // The issue itself, and the first five dependencies to see which are free.
  assert.equal(repo.calls.getIssue, 1 + 5);
  assert.match(comments(repo.writes)[0], /waits for #2, #3, #4, #5, #6 and 15 more/);
});

test('closing an issue finds its dependents with one search, not a listing', async () => {
  const issues = [{ number: 1, labels: ['priority: high'], body: '## Dependencies\n\nDepends on: #3.' }, { number: 3, state: 'closed' }];
  const repo = fakeRepo({ issues });
  await handlers.onIssue(repo.ctx, { action: 'closed', issue: { number: 3 } });
  assert.equal(repo.calls.searchOpenMentioning, 1);
  assert.deepEqual(repo.board.writes, [
    [3, 'Done'],
    [1, 'Next'],
  ]);
});

test('an issue the bot closes after a merge moves its dependents too', async () => {
  const issues = [
    { number: 1, assignees: ['ann'] },
    { number: 2, labels: ['priority: high'], body: '## Dependencies\n\nAfter #1.' },
  ];
  const repo = fakeRepo({ issues });
  await handlers.onPullRequest(repo.ctx, prEvent('closed', { body: 'Fixes #1', state: 'closed', merged: true }));
  assert.deepEqual(repo.board.writes, [
    [2, 'Next'],
    [1, 'Done'],
  ]);
});

test('/take without a planned time explains the format and assigns nothing', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take'));
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take soon'));
  assert.deepEqual(repo.issue(1).assignees, []);
  assert.match(comments(repo.writes)[0], /for example `\/take 3d`/);
  assert.match(comments(repo.writes)[1], /could not be read/);
});

test('/take for longer than six weeks is refused with a pointer to a maintainer', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 7w'));
  assert.deepEqual(repo.issue(1).assignees, []);
  assert.match(comments(repo.writes)[0], /long claim/);
});

test('the plan goes into the reply and onto the board, and a renewal replaces it', async () => {
  const now = Date.parse('2026-12-10T06:00:00Z');
  const repo = fakeRepo({ issues: [{ number: 1 }] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 2w'), now);
  assert.match(comments(repo.writes)[0], /^<!-- prostir-claims: estimate for ann: 14 days, 2w -->/);
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take 3 days'), now);
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take'), now);
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/drop'), now);
  assert.deepEqual(repo.board.estimates, [
    [1, '2w (until 2026-12-24)'],
    [1, '3d (until 2026-12-13)'],
    // The plain renewal leaves the plan as it is; the drop ends the claim.
    [1, null],
  ]);
});

test('a maintainer may take without a plan', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }], maintainers: ['max'] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'max', '/take'));
  assert.deepEqual(repo.issue(1).assignees, ['max']);
  assert.doesNotMatch(comments(repo.writes)[0], /planned/);
});

test('the /take reply names the plan and the day the issue becomes free', async () => {
  const now = Date.parse('2026-12-10T09:00:00Z');
  const repo = fakeRepo({ issues: [{ number: 4 }] });
  await handlers.onComment(repo.ctx, commentEvent(4, 'ann', '/take 1d'), now);
  assert.equal(
    comments(repo.writes)[0].split('\n')[1],
    '@ann, this issue is yours now, planned for about 1 day (until 2026-12-11). It becomes free ' +
      'on 2026-12-14; a comment here moves that to 3 days after the comment, and `/take` with a ' +
      'new time sets a new plan. An open pull request that says "Fixes #4", even a draft, keeps ' +
      'it while it is open. To give it back, comment /drop.',
  );
  await handlers.onComment(repo.ctx, commentEvent(4, 'ann', '/take 1w'), now);
  assert.match(comments(repo.writes)[1], /now planned for about 1 week \(until 2026-12-17\)\. It becomes free on 2026-12-20/);
});

test('a renewal without a new time names the plan that stays, or says there is none', async () => {
  const issues = [
    { number: 1, assignees: ['ann'], comments: [planned('ann', 5, 2)] },
    { number: 2, assignees: ['ann'], comments: [person('ann', 1)] },
  ];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(2), '2:ann': iso(20) } });
  await handlers.onComment(repo.ctx, commentEvent(1, 'ann', '/take'));
  await handlers.onComment(repo.ctx, commentEvent(2, 'ann', '/take'));
  assert.match(comments(repo.writes)[0], /The plan stays as it was, until 2026-12-13\./);
  assert.match(comments(repo.writes)[1], /It has no plan\./);
});

test('a maintainer\'s reply names no day, as their claims never expire', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }], maintainers: ['max'] });
  await handlers.onComment(repo.ctx, commentEvent(1, 'max', '/take 2w'));
  assert.doesNotMatch(comments(repo.writes)[0], /becomes free/);
  assert.match(comments(repo.writes)[0], /planned for about 2 weeks/);
});

test('a plan from an earlier claim does not count', async () => {
  const old = bot('<!-- prostir-claims: estimate for ann: 3 days, 3d -->\n@ann, this issue is yours now.', 40);
  const issues = [{ number: 1, assignees: ['ann'], comments: [old, person('ann', 1)] }];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(5) } });
  await handlers.daily(repo.ctx, NOW);
  // Without a plan of its own the claim is due from its assignment, and the reminder
  // names no plan.
  assert.equal(comments(repo.writes).length, 1);
  assert.match(comments(repo.writes)[0], /this issue is assigned to you, and no open pull request/);
});

test('the daily pass clears the plan of an issue nobody holds', async () => {
  const repo = fakeRepo({ issues: [{ number: 1 }, { number: 2, assignees: ['max'] }], maintainers: ['max'] });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(repo.board.estimates, [[1, null]]);
});

test('a closed issue goes to Done', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, state: 'closed', assignees: ['ann'] }] });
  await handlers.onIssue(repo.ctx, { issue: { number: 1 } });
  assert.deepEqual(repo.board.writes, [[1, 'Done']]);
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

// The bot's reply to "/take" with a plan, posted `daysAgo`.
function planned(login, days, daysAgo) {
  return bot(`<!-- prostir-claims: estimate for ${login}: ${days} days, ${days}d -->\n@${login}, this issue is yours now.`, daysAgo);
}

const kind = (body) => (body.includes('How is it going?') ? 'reminder' : body.includes('free again') ? 'released' : body);
const summary = (writes) => writes.map((w) => (w[0] === 'comment' ? [w[0], w[1], kind(w[2])] : w));

test('the daily pass reminds on the plan date, releases 3 days after, and keeps', async () => {
  const issues = [
    // Planned for 1 day from yesterday: due today.
    { number: 1, assignees: ['ann'], comments: [planned('ann', 1, 1)] },
    // Due 5 days ago, reminded then, no word since: released.
    { number: 2, assignees: ['bob'], comments: [planned('bob', 1, 6), bot(reminderMarker('bob'), 5)] },
    // Long past its plan, but an open pull request: kept.
    { number: 3, assignees: ['cid'], comments: [planned('cid', 1, 60)] },
    // Write access: never expires.
    { number: 4, assignees: ['max'], comments: [planned('max', 1, 60)] },
    // Reminded, then a comment 2 days ago: 3 more days from it.
    { number: 5, assignees: ['dan'], comments: [planned('dan', 2, 8), bot(reminderMarker('dan'), 6), person('dan', 2)] },
    // Before its plan date: kept.
    { number: 6, assignees: ['eve'], comments: [planned('eve', 10, 1)] },
    { number: 7, labels: ['priority: high'] },
  ];
  const claims = { '1:ann': iso(1), '2:bob': iso(6), '3:cid': iso(60), '5:dan': iso(8), '6:eve': iso(1) };
  const pulls = [{ number: 30, body: 'Fixes #3', author: 'cid', updatedAt: iso(50) }];
  const repo = fakeRepo({ issues, claims, pulls, maintainers: ['max'] });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(summary(repo.writes), [
    ['comment', 1, 'reminder'],
    ['unassign', 2, 'bob'],
    ['comment', 2, 'released'],
  ]);
  const reminder = comments(repo.writes)[0];
  assert.ok(reminder.startsWith(reminderMarker('ann')));
  assert.match(reminder, /@ann, today is the planned date for this issue \(about 1 day\)\./);
  assert.match(reminder, /It becomes free on 2026-12-13; a comment here moves that/);
  assert.deepEqual(repo.board.writes, [
    [1, 'In progress'],
    [2, 'Backlog'],
    [3, 'In review'],
    [4, 'In progress'],
    [5, 'In progress'],
    [6, 'In progress'],
    [7, 'Next'],
  ]);
});

test('a comment gives 3 more days from that comment', async () => {
  const base = [planned('ann', 1, 9), bot(reminderMarker('ann'), 8)];
  const issues = [
    { number: 1, assignees: ['ann'], comments: [...base, person('ann', 2)] },
    { number: 2, assignees: ['ann'], comments: [...base, person('ann', 3)] },
  ];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(9), '2:ann': iso(9) } });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(summary(repo.writes), [
    ['unassign', 2, 'ann'],
    ['comment', 2, 'released'],
  ]);
  await handlers.daily(repo.ctx, NOW + DAY_MS);
  assert.deepEqual(summary(repo.writes).slice(2), [
    ['unassign', 1, 'ann'],
    ['comment', 1, 'released'],
  ]);
});

test('/take with a new time moves the plan, and its date gets a new reminder', async () => {
  // Reminded for a 1-day plan, then "/take 3d" two days ago: due tomorrow.
  const issues = [
    { number: 1, assignees: ['ann'], comments: [planned('ann', 1, 8), bot(reminderMarker('ann'), 7), person('ann', 2), planned('ann', 3, 2)] },
  ];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(8) } });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(repo.writes, []);
  await handlers.daily(repo.ctx, NOW + DAY_MS);
  assert.deepEqual(summary(repo.writes), [['comment', 1, 'reminder']]);
  assert.match(comments(repo.writes)[0], /today is the planned date for this issue \(about 3 days\)/);
});

test('a claim by a pull request closed without a merge: reminder at once, release 3 days later', async () => {
  // Claimed by the pull request 20 days ago, with no plan; the pull request is closed now.
  const issues = [
    { number: 1, assignees: ['ann'] },
    { number: 2, assignees: ['bob'], comments: [bot(reminderMarker('bob'), 2)] },
    { number: 3, assignees: ['cid'], comments: [bot(reminderMarker('cid'), 3)] },
  ];
  const claims = { '1:ann': iso(20), '2:bob': iso(20), '3:cid': iso(20) };
  const repo = fakeRepo({ issues, claims });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(summary(repo.writes), [
    ['comment', 1, 'reminder'],
    ['unassign', 3, 'cid'],
    ['comment', 3, 'released'],
  ]);
  assert.match(comments(repo.writes)[0], /@ann, this issue is assigned to you, and no open pull request says it fixes it now\./);
  assert.match(comments(repo.writes)[1], /free again: no open pull request says it fixes it, and/);
  assert.match(comments(repo.writes)[0], /It becomes free on 2026-12-13/);
});

test('a claim taken under the old rules gets a reminder first, never a release by surprise', async () => {
  // Plan date weeks ago, idle, with a reminder and a check-in of the old kind.
  const oldReminder = bot('<!-- prostir-claims: reminder for ann -->\n@ann, no activity for 10 days.', 6);
  const oldCheckin = bot('<!-- prostir-claims: check-in for ann -->\n@ann, how is it going?', 20);
  const issues = [{ number: 1, assignees: ['ann'], comments: [planned('ann', 3, 40), oldCheckin, oldReminder] }];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(40) } });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(summary(repo.writes), [['comment', 1, 'reminder']]);
  assert.match(comments(repo.writes)[0], /It becomes free on 2026-12-13/);
  // The fake keeps no comments of the bot on issues: add the reminder it posted.
  repo.issue(1).comments.push(bot(reminderMarker('ann'), 0));
  await handlers.daily(repo.ctx, NOW + 2 * DAY_MS);
  assert.equal(repo.writes.length, 1);
  await handlers.daily(repo.ctx, NOW + 3 * DAY_MS);
  assert.deepEqual(summary(repo.writes).slice(1), [
    ['unassign', 1, 'ann'],
    ['comment', 1, 'released'],
  ]);
});

test('a reminder is not repeated, and a forged marker does not count', async () => {
  const forged = { ...bot(reminderMarker('ann'), 5), author: 'eve', isBot: false };
  const issues = [
    { number: 1, assignees: ['ann'], comments: [planned('ann', 1, 3), bot(reminderMarker('ann'), 1)] },
    { number: 2, assignees: ['ann'], comments: [planned('ann', 1, 9), forged] },
  ];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(3), '2:ann': iso(9) } });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(
    repo.writes.map((w) => w.slice(0, 2)),
    [['comment', 2]],
  );
});

test('the label long claim keeps a claim long past its plan', async () => {
  const issues = [{ number: 1, assignees: ['ann'], labels: ['long claim'], comments: [planned('ann', 7, 40)] }];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(40) } });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(repo.writes, []);
  assert.deepEqual(repo.board.writes, [[1, 'In progress']]);
});

test('an open pull request, a draft too, keeps a claim long past its plan', async () => {
  const issues = [{ number: 1, assignees: ['ann'], comments: [planned('ann', 1, 40), bot(reminderMarker('ann'), 30)] }];
  const pulls = [{ number: 30, body: 'Fixes #1', author: 'ann', draft: true, updatedAt: iso(30) }];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(40) }, pulls });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(repo.writes, []);
  assert.deepEqual(repo.board.writes, [[1, 'In review']]);
});

test('claims of people with write access never expire', async () => {
  const issues = [{ number: 1, assignees: ['max'], comments: [planned('max', 1, 40)] }, { number: 2, assignees: ['max'] }];
  const repo = fakeRepo({ issues, claims: { '1:max': iso(40), '2:max': iso(40) }, maintainers: ['max'] });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(repo.writes, []);
});

test('the daily pass closes issues of merged pull requests that are still open', async () => {
  const merged = [
    { number: 30, body: 'Fixes #1\nFixes #2\nFixes #3', mergedAt: NOW - 2 * DAY_MS },
    { number: 31, body: 'Fixes #4', mergedAt: NOW - 20 * DAY_MS },
  ];
  const issues = [{ number: 1 }, { number: 2, state: 'closed' }, { number: 3 }, { number: 4 }];
  // #3 was reopened after the merge, on purpose; #4's pull request is too old to look at.
  const repo = fakeRepo({ issues, merged, reopened: { 3: iso(1) } });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(repo.writes, [
    ['comment', 1, 'Done in #30.'],
    ['close', 1],
  ]);
});

test('without the board, the daily pass still handles claims', async () => {
  const repo = fakeRepo({ issues: [{ number: 1, assignees: ['ann'] }], claims: { '1:ann': iso(12) } });
  repo.ctx.board.enabled = false;
  await handlers.daily(repo.ctx, NOW);
  assert.equal(comments(repo.writes).length, 1);
});

test('a claim assigned by hand is planned for 2 weeks from the assignment', async () => {
  // A maintainer assigned ann 13 days ago and bob 14 days ago, with no plan.
  const issues = [{ number: 1, assignees: ['ann'] }, { number: 2, assignees: ['bob'] }];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(13), '2:bob': iso(14) }, byHand: ['1:ann', '2:bob'] });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(summary(repo.writes), [['comment', 2, 'reminder']]);
  assert.match(comments(repo.writes)[0], /@bob, today is the planned date for this issue \(2 weeks from the assignment\)/);
  assert.match(comments(repo.writes)[0], /It becomes free on 2026-12-13/);
  // Three days on, with no word: released, under its plan.
  repo.issue(2).comments.push(bot(reminderMarker('bob'), 0));
  await handlers.daily(repo.ctx, NOW + 3 * DAY_MS);
  assert.deepEqual(summary(repo.writes).slice(1), [
    ['comment', 1, 'reminder'],
    ['unassign', 2, 'bob'],
    ['comment', 2, 'released'],
  ]);
  assert.match(comments(repo.writes)[1], /@ann, the planned date for this issue, 2026-12-11 \(2 weeks from the assignment\), has passed/);
  assert.match(comments(repo.writes)[2], /its planned date has passed/);
});

test('comments by the bot or by other people are no sign of life', async () => {
  // Due and reminded 3 days ago; since then only others have written.
  const other = { ...bot('Looks like a good first issue.', 1), author: 'renovate[bot]' };
  const issues = [
    { number: 1, assignees: ['ann'], comments: [planned('ann', 1, 4), bot(reminderMarker('ann'), 3), person('eve', 1), other] },
  ];
  const repo = fakeRepo({ issues, claims: { '1:ann': iso(4) } });
  await handlers.daily(repo.ctx, NOW);
  assert.deepEqual(summary(repo.writes), [
    ['unassign', 1, 'ann'],
    ['comment', 1, 'released'],
  ]);
});
