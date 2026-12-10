'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { makeBoard, PROJECT_ID } = require('./board.js');

const OPTIONS = [
  { id: 'o-backlog', name: 'Backlog' },
  { id: 'o-next', name: 'Next' },
  { id: 'o-progress', name: 'In progress' },
  { id: 'o-review', name: 'In review' },
  { id: 'o-done', name: 'Done' },
];

const FIELDS = [
  { id: 'f-title', name: 'Title', dataType: 'TITLE' },
  { id: 'f-status', name: 'Status', dataType: 'SINGLE_SELECT', options: OPTIONS },
  { id: 'f-estimate', name: 'Estimate', dataType: 'TEXT' },
];

const REPO = 'prostir-app/prostir';

function silentLog() {
  const notices = [];
  return { notices, info() {}, notice: (m) => notices.push(m), warning() {} };
}

// No real waiting in the tests: the clock moves by what is slept.
function fakeTime() {
  const time = { now: 0, slept: [] };
  time.clock = () => time.now;
  time.sleep = async (ms) => {
    time.slept.push(ms);
    time.now += ms;
  };
  return time;
}

// A fake GraphQL endpoint: answers by what the query asks for and records the
// mutations it was sent.
function fakeFetch({ fields = FIELDS, issueItems = [], projectItems = [] } = {}) {
  const mutations = [];
  const fetchImpl = async (_url, request) => {
    const { query, variables } = JSON.parse(request.body);
    let data;
    if (query.includes('fields(first: 50)')) {
      data = { node: { fields: { nodes: fields } } };
    } else if (query.includes('projectItems(')) {
      data = { node: { projectItems: { nodes: issueItems } } };
    } else if (query.includes('items(first: 100')) {
      data = { node: { items: { pageInfo: { hasNextPage: false, endCursor: null }, nodes: projectItems } } };
    } else if (query.includes('addProjectV2ItemById')) {
      mutations.push(['add', variables.content]);
      data = { addProjectV2ItemById: { item: { id: `item-${variables.content}` } } };
    } else if (query.includes('deleteProjectV2Item')) {
      mutations.push(['delete', variables.item]);
      data = { deleteProjectV2Item: { deletedItemId: variables.item } };
    } else if (query.includes('clearProjectV2ItemFieldValue')) {
      assert.equal(variables.field, 'f-estimate');
      mutations.push(['clear', variables.item]);
      data = { clearProjectV2ItemFieldValue: { projectV2Item: { id: variables.item } } };
    } else if (query.includes('updateProjectV2ItemFieldValue')) {
      assert.equal(variables.project, PROJECT_ID);
      if (variables.text !== undefined) {
        assert.equal(variables.field, 'f-estimate');
        mutations.push(['text', variables.item, variables.text]);
      } else {
        assert.equal(variables.field, 'f-status');
        mutations.push(['set', variables.item, variables.option]);
      }
      data = { updateProjectV2ItemFieldValue: { projectV2Item: { id: variables.item } } };
    } else {
      throw new Error(`unexpected query: ${query}`);
    }
    return { ok: true, status: 200, json: async () => ({ data }) };
  };
  return { fetchImpl, mutations };
}

function board(options) {
  return makeBoard({ token: 't', log: silentLog(), ...fakeTime(), ...options });
}

const issue = (n) => ({ number: n, node_id: `I_${n}` });
const item = (id, optionId, text = null) => ({
  id,
  project: { id: PROJECT_ID },
  status: optionId ? { optionId } : null,
  estimate: text ? { text } : null,
});

test('without a token the board is skipped with one notice', async () => {
  const log = silentLog();
  const b = makeBoard({ token: '', log });
  assert.equal(b.enabled, false);
  await b.setStatus(issue(1), 'Next');
  assert.equal(log.notices.length, 1);
});

test('a missing column name stops the run', async () => {
  const fields = FIELDS.map((f) => (f.options ? { ...f, options: OPTIONS.filter((o) => o.name !== 'Next') } : f));
  const { fetchImpl } = fakeFetch({ fields });
  await assert.rejects(board({ fetchImpl }).setStatus(issue(1), 'Backlog'), /no option named "Next"/);
});

test('a missing Estimate field stops the run', async () => {
  const { fetchImpl } = fakeFetch({ fields: FIELDS.filter((f) => f.name !== 'Estimate') });
  await assert.rejects(board({ fetchImpl }).setStatus(issue(1), 'Backlog'), /no text field named "Estimate"/);
});

test('an issue not on the board is added, then set', async () => {
  const { fetchImpl, mutations } = fakeFetch();
  await board({ fetchImpl }).setStatus(issue(1), 'Next');
  assert.deepEqual(mutations, [
    ['add', 'I_1'],
    ['set', 'item-I_1', 'o-next'],
  ]);
});

test('an item of another project does not count', async () => {
  const other = { ...item('x', 'o-next'), project: { id: 'PVT_other' } };
  const { fetchImpl, mutations } = fakeFetch({ issueItems: [other] });
  await board({ fetchImpl }).setStatus(issue(1), 'Next');
  assert.deepEqual(mutations[0], ['add', 'I_1']);
});

test('a write only when the status differs', async () => {
  const { fetchImpl, mutations } = fakeFetch({ issueItems: [item('i1', 'o-review')] });
  const b = board({ fetchImpl });
  await b.setStatus(issue(1), 'In review');
  assert.deepEqual(mutations, []);
  await b.setStatus(issue(1), 'In progress');
  assert.deepEqual(mutations, [['set', 'i1', 'o-progress']]);
});

test('the Estimate is set, left or cleared, and written only when it differs', async () => {
  const { fetchImpl, mutations } = fakeFetch({ issueItems: [item('i1', 'o-progress', '2w (until 2026-12-24)')] });
  const b = board({ fetchImpl });
  await b.setStatus(issue(1), 'In progress', '2w (until 2026-12-24)');
  await b.setStatus(issue(1), 'In progress', undefined);
  assert.deepEqual(mutations, []);
  await b.setStatus(issue(1), 'In progress', '3d (until 2026-12-13)');
  await b.setStatus(issue(1), 'Backlog', null);
  assert.deepEqual(mutations, [
    ['text', 'i1', '3d (until 2026-12-13)'],
    ['set', 'i1', 'o-backlog'],
    ['clear', 'i1'],
  ]);
});

function issueItem(id, n, optionId, { state = 'OPEN', repo = REPO, estimate = null } = {}) {
  return {
    id,
    content: { __typename: 'Issue', id: `I_${n}`, number: n, state, repository: { nameWithOwner: repo } },
    status: optionId ? { optionId } : null,
    estimate: estimate ? { text: estimate } : null,
  };
}

const PROJECT_ITEMS = [
  issueItem('i1', 1, 'o-next'),
  issueItem('i2', 2, null, { estimate: '1w (until 2026-12-01)' }),
  // Closed by hand or as not planned: to Done, without an estimate. Another
  // repository's: left alone.
  issueItem('i7', 7, 'o-progress', { state: 'CLOSED', estimate: '2w (until 2026-12-24)' }),
  issueItem('i8', 8, 'o-done', { state: 'CLOSED' }),
  issueItem('i9', 9, 'o-progress', { state: 'CLOSED', repo: 'prostir-app/other' }),
  { id: 'pr', content: { __typename: 'PullRequest', number: 40, repository: { nameWithOwner: REPO } } },
  { id: 'pr-other', content: { __typename: 'PullRequest', number: 41, repository: { nameWithOwner: 'prostir-app/other' } } },
];

test('the daily reconcile adds, sets, finishes closed issues and removes this repository\'s pull requests', async () => {
  const { fetchImpl, mutations } = fakeFetch({ projectItems: PROJECT_ITEMS });
  await board({ fetchImpl }).reconcile(
    [
      { issue: issue(1), status: 'Next', estimate: null },
      { issue: issue(2), status: 'Backlog', estimate: null },
      { issue: issue(3), status: 'In progress', estimate: undefined },
    ],
    REPO,
  );
  assert.deepEqual(mutations, [
    ['delete', 'pr'],
    ['set', 'i2', 'o-backlog'],
    ['clear', 'i2'],
    ['add', 'I_3'],
    ['set', 'item-I_3', 'o-progress'],
    ['set', 'i7', 'o-done'],
    ['clear', 'i7'],
  ]);
});

// Another repository of the organisation, which the board's own auto-add does not
// watch: its open issues that are missing are added, its pull requests removed, and
// prostir's items are left alone.
test('the daily reconcile of another repository touches only that repository\'s items', async () => {
  const SITE = 'prostir-app/site';
  const { fetchImpl, mutations } = fakeFetch({
    projectItems: [
      issueItem('p1', 1, 'o-backlog'),
      issueItem('p7', 7, 'o-progress', { state: 'CLOSED' }),
      { id: 'pr-p', content: { __typename: 'PullRequest', number: 40, repository: { nameWithOwner: REPO } } },
      issueItem('s5', 5, 'o-progress', { state: 'CLOSED', repo: SITE }),
      { id: 'pr-s', content: { __typename: 'PullRequest', number: 6, repository: { nameWithOwner: SITE } } },
    ],
  });
  await board({ fetchImpl }).reconcile([{ issue: { number: 2, node_id: 'I_site_2' }, status: 'Backlog', estimate: null }], SITE);
  assert.deepEqual(mutations, [
    ['delete', 'pr-s'],
    ['add', 'I_site_2'],
    ['set', 'item-I_site_2', 'o-backlog'],
    ['set', 's5', 'o-done'],
  ]);
});

test('a dry run writes nothing', async () => {
  const { fetchImpl, mutations } = fakeFetch({ projectItems: PROJECT_ITEMS });
  await board({ fetchImpl, dryRun: true }).reconcile([{ issue: issue(3), status: 'Next' }], REPO);
  assert.deepEqual(mutations, []);
});

test('mutations are spaced a second apart', async () => {
  const { fetchImpl, mutations } = fakeFetch();
  const time = fakeTime();
  await board({ fetchImpl, ...time }).reconcile([1, 2, 3].map((n) => ({ issue: issue(n), status: 'Next' })), REPO);
  assert.equal(mutations.length, 6);
  // Five waits between six mutations, none before the first.
  assert.deepEqual(time.slept, [1000, 1000, 1000, 1000, 1000]);
});

function limited(times, status, headers, body = {}) {
  const real = fakeFetch();
  let left = times;
  const fetchImpl = async (url, request) => {
    if (left > 0 && JSON.parse(request.body).query.includes('updateProjectV2ItemFieldValue')) {
      left -= 1;
      return { ok: false, status, headers: new Map(Object.entries(headers)), json: async () => body };
    }
    return real.fetchImpl(url, request);
  };
  return { fetchImpl, mutations: real.mutations };
}

test('a secondary rate limit waits as long as GitHub says and tries again', async () => {
  const { fetchImpl, mutations } = limited(1, 403, { 'retry-after': '30' }, { message: 'You have exceeded a secondary rate limit.' });
  const time = fakeTime();
  await board({ fetchImpl, ...time }).setStatus(issue(1), 'Next');
  assert.deepEqual(mutations, [
    ['add', 'I_1'],
    ['set', 'item-I_1', 'o-next'],
  ]);
  assert.ok(time.slept.includes(30000));
});

test('a 429 without retry-after backs off and tries again', async () => {
  const { fetchImpl, mutations } = limited(1, 429, {});
  const time = fakeTime();
  await board({ fetchImpl, ...time }).setStatus(issue(1), 'Next');
  assert.equal(mutations.length, 2);
  assert.ok(time.slept.includes(60000));
});

test('an event run gives up on a long rate limit with a clear message', async () => {
  // 60 s, then 120 s, then 240 s: the third wait passes a budget of four minutes.
  const { fetchImpl, mutations } = limited(3, 429, {});
  const time = fakeTime();
  await assert.rejects(
    board({ fetchImpl, ...time, retryBudgetMs: 4 * 60 * 1000 }).setStatus(issue(1), 'Next'),
    /longer than this run may take.*daily pass/,
  );
  assert.deepEqual(mutations, [['add', 'I_1']]);
  assert.deepEqual(time.slept.filter((ms) => ms > 1000), [60000, 120000]);
});

test('a refusal that is not a rate limit is not retried', async () => {
  const { fetchImpl } = limited(1, 403, {}, { message: 'Resource not accessible by personal access token' });
  await assert.rejects(board({ fetchImpl }).setStatus(issue(1), 'Next'), /HTTP 403/);
});

test('GraphQL errors are not swallowed', async () => {
  const fetchImpl = async () => ({ ok: true, status: 200, json: async () => ({ errors: [{ message: 'no access' }] }) });
  await assert.rejects(board({ fetchImpl }).setStatus(issue(1), 'Next'), /no access/);
});
