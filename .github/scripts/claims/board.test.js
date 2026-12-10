'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { makeBoard, PROJECT_ID, STATUS_FIELD_ID } = require('./board.js');

const OPTIONS = [
  { id: 'o-backlog', name: 'Backlog' },
  { id: 'o-next', name: 'Next' },
  { id: 'o-progress', name: 'In progress' },
  { id: 'o-review', name: 'In review' },
  { id: 'o-done', name: 'Done' },
];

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

function silentLog() {
  const notices = [];
  return { notices, info() {}, notice: (m) => notices.push(m), warning() {} };
}

// A fake GraphQL endpoint: answers by the first word of the operation's root field and
// records the mutations it was sent.
function fakeFetch({ options = OPTIONS, issueItems = [], projectItems = [] } = {}) {
  const mutations = [];
  const fetchImpl = async (_url, request) => {
    const { query, variables } = JSON.parse(request.body);
    let data;
    if (query.includes('ProjectV2SingleSelectField { name options')) {
      assert.equal(variables.field, STATUS_FIELD_ID);
      data = { node: { name: 'Status', options } };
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
    } else if (query.includes('updateProjectV2ItemFieldValue')) {
      assert.equal(variables.project, PROJECT_ID);
      mutations.push(['set', variables.item, variables.option]);
      data = { updateProjectV2ItemFieldValue: { projectV2Item: { id: variables.item } } };
    } else {
      throw new Error(`unexpected query: ${query}`);
    }
    return { ok: true, status: 200, json: async () => ({ data }) };
  };
  return { fetchImpl, mutations };
}

const issue = (n) => ({ number: n, node_id: `I_${n}` });
const item = (id, optionId) => ({ id, project: { id: PROJECT_ID }, fieldValueByName: optionId ? { optionId } : null });

test('without a token the board is skipped with one notice', async () => {
  const log = silentLog();
  const board = makeBoard({ token: '', log });
  assert.equal(board.enabled, false);
  await board.setStatus(issue(1), 'Next');
  assert.equal(log.notices.length, 1);
});

test('a missing column name stops the run', async () => {
  const { fetchImpl } = fakeFetch({ options: OPTIONS.filter((o) => o.name !== 'Next') });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, ...fakeTime() });
  await assert.rejects(board.setStatus(issue(1), 'Backlog'), /no option named "Next"/);
});

test('an issue not on the board is added, then set', async () => {
  const { fetchImpl, mutations } = fakeFetch();
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, ...fakeTime() });
  await board.setStatus(issue(1), 'Next');
  assert.deepEqual(mutations, [
    ['add', 'I_1'],
    ['set', 'item-I_1', 'o-next'],
  ]);
});

test('an item of another project does not count', async () => {
  const other = { id: 'x', project: { id: 'PVT_other' }, fieldValueByName: { optionId: 'o-next' } };
  const { fetchImpl, mutations } = fakeFetch({ issueItems: [other] });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, ...fakeTime() });
  await board.setStatus(issue(1), 'Next');
  assert.deepEqual(mutations[0], ['add', 'I_1']);
});

test('a write only when the status differs', async () => {
  const { fetchImpl, mutations } = fakeFetch({ issueItems: [item('i1', 'o-review')] });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, ...fakeTime() });
  await board.setStatus(issue(1), 'In review');
  assert.deepEqual(mutations, []);
  await board.setStatus(issue(1), 'In progress');
  assert.deepEqual(mutations, [['set', 'i1', 'o-progress']]);
});

const REPO = 'prostir-app/prostir';

function issueItem(id, n, optionId, { state = 'OPEN', repo = REPO } = {}) {
  return {
    id,
    content: { __typename: 'Issue', id: `I_${n}`, number: n, state, repository: { nameWithOwner: repo } },
    fieldValueByName: optionId ? { optionId } : null,
  };
}

const PROJECT_ITEMS = [
  issueItem('i1', 1, 'o-next'),
  issueItem('i2', 2, null),
  // Closed by hand or as not planned: to Done. Another repository's: left alone.
  issueItem('i7', 7, 'o-progress', { state: 'CLOSED' }),
  issueItem('i8', 8, 'o-done', { state: 'CLOSED' }),
  issueItem('i9', 9, 'o-progress', { state: 'CLOSED', repo: 'prostir-app/other' }),
  { id: 'pr', content: { __typename: 'PullRequest', number: 40 }, fieldValueByName: null },
];

test('the daily reconcile adds, sets, finishes closed issues and removes pull requests', async () => {
  const { fetchImpl, mutations } = fakeFetch({ projectItems: PROJECT_ITEMS });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, ...fakeTime() });
  await board.reconcile(
    [
      { issue: issue(1), status: 'Next' },
      { issue: issue(2), status: 'Backlog' },
      { issue: issue(3), status: 'In progress' },
    ],
    REPO,
  );
  assert.deepEqual(mutations, [
    ['delete', 'pr'],
    ['set', 'i2', 'o-backlog'],
    ['add', 'I_3'],
    ['set', 'item-I_3', 'o-progress'],
    ['set', 'i7', 'o-done'],
  ]);
});

test('a dry run writes nothing', async () => {
  const { fetchImpl, mutations } = fakeFetch({ projectItems: PROJECT_ITEMS });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, dryRun: true, ...fakeTime() });
  await board.reconcile([{ issue: issue(3), status: 'Next' }], REPO);
  assert.deepEqual(mutations, []);
});

test('mutations are spaced a second apart', async () => {
  const { fetchImpl, mutations } = fakeFetch();
  const time = fakeTime();
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, ...time });
  await board.reconcile([1, 2, 3].map((n) => ({ issue: issue(n), status: 'Next' })), REPO);
  assert.equal(mutations.length, 6);
  // Five waits between six mutations, none before the first.
  assert.deepEqual(time.slept, [1000, 1000, 1000, 1000, 1000]);
});

function limitedOnce(status, headers, body = {}) {
  const real = fakeFetch();
  let limited = false;
  const fetchImpl = async (url, request) => {
    if (!limited && JSON.parse(request.body).query.includes('updateProjectV2ItemFieldValue')) {
      limited = true;
      return { ok: false, status, headers: new Map(Object.entries(headers)), json: async () => body };
    }
    return real.fetchImpl(url, request);
  };
  return { fetchImpl, mutations: real.mutations };
}

test('a secondary rate limit waits as long as GitHub says and tries again', async () => {
  const { fetchImpl, mutations } = limitedOnce(403, { 'retry-after': '30' }, { message: 'You have exceeded a secondary rate limit.' });
  const time = fakeTime();
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, ...time });
  await board.setStatus(issue(1), 'Next');
  assert.deepEqual(mutations, [
    ['add', 'I_1'],
    ['set', 'item-I_1', 'o-next'],
  ]);
  assert.ok(time.slept.includes(30000));
});

test('a 429 without retry-after backs off and tries again', async () => {
  const { fetchImpl, mutations } = limitedOnce(429, {});
  const time = fakeTime();
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, ...time });
  await board.setStatus(issue(1), 'Next');
  assert.equal(mutations.length, 2);
  assert.ok(time.slept.includes(60000));
});

test('a refusal that is not a rate limit is not retried', async () => {
  const { fetchImpl } = limitedOnce(403, {}, { message: 'Resource not accessible by personal access token' });
  const time = fakeTime();
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, ...time });
  await assert.rejects(board.setStatus(issue(1), 'Next'), /HTTP 403/);
});

test('GraphQL errors are not swallowed', async () => {
  const fetchImpl = async () => ({ ok: true, status: 200, json: async () => ({ errors: [{ message: 'no access' }] }) });
  const board = makeBoard({ token: 't', log: silentLog(), fetchImpl, ...fakeTime() });
  await assert.rejects(board.setStatus(issue(1), 'Next'), /no access/);
});
